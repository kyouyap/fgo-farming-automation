import CryptoKit
import Foundation

struct FgaCompileGateItem: Equatable, Identifiable {
    enum Kind: String {
        case missingPartyBinding
        case missingApCost
        case missingBasePanelYaml
        case missingCalibrationBlock
        case missingSpamActorMapping
        case fgoCheckFailed
        case panelValidationFailed
    }

    let id: String
    let kind: Kind
    let title: String
    let detail: String

    init(kind: Kind, title: String, detail: String) {
        self.id = "\(kind.rawValue):\(title)"
        self.kind = kind
        self.title = title
        self.detail = detail
    }
}

enum FgaBattleCompileResult: Equatable {
    case ready(yamlURL: URL, yamlText: String, confirmDeparture: Bool)
    case gated([FgaCompileGateItem])
}

enum FgaPanelCompileResult: Equatable {
    case ready(yamlURL: URL, mintedNewJob: Bool)
    case gated([FgaCompileGateItem])
}

enum FgaYamlCompiler {
    static func compileBattleYAML(
        config: FgaBattleConfig,
        prefs: FgaPrefs,
        serverPrefs: FgaServerPrefs,
        dirRoot: URL,
        workspaceRoot: URL,
        fgoBinary: URL? = nil
    ) throws -> FgaBattleCompileResult {
        var gates: [FgaCompileGateItem] = []

        let steps: [FgaSkillStep]
        do {
            steps = try FgaSkillCommandParser.parse(config.skillCommand)
        } catch {
            gates.append(FgaCompileGateItem(
                kind: .fgoCheckFailed,
                title: "スキルコマンド構文エラー",
                detail: error.localizedDescription
            ))
            return .gated(gates)
        }

        let binding = config.macBinding
        let baseYamlText: String? = binding?.baseYamlPath.flatMap { try? String(contentsOfFile: $0, encoding: .utf8) }

        let resolvedPartyKey = binding?.partyKey?.trimmingCharacters(in: .whitespacesAndNewlines)
            .nilIfEmpty ?? extractTopLevelScalar("party", from: baseYamlText)
        guard let partyKey = resolvedPartyKey else {
            gates.append(FgaCompileGateItem(
                kind: .missingPartyBinding,
                title: "パーティ・テンプレート未紐付け",
                detail: ".local/catalog.json のパーティ登録または既存 YAML を紐付けてください。"
            ))
            return .gated(gates)
        }

        let activeApples = selectedApples(prefs: prefs, serverPrefs: serverPrefs)
        let needsAP = !activeApples.isEmpty || serverPrefs.waitAPRegen
        let resolvedApCost = binding?.apCost ?? extractTopLevelScalar("ap_cost", from: baseYamlText).flatMap(Int.init)
        if needsAP && resolvedApCost == nil {
            gates.append(FgaCompileGateItem(
                kind: .missingApCost,
                title: "クエスト消費 AP が未設定",
                detail: "AP 回復（りんご／自然回復）を使うため、クエスト消費 AP（1〜最大AP）を設定してください。"
            ))
        }

        let hasCommandSpell = FgaSkillCommandParser.containsCommandSpell(steps)
        let usesQuartz = activeApples.contains { $0.resource == .sq }
        let confirmDeparture = usesQuartz || hasCommandSpell

        if hasCommandSpell && !hasTopLevelBlock("command_spell", in: baseYamlText) {
            gates.append(FgaCompileGateItem(
                kind: .missingCalibrationBlock,
                title: "令呪テンプレート（command_spell）未設定",
                detail: "令呪アクションにはキャリブレーション済み command_spell ブロックを持つベース YAML の紐付けが必要です。"
            ))
        }

        if FgaSkillCommandParser.containsChoiceOrTwoAlly(steps) && !hasTopLevelBlock("skill_choice_dialogs", in: baseYamlText) {
            gates.append(FgaCompileGateItem(
                kind: .missingCalibrationBlock,
                title: "選択式／2体対象スキル定義（skill_choice_dialogs）未設定",
                detail: "選択式スキルには skill_choice_dialogs を含むベース YAML の紐付けが必要です。"
            ))
        }

        let needsFlow = prefs.storySkip || prefs.withdrawEnabled || prefs.stopOnCEGet || prefs.stopOnFirstClearRewards
        if needsFlow && !hasTopLevelBlock("flow", in: baseYamlText) {
            gates.append(FgaCompileGateItem(
                kind: .missingCalibrationBlock,
                title: "画面フロー認識定義（flow）未設定",
                detail: "ストーリースキップ／撤退／礼装詳細・初回報酬停止には flow ブロックを持つベース YAML の紐付けが必要です。"
            ))
        }

        let activeSpamEntries = collectActiveSpam(config: config)
        if !activeSpamEntries.isEmpty {
            let missingActors = activeSpamEntries.filter { binding?.actorIdMap[$0.slot]?.isEmpty ?? true }
            if !missingActors.isEmpty {
                gates.append(FgaCompileGateItem(
                    kind: .missingSpamActorMapping,
                    title: "スパム対象サーヴァントの actor ID 未紐付け",
                    detail: "前衛スロット \(missingActors.map { String($0.slot) }.joined(separator: ", ")) の actor ID とスパム用テンプレートを紐付けてください。"
                ))
            }
        }

        if !gates.isEmpty {
            return .gated(gates)
        }

        let fgoURL = fgoBinary ?? workspaceRoot.appendingPathComponent("target/debug/fgo")
        let lootYaml: String
        if binding?.baseYamlPath == nil && config.lootSource != .legacy
            && config.materials.isEmpty && !serverPrefs.refill.shouldLimitMats
            && !serverPrefs.refill.shouldLimitCEs && !prefs.screenshotDrops {
            lootYaml = ""
        } else {
            do {
                struct Request: Encodable {
                    var source: FgaLootSource
                    var base_yaml: String?
                    var materials: [String]
                    var material_limit: Int?
                    var ce_limit: Int?
                    var save_png: Bool
                    var unmodified: Bool
                }
                if binding?.baseYamlPath != nil && baseYamlText == nil {
                    return .gated([FgaCompileGateItem(
                        kind: .missingCalibrationBlock,
                        title: "ベースYAMLを読み込めません",
                        detail: "以前の戦利品設定を確認できません。元のファイルを復元するか、新しいベースYAMLを選んでください。"
                    )])
                }
                let request = Request(
                    source: config.lootSource ?? .automatic, base_yaml: baseYamlText, materials: config.materials,
                    material_limit: serverPrefs.refill.shouldLimitMats ? serverPrefs.refill.limitMats : nil,
                    ce_limit: serverPrefs.refill.shouldLimitCEs ? serverPrefs.refill.limitCEs : nil,
                    save_png: prefs.screenshotDrops, unmodified: prefs.screenshotDropsUnmodified
                )
                lootYaml = try runProcess(fgoURL, arguments: ["fga-loot-policy"], cwd: workspaceRoot,
                                         stdinData: JSONEncoder().encode(request))
            } catch {
                return .gated([FgaCompileGateItem(
                    kind: .missingCalibrationBlock,
                    title: "戦利品の設定・手本を確認してください",
                    detail: error.localizedDescription
                )])
            }
        }

        let turnsYaml: String
        if !config.skillCommand.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            do {
                turnsYaml = try runProcess(fgoURL, arguments: ["import-turns", "--", config.skillCommand], cwd: workspaceRoot)
            } catch {
                return .gated([FgaCompileGateItem(
                    kind: .fgoCheckFailed,
                    title: "スキルコマンド変換エラー",
                    detail: error.localizedDescription
                )])
            }
        } else if let inheritedTurns = extractTopLevelBlock("turns", from: baseYamlText) {
            turnsYaml = inheritedTurns
        } else {
            turnsYaml = "turns:\n- wave: 1\n  actions: []\n"
        }

        var lines: [String] = []
        lines.append("version: 1")
        lines.append("mirrored: true")
        lines.append("quest: \(yamlQuoted(config.name))")
        if let srv = config.server ?? prefs.gameServer as FgaGameServer? {
            lines.append("server: \(srv.yamlCode)")
        }
        lines.append("party: \(yamlQuoted(partyKey))")
        if !config.notes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            lines.append("notes: \(yamlQuoted(config.notes))")
        }
        if let apCost = resolvedApCost {
            lines.append("ap_cost: \(apCost)")
        }
        if let apCap = extractTopLevelScalar("ap_cap", from: baseYamlText).flatMap(Int.init) {
            lines.append("ap_cap: \(apCap)")
        }
        if config.party >= 1 && config.party <= 15 {
            lines.append("party_selection: \(config.party)")
        }
        lines.append("confirm_departure: \(confirmDeparture ? "true" : "false")")
        if usesQuartz {
            lines.append("allow_quartz: true")
        }
        if hasCommandSpell {
            lines.append("runs: 1")
        } else if serverPrefs.refill.shouldLimitRuns && serverPrefs.refill.limitRuns > 0 {
            lines.append("runs: \(serverPrefs.refill.limitRuns)")
        } else {
            lines.append("runs: unlimited")
        }

        if !activeApples.isEmpty {
            lines.append("apples:")
            for item in activeApples {
                lines.append("  - { type: \(item.resource.yamlType), limit: \(item.limit) }")
            }
            if activeApples.contains(where: { $0.resource == .copper || $0.resource == .bronze }) {
                lines.append("batch_refill: true")
            }
        }
        if serverPrefs.waitAPRegen {
            lines.append("natural_ap_wait_secs: 300")
        }
        if prefs.recordScreen { lines.append("record_screen: true") }
        if prefs.withdrawEnabled { lines.append("withdraw_on_defeat: true") }
        if prefs.stopOnFirstClearRewards { lines.append("stop_on_first_clear_rewards: true") }
        if prefs.stopOnCEGet { lines.append("stop_on_ce_get: true") }
        if prefs.screenshotBond { lines.append("screenshot_bond: true") }
        if prefs.skipServantFaceCardCheck { lines.append("skip_servant_face_card_check: true") }
        lines.append("treat_support_like_own_servant: \(prefs.treatSupportLikeOwnServant ? "true" : "false")")

        // Support block (exact src/config.rs::Support fields)
        lines.append("support:")
        lines.append("  mode: \(config.support.selectionMode.yamlValue)")
        if config.support.selectionMode == .preferred {
            lines.append("  fallback: \(config.support.fallbackTo.yamlValue)")
        }
        if let cls = config.support.supportClass.yamlValue {
            lines.append("  class_tab: \(cls)")
            if config.support.alsoCheckAll {
                lines.append("  also_check_all: true")
            }
        }
        if config.support.selectionMode == .preferred {
            lines.append("  swipes_per_update: \(max(1, prefs.supportSwipesPerUpdate))")
        }
        lines.append("  max_refreshes: \(max(0, prefs.supportMaxUpdates))")
        if config.support.selectionMode == .preferred &&
            (!config.support.preferredServants.isEmpty || !config.support.preferredCEs.isEmpty) {
            lines.append("  fga_preferred:")
            lines.append("    servants: [\(config.support.preferredServants.map(yamlQuoted).joined(separator: ", "))]")
            lines.append("    friend_names: [\(config.support.friendNames.map(yamlQuoted).joined(separator: ", "))]")
            lines.append("    equipped_ces: [\(config.support.preferredCEs.map(yamlQuoted).joined(separator: ", "))]")
            if config.support.mlb { lines.append("  mlb: true") }
            if config.support.friendsOnly { lines.append("  friends_only: true") }
            if config.support.maxAscended { lines.append("  max_ascended: true") }
            if config.support.skill1Max || config.support.skill2Max || config.support.skill3Max {
                let s1 = config.support.skill1Max ? "10" : "null"
                let s2 = config.support.skill2Max ? "10" : "null"
                let s3 = config.support.skill3Max ? "10" : "null"
                lines.append("  min_skills: [\(s1), \(s2), \(s3)]")
            }
            if config.support.grandServant { lines.append("  grand: true") }
            if let bond = config.support.bondCEEffect.yamlValue {
                lines.append("  bond_ce_effect: \(bond)")
            }
            if config.support.requireBothNormalAndRewardMatch {
                lines.append("  require_both_normal_and_reward_match: true")
            }
        }

        // The preview and the actual YAML use the same resolved Wave policies.
        do {
            let policies = try battleCardPolicies(config, waveCount: cardWaveCount(turnsYaml),
                                                 tracksOriginalOwners: turnsYaml.contains("order_change:"))
            if (policies.contains(where: \.usesAffinity) || config.shuffleCards == .noEffective)
                && !partyHasAffinityTemplates(partyKey: partyKey, workspaceRoot: workspaceRoot) {
                return .gated([FgaCompileGateItem(
                    kind: .missingCalibrationBlock, title: "カードの弱点・耐性の手本が未登録",
                    detail: "編成に両方の相性画像を登録してください。相性を使わない場合は、周回設定のカード欄にある「相性を使わない3色の順に変更」を選べます。弱点を使うシャッフルには引き続き手本が必要です。"
                )])
            }
            lines.append("card_order: fga")
            lines.append("wave_cards:")
            for (index, policy) in policies.enumerated() {
                lines.append("  \(index + 1):")
                lines.append("    card_priority: [\(policy.priority.joined(separator: ", "))]")
                lines.append("    rearrange_cards: \(policy.rearrange)")
                lines.append("    brave_chain: \(policy.brave.yamlValue)")
                lines.append("    chain_priority: [\(policy.chains.joined(separator: ", "))]")
                lines.append("    fga_chain_priority_enabled: \(policy.chainMode)")
                lines.append("    servant_priority: [\(policy.owners.joined(separator: ", "))]")
            }
            if let shuffleWhen = config.shuffleCards.yamlValue {
                lines.append("shuffle:")
                lines.append("  when: \(shuffleWhen)")
                lines.append("  wave: \(config.shuffleCardsWave)")
            }
        } catch {
            return .gated([FgaCompileGateItem(
                kind: .fgoCheckFailed, title: "カード設定を確認してください", detail: error.localizedDescription
            )])
        }
        if config.autoChooseTarget {
            lines.append("auto_choose_target: true")
        }

        // Top-level Quest.spam (FGA SkillSpam.kt parity)
        if !activeSpamEntries.isEmpty {
            lines.append("spam:")
            for entry in activeSpamEntries {
                guard let actorId = binding?.actorIdMap[entry.slot] else { continue }
                lines.append("  \(yamlQuoted(actorId)):")
                if let npYaml = entry.config.np.spam.yamlValue {
                    lines.append("    np:")
                    lines.append("      mode: \(npYaml)")
                    if !entry.config.np.waves.isEmpty {
                        lines.append("      waves: [\(entry.config.np.waves.map(String.init).joined(separator: ", "))]")
                    }
                }
                let activeSkills = entry.config.skills.enumerated().compactMap { idx, sk -> (Int, FgaSkillSpamConfig)? in
                    sk.spam.yamlValue != nil ? (idx + 1, sk) : nil
                }
                if !activeSkills.isEmpty {
                    lines.append("    skills:")
                    for (slotNum, sk) in activeSkills {
                        lines.append("      - slot: \(slotNum)")
                        lines.append("        mode: \(sk.spam.yamlValue!)")
                        if let t = sk.target.yamlValue {
                            lines.append("        target: \(t)")
                        }
                        if !sk.waves.isEmpty {
                            lines.append("        waves: [\(sk.waves.map(String.init).joined(separator: ", "))]")
                        }
                    }
                }
            }
        }

        // Similarity (emit only non-default overrides so Rust doesn't demand unused optional templates)
        let ft = prefs.fineTune
        let def = FgaFineTunePrefs.defaults
        var simLines: [String] = []
        if ft.minSimilarity != def.minSimilarity { simLines.append("  minimum: \(clamp(ft.minSimilarity, 50, 99))") }
        if ft.mlbSimilarity != def.mlbSimilarity { simLines.append("  mlb: \(clamp(ft.mlbSimilarity, 50, 99))") }
        if ft.stageCounterSimilarity != def.stageCounterSimilarity { simLines.append("  stage_counter: \(clamp(ft.stageCounterSimilarity, 50, 99))") }
        if ft.npCardTypeSimilarity != def.npCardTypeSimilarity { simLines.append("  np_card_type: \(clamp(ft.npCardTypeSimilarity, 50, 99))") }
        if ft.npCardDetectionSimilarity != def.npCardDetectionSimilarity { simLines.append("  np_card_detection: \(clamp(ft.npCardDetectionSimilarity, 50, 99))") }
        if !simLines.isEmpty {
            lines.append("similarity:")
            lines.append(contentsOf: simLines)
        }

        var timingLines: [String] = []
        if ft.waitMultiplier != def.waitMultiplier { timingLines.append("  wait_percent: \(clamp(ft.waitMultiplier, 50, 300))") }
        if ft.skillDelay != def.skillDelay { timingLines.append("  skill_ms: \(clamp(ft.skillDelay, 0, 5000))") }
        if ft.waitBeforeTurn != def.waitBeforeTurn { timingLines.append("  before_turn_ms: \(clamp(ft.waitBeforeTurn, 0, 5000))") }
        if ft.waitBeforeCards != def.waitBeforeCards { timingLines.append("  before_cards_ms: \(clamp(ft.waitBeforeCards, 0, 5000))") }
        if ft.waitAfterOrderChange != def.waitAfterOrderChange { timingLines.append("  after_swap_ms: \(clamp(ft.waitAfterOrderChange, 0, 5000))") }
        if ft.servantDetailsWait != def.servantDetailsWait { timingLines.append("  servant_details_wait_ms: \(clamp(ft.servantDetailsWait, 0, 5000))") }
        if ft.clickWaitTime != def.clickWaitTime || ft.swipeWaitTime != def.swipeWaitTime {
            timingLines.append("  gestures:")
            if ft.clickWaitTime != def.clickWaitTime { timingLines.append("    tap_ms: \(clamp(ft.clickWaitTime, 0, 5000))") }
            if ft.swipeWaitTime != def.swipeWaitTime { timingLines.append("    swipe_ms: \(clamp(ft.swipeWaitTime, 0, 5000))") }
        }
        if config.addRaidTurnDelay && config.raidTurnDelaySeconds > 0 {
            timingLines.append("  raid_turn_delay_secs: \(clamp(config.raidTurnDelaySeconds, 0, 60))")
        }
        if !timingLines.isEmpty {
            lines.append("timing:")
            lines.append(contentsOf: timingLines)
        }

        // Inherit calibrated blocks from baseYamlPath when present
        for blockName in ["flow", "skill_choice_dialogs", "command_spell", "loot", "mirror_canvas"] {
            if blockName == "loot" {
                if !lootYaml.isEmpty { lines.append(lootYaml.trimmingCharacters(in: .newlines)) }
            } else if let block = extractTopLevelBlock(blockName, from: baseYamlText) {
                lines.append(block.trimmingCharacters(in: .newlines))
            }
        }

        lines.append(turnsYaml.trimmingCharacters(in: .newlines))
        let yamlText = lines.joined(separator: "\n") + "\n"

        // Content-hashed immutable path: generated/<uuid>-<8hex>.yaml
        let generatedDir = dirRoot.appendingPathComponent("generated", isDirectory: true)
        try FileManager.default.createDirectory(at: generatedDir, withIntermediateDirectories: true)
        let hash = shortHash(yamlText)
        let yamlURL = generatedDir.appendingPathComponent("\(config.id)-\(hash).yaml")
        if !FileManager.default.fileExists(atPath: yamlURL.path) {
            try Data(yamlText.utf8).write(to: yamlURL, options: .atomic)
        }

        // Validate via real `fgo check --yaml-only` (and full `fgo check` if .local/catalog.json exists)
        let checkArgs: [String]
        let catalogExists = FileManager.default.fileExists(
            atPath: workspaceRoot.appendingPathComponent(".local/catalog.json").path
        )
        checkArgs = catalogExists ? ["check", yamlURL.path] : ["check", "--yaml-only", yamlURL.path]
        do {
            _ = try runProcess(fgoURL, arguments: checkArgs, cwd: workspaceRoot)
        } catch {
            return .gated([FgaCompileGateItem(
                kind: .fgoCheckFailed,
                title: "fgo check 検証に失敗しました",
                detail: error.localizedDescription
            )])
        }

        return .ready(yamlURL: yamlURL, yamlText: yamlText, confirmDeparture: confirmDeparture)
    }

    // MARK: - Panel YAML Compiler (Persistent Job Lifecycle + Policy Gates)

    static func compilePanelYAML(
        mode: FgaScriptMode,
        prefs: FgaPrefs,
        dirRoot: URL,
        panelActionBinary: URL
    ) throws -> FgaPanelCompileResult {
        guard let key = mode.panelBindingKey,
              let basePath = prefs.panelBindings[key]?.trimmingCharacters(in: .whitespacesAndNewlines),
              !basePath.isEmpty,
              FileManager.default.fileExists(atPath: basePath) else {
            return .gated([FgaCompileGateItem(
                kind: .missingBasePanelYaml,
                title: "\(mode.label) のベースパネル YAML が未紐付けです",
                detail: "キャリブレーション済みのパネル YAML を選択して紐付けてください。"
            )])
        }

        let baseURL = URL(fileURLWithPath: basePath)
        let baseDir = baseURL.deletingLastPathComponent()
        let baseText = try String(contentsOf: baseURL, encoding: .utf8)

        // Policy conflict & calibration gates before writing any derived job
        switch mode {
        case .lottery:
            if prefs.receiveEmbersWhenGiftBoxFull && !baseText.contains("on_full:") {
                return .gated([FgaCompileGateItem(
                    kind: .missingCalibrationBlock,
                    title: "プレゼントボックス満杯受取（on_full）定義がありません",
                    detail: "ベースパネル YAML に on_full とプレボ認識パネル定義を追加してください。"
                )])
            }
        case .servantEnhancement:
            if prefs.servantEnhancement.shouldPerformAscension && !baseText.contains("ascend_to:") {
                return .gated([FgaCompileGateItem(
                    kind: .missingCalibrationBlock,
                    title: "霊基再臨パネル（ascend_to）定義がありません",
                    detail: "自動再臨を使うにはベースパネル YAML に再臨パネルと ascend_to を設定してください。"
                )])
            }
        default:
            break
        }

        var patched = patchPanelYAML(baseText: baseText, baseDir: baseDir, mode: mode, prefs: prefs)
        if mode == .giftBox {
            // panel-action edits the policy tree (flow style or items) and
            // checks the gold ember template; a line rewrite could miss both.
            // Its block-style output keeps one image path per line, which
            // patchPanelYAML then resolves (it no longer rewrites gift limits).
            let limits = "{\"max_stack\":\(max(1, prefs.maxGoldEmberSetSize)),"
                + "\"max_total\":\(max(1, prefs.maxGoldEmberTotalCount)),\"gold_item\":\"gold_xp\"}"
            do {
                let output = try runProcess(
                    panelActionBinary,
                    arguments: [baseURL.path, "--set-gift-limits", limits],
                    cwd: baseDir,
                    stdinData: Data(baseText.utf8)
                )
                guard let result = try JSONSerialization.jsonObject(with: Data(output.utf8)) as? [String: Any],
                      let yaml = result["yaml"] as? String, let changed = result["changed"] as? Bool else {
                    throw NSError(domain: "FgaYamlCompiler", code: 1, userInfo: [
                        NSLocalizedDescriptionKey: "panel-action の応答を読めません: \(output)"
                    ])
                }
                patched = (patchPanelYAML(baseText: yaml, baseDir: baseDir, mode: mode, prefs: prefs).text, changed)
            } catch {
                return .gated([FgaCompileGateItem(
                    kind: .missingCalibrationBlock,
                    title: "本家の金種火の上限をベース YAML に反映できません",
                    detail: error.localizedDescription
                )])
            }
        }
        if !patched.changed {
            return .ready(yamlURL: baseURL, mintedNewJob: false)
        }
        // Only the gift box has a reviewed path from dialog values to a derived
        // job (#36). Other modes keep base keys the dialog turned off (such as
        // ascend_to), so they stay gated until their own issues fix the patch.
        guard mode == .giftBox else {
            return .gated([FgaCompileGateItem(
                kind: .panelValidationFailed,
                title: "\(mode.label) のダイアログの値はまだ派生ジョブに反映できません",
                detail: "ダイアログの値がベースパネル YAML と異なります。ベースパネル YAML を編集して値を合わせてから開始してください。"
            )])
        }

        let jobHash = shortHash(patched.text)
        let derivedText = replaceJobName(in: patched.text, suffix: jobHash)

        // Validate via `panel-action --validate-stdin` before persisting
        do {
            _ = try runProcess(
                panelActionBinary,
                arguments: [baseURL.path, "--validate-stdin"],
                cwd: baseDir,
                stdinData: Data(derivedText.utf8)
            )
        } catch {
            return .gated([FgaCompileGateItem(
                kind: .panelValidationFailed,
                title: "panel-action 設定検証エラー",
                detail: error.localizedDescription
            )])
        }

        let panelJobsDir = dirRoot.appendingPathComponent("panel_jobs", isDirectory: true)
        try FileManager.default.createDirectory(at: panelJobsDir, withIntermediateDirectories: true)
        let outURL = panelJobsDir.appendingPathComponent("\(key)-\(jobHash).yaml")
        if !FileManager.default.fileExists(atPath: outURL.path) {
            try Data(derivedText.utf8).write(to: outURL, options: .atomic)
        }
        return .ready(yamlURL: outURL, mintedNewJob: true)
    }

    // MARK: - Helpers

    private static func patchPanelYAML(
        baseText: String,
        baseDir: URL,
        mode: FgaScriptMode,
        prefs: FgaPrefs
    ) -> (text: String, changed: Bool) {
        var lines = baseText.components(separatedBy: .newlines)
        var changed = false

        // Resolve relative image: paths to absolute paths when minting a derived job
        var resolvedLines = lines
        for idx in resolvedLines.indices {
            let line = resolvedLines[idx]
            if let range = line.range(of: "image:") {
                let prefix = String(line[..<range.upperBound])
                let rest = String(line[range.upperBound...]).trimmingCharacters(in: .whitespaces)
                let unquoted = rest.trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                if !unquoted.isEmpty && !unquoted.hasPrefix("/") {
                    let absPath = baseDir.appendingPathComponent(unquoted).standardizedFileURL.path
                    resolvedLines[idx] = "\(prefix) \(yamlQuoted(absPath))"
                }
            }
        }
        lines = resolvedLines

        func replaceScalar(named key: String, newValue: String) {
            for idx in lines.indices {
                let trimmed = lines[idx].trimmingCharacters(in: .whitespaces)
                if trimmed.hasPrefix("\(key):") {
                    let indent = String(lines[idx].prefix { $0 == " " || $0 == "\t" })
                    let existing = String(trimmed.dropFirst(key.count + 1)).trimmingCharacters(in: .whitespaces)
                    if existing != newValue {
                        lines[idx] = "\(indent)\(key): \(newValue)"
                        changed = true
                    }
                    return
                }
            }
        }

        switch mode {
        case .friendGacha:
            if prefs.shouldLimitFP {
                replaceScalar(named: "max_summons", newValue: "\(max(1, prefs.limitFP))")
            }
        case .servantEnhancement:
            // Mutually exclusive redirect: Ascension takes precedence over Grail
            if prefs.servantEnhancement.shouldRedirectAscension {
                replaceScalar(named: "redirect", newValue: "ascension")
            } else if prefs.servantEnhancement.shouldRedirectGrail {
                replaceScalar(named: "redirect", newValue: "grail")
            }
        case .ceBomb:
            let rarity = max(1, min(2, prefs.ceBombTargetRarity))
            replaceScalar(named: "max_rarity", newValue: "\(rarity)")
        default:
            break
        }

        return (lines.joined(separator: "\n"), changed)
    }

    private static func replaceJobName(in text: String, suffix: String) -> String {
        var lines = text.components(separatedBy: .newlines)
        for idx in lines.indices {
            let trimmed = lines[idx].trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("job:") && !lines[idx].hasPrefix(" ") {
                let base = String(trimmed.dropFirst(4))
                    .trimmingCharacters(in: .whitespaces)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                lines[idx] = "job: \(yamlQuoted("\(base)-\(suffix)"))"
                return lines.joined(separator: "\n")
            }
        }
        return text
    }

    struct BattleCardPolicy {
        var priority: [String]
        var rearrange: Bool
        var brave: FgaBraveChain
        var chains: [String]
        var chainMode: Bool
        var owners: [String]

        var usesAffinity: Bool { priority.count == 9 }
        var preview: String {
            let resolvedBrave = !chainMode && brave == .always ? FgaBraveChain.withNP : brave
            let owner = owners.isEmpty ? "なし" : owners.joined(separator: ", ")
            let chain = chainMode ? (chains.isEmpty ? "ON（候補なし）" : chains.joined(separator: ", ")) : "OFF"
            return "カード：\(priority.joined(separator: ", ")) ／ 所属：\(owner) ／ チェイン：\(chain) ／ Brave：\(resolvedBrave.label) ／ 並べ替え：\(rearrange ? "あり" : "なし")"
        }
    }

    // The generated output from import-turns is ordinary block YAML. Legacy YAML may use
    // inline turns; final field and wave validation still belongs to the Rust parser.
    private static func cardWaveCount(_ turnsYaml: String) -> Int {
        let regex = try! NSRegularExpression(pattern: #"(?m)(?:^|[-{,])[ \t]*wave:[ \t]*([0-9]+)"#)
        let ns = turnsYaml as NSString
        return regex.matches(in: turnsYaml, range: NSRange(location: 0, length: ns.length))
            .compactMap { Int(ns.substring(with: $0.range(at: 1))) }
            .max() ?? 1
    }

    static func explicitColorOnlyPriority(_ input: String) -> String? {
        var sample = FgaBattleConfig()
        sample.cardPriority = input
        let count = input.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n").count
        guard let policies = try? battleCardPolicies(sample, waveCount: count),
              policies.contains(where: \.usesAffinity) else { return nil }
        return policies.map { policy in
            guard policy.usesAffinity else { return policy.priority.map { String($0.prefix(1)) }.joined(separator: ",") }
            var seen = Set<Character>()
            return policy.priority.compactMap { value in
                guard let color = value.last, seen.insert(color).inserted else { return nil }
                return String(color)
            }.joined(separator: ",")
        }.joined(separator: "\n")
    }

    static func battleCardPolicies(_ config: FgaBattleConfig, waveCount: Int, tracksOriginalOwners: Bool = false) throws -> [BattleCardPolicy] {
        func row(_ text: String) -> [String] {
            text.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        }
        func values(_ row: String) -> [String] {
            row.components(separatedBy: ",").map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        }
        func at<T>(_ items: [T], _ wave: Int, _ fallback: T) -> T {
            items.isEmpty ? fallback : items[min(items.count - 1, wave - 1)]
        }
        func fail(_ wave: Int, _ message: String) -> NSError {
            NSError(domain: "FgaCardPolicy", code: 1, userInfo: [NSLocalizedDescriptionKey: "Wave \(wave)：\(message)"])
        }
        guard (1...255).contains(waveCount) else { throw fail(waveCount, "Wave数が不正です。") }
        if config.shuffleCards != .none && !(1...waveCount).contains(config.shuffleCardsWave) {
            throw fail(config.shuffleCardsWave, "シャッフル対象に指定された Wave はありません。対象を Wave 1〜\(waveCount) に変更するか、シャッフルを無効にしてください。")
        }
        let priorities = row(config.cardPriority)
        let chains = row(config.chainPriority)
        let owners = row(config.servantPriority)
        return try (1...waveCount).map { wave in
            let p = values(at(priorities, wave, "")).map {
                switch $0.uppercased() {
                case "XB", "BUSTER": return "B"
                case "XA", "ARTS": return "A"
                case "XQ", "QUICK": return "Q"
                default: return $0.uppercased()
                }
            }
            let colors = ["B":"Buster", "A":"Arts", "Q":"Quick"]
            let priority: [String]
            if p.count == 3 && Set(p) == Set(colors.keys) {
                priority = p.compactMap { colors[$0] }
            } else if p.count == 9 && Set(p) == Set(["WB", "WA", "WQ", "B", "A", "Q", "RB", "RA", "RQ"]) {
                priority = p
            } else {
                throw fail(wave, "カード優先順は重複のない3色、または弱点・通常・耐性の9種類をカンマで指定してください。")
            }
            var enabled: [String] = []
            let chainMode = at(config.useChainPriorityPerWave, wave, config.useChainPriority)
            if chainMode {
                let text = at(chains, wave, "")
                let valid = ["mighty":"Mighty", "buster":"Buster", "arts":"Arts", "quick":"Quick", "brave":"Brave", "avoid":"Avoid"]
                var seen = Set<String>()
                for raw in text.isEmpty ? [] : values(text) {
                    let disabled = raw.hasPrefix("!")
                    let name = (disabled ? String(raw.dropFirst()) : raw).lowercased()
                    // Older Mac JSON used the group "Color"; it wasn't emitted by Android v3094.
                    let choices = name == "color" ? ["Buster", "Arts", "Quick"] : valid[name].map { [$0] } ?? []
                    guard !choices.isEmpty, choices.allSatisfy({ !seen.contains($0) }) else {
                        throw fail(wave, "不明または重複したチェイン「\(raw)」。無効項目は !Arts のように指定できます。")
                    }
                    seen.formUnion(choices)
                    if !disabled { enabled.append(contentsOf: choices) }
                }
            }
            var ownerPolicy: [String] = []
            if at(config.useServantPriorityPerWave, wave, config.useServantPriority) {
                var seen = Set<Int>()
                for token in values(at(owners, wave, "")) {
                    guard let slot = Int(token), (1...6).contains(slot), seen.insert(slot).inserted else {
                        throw fail(wave, "所属優先は重複のない枠番号1〜6を指定してください。")
                    }
                    if slot <= 3 && !tracksOriginalOwners {
                        ownerPolicy.append(String(slot))
                    } else {
                        guard let actor = config.macBinding?.actorIdMap[slot], !actor.isEmpty,
                              actor.utf8.count <= 64,
                              actor.utf8.allSatisfy({ (97...122).contains($0) || (48...57).contains($0) || $0 == 45 }) else {
                            throw fail(wave, "枠\(slot)を元のサーヴァントとして追跡するため、登録済みの actor ID が必要です。未登録のまま優先順を変えて起動しません。")
                        }
                        let value = "{actor: \(yamlQuoted(actor))}"
                        guard !ownerPolicy.contains(value) else { throw fail(wave, "同じ actor ID を重ねて指定できません。") }
                        ownerPolicy.append(value)
                    }
                }
            }
            return BattleCardPolicy(priority: priority, rearrange: at(config.rearrangeCards, wave, false),
                                    brave: at(config.braveChains, wave, .none), chains: enabled, chainMode: chainMode, owners: ownerPolicy)
        }
    }

    private static func partyHasAffinityTemplates(partyKey: String, workspaceRoot: URL) -> Bool {
        let catalogURL = workspaceRoot.appendingPathComponent(".local/catalog.json")
        guard let data = try? Data(contentsOf: catalogURL),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let parties = obj["parties"] as? [String: Any],
              let entry = parties[partyKey] as? [String: Any],
              let templates = entry["templates"] as? String else {
            return false
        }
        let dir = workspaceRoot.appendingPathComponent(".local").appendingPathComponent(templates)
        return FileManager.default.fileExists(atPath: dir.appendingPathComponent("card-affinity-weak.png").path)
            && FileManager.default.fileExists(atPath: dir.appendingPathComponent("card-affinity-resist.png").path)
    }

    private static func selectedApples(
        prefs: FgaPrefs,
        serverPrefs: FgaServerPrefs
    ) -> [(resource: FgaRefillResource, limit: Int)] {
        serverPrefs.refill.resources.compactMap { res in
            if res == .sq && prefs.hideSQInAPResources { return nil }
            let count = serverPrefs.count(for: res)
            guard count > 0 else { return nil }
            return (res, count)
        }
    }

    private static func collectActiveSpam(config: FgaBattleConfig) -> [(slot: Int, config: FgaServantSpamConfig)] {
        config.spam.prefix(3).enumerated().compactMap { idx, member in
            let hasNp = member.np.spam != .none
            let hasSkill = member.skills.contains { $0.spam != .none }
            return (hasNp || hasSkill) ? (idx + 1, member) : nil
        }
    }

    private static func extractTopLevelScalar(_ key: String, from text: String?) -> String? {
        guard let text = text else { return nil }
        let prefix = "\(key):"
        for line in text.components(separatedBy: .newlines) where !line.hasPrefix(" ") && !line.hasPrefix("\t") {
            if line.hasPrefix(prefix) {
                return String(line.dropFirst(prefix.count))
                    .trimmingCharacters(in: .whitespaces)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                    .nilIfEmpty
            }
        }
        return nil
    }

    private static func hasTopLevelBlock(_ key: String, in text: String?) -> Bool {
        extractTopLevelBlock(key, from: text) != nil
    }

    private static func extractTopLevelBlock(_ key: String, from text: String?) -> String? {
        guard let text = text else { return nil }
        let lines = text.components(separatedBy: .newlines)
        var captured: [String] = []
        var active = false
        for line in lines {
            // Rust's import-turns serializer emits valid indentationless YAML sequences.
            if active && (line == "-" || line.hasPrefix("- ") || line.hasPrefix("-\t")) {
                captured.append(line)
                continue
            }
            if !line.hasPrefix(" ") && !line.hasPrefix("\t") && !line.trimmingCharacters(in: .whitespaces).isEmpty && !line.hasPrefix("#") {
                if active { break }
                if line.hasPrefix("\(key):") {
                    active = true
                    captured.append(line)
                }
            } else if active {
                captured.append(line)
            }
        }
        return captured.isEmpty ? nil : captured.joined(separator: "\n")
    }

    private static func yamlQuoted(_ value: String) -> String {
        let escaped = value
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
            .replacingOccurrences(of: "\n", with: "\\n")
        return "\"\(escaped)\""
    }

    private static func clamp(_ v: Int, _ lo: Int, _ hi: Int) -> Int {
        max(lo, min(hi, v))
    }

    static func shortHash(_ text: String) -> String {
        let digest = SHA256.hash(data: Data(text.utf8))
        return digest.prefix(4).map { String(format: "%02x", $0) }.joined()
    }

    private static func runProcess(
        _ executable: URL,
        arguments: [String],
        cwd: URL,
        stdinData: Data? = nil
    ) throws -> String {
        let proc = Process()
        let out = Pipe()
        proc.executableURL = executable
        proc.currentDirectoryURL = cwd
        proc.arguments = arguments
        proc.standardOutput = out
        proc.standardError = out
        if let stdinData = stdinData {
            let input = Pipe()
            proc.standardInput = input
            try proc.run()
            input.fileHandleForWriting.write(stdinData)
            input.fileHandleForWriting.closeFile()
        } else {
            try proc.run()
        }
        let data = out.fileHandleForReading.readDataToEndOfFile()
        proc.waitUntilExit()
        let text = String(decoding: data, as: UTF8.self)
        guard proc.terminationStatus == 0 else {
            throw NSError(domain: "FgaYamlCompiler", code: Int(proc.terminationStatus), userInfo: [
                NSLocalizedDescriptionKey: text.trimmingCharacters(in: .whitespacesAndNewlines)
            ])
        }
        return text
    }
}

private extension String {
    var nilIfEmpty: String? {
        isEmpty ? nil : self
    }
}
