import Foundation

// MARK: - Server readiness

/// What has been verified for a game server, which recognition templates are
/// missing here, and what still needs checking. Selecting a server does not
/// make it supported. Template paths follow Rust's `GameServer::templates`
/// and `localized` (src/config.rs).
struct FgaServerReadiness: Equatable {
    enum Level: String {
        case reference
        case partial
        case untested
    }

    /// The templates the battle loop reads (`local_assets` in
    /// src/native_vision/classic.rs and the list in docs/epic2/servers.md).
    static let battleTemplates = [
        "screen_support/button_support_form_confirm.png",
        "screen_support/dialog_refresh_support.png",
        "screen_team_confirm/button_mission_start.png",
        "battle/screen_battle.png",
        "battle/button_battle_speed_1.png",
        "battle/button_battle_speed_2.png",
        "battle-result/text_battle_result_equip_level_up.png",
        "battle-result/text_battle_result_loot_event.png",
        "battle-result/text_battle_result_loot.png",
        "battle-result/text_battle_result_bond.png",
        "battle-result/text_battle_result_exp.png",
        "battle-result/text_battle_result_bond_level_up.png",
        "battle-result/text_battle_result_master_level_up.png",
        "battle-result/text_battle_result_continue.png",
        "battle-result/text_battle_result_friend_request.png",
        "battle-result/dialog_ap_recovery.png"
    ]

    let server: FgaGameServer
    let level: Level
    let verified: [String]
    let missingTemplates: [String]
    /// The template folder, relative to the workspace.
    let templateFolder: String
    let requiredChecks: [String]

    /// The English and Korean templates are the user's own; Rust refuses to
    /// start without them.
    static func usesRegisteredTemplates(_ server: FgaGameServer) -> Bool {
        server == .en || server == .kr
    }

    static func templateFolder(for server: FgaGameServer) -> String {
        usesRegisteredTemplates(server)
            ? ".local/servers/\(server.yamlCode)/templates"
            : ".local/upstream/mash/src-tauri/resources/servers/\(server.yamlCode)/templates"
    }

    static func templateFile(_ name: String, for server: FgaGameServer) -> String {
        let folder = templateFolder(for: server)
        guard usesRegisteredTemplates(server) else { return "\(folder)/\(name)" }
        let leaf = name.split(separator: "/").last.map(String.init) ?? name
        return "\(folder)/server-\(server.yamlCode)-\(leaf)"
    }

    static func check(_ server: FgaGameServer, workspaceRoot: URL,
                      fileExists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }) -> FgaServerReadiness {
        let missing = battleTemplates.filter { name in
            !fileExists(workspaceRoot.appendingPathComponent(templateFile(name, for: server)).path)
        }
        let inspect = "保存した画面で `fgo inspect` を実行し、サポート選択から次の周回までの各画面の判定を確かめる"
        let device = "監視しながら実機で回復なしの1周を確かめる"
        switch server {
        case .jp:
            return FgaServerReadiness(server: server, level: .reference,
                                      verified: ["基準のサーバー。検証の範囲は docs/verification.md の記録のとおり"],
                                      missingTemplates: missing, templateFolder: templateFolder(for: server),
                                      requiredChecks: missing.isEmpty ? [] : ["scripts/prepare.sh で固定版 Mash を取得する"])
        case .cn:
            return FgaServerReadiness(server: server, level: .partial,
                                      verified: ["保存画像での戦闘結果（報酬・絆レベルアップ）の判定",
                                                 "保存画像での敵6体の配置（共通部分）"],
                                      missingTemplates: missing, templateFolder: templateFolder(for: server),
                                      requiredChecks: [inspect, "AP 回復の画面を保存画像で確かめる", device])
        case .tw:
            return FgaServerReadiness(server: server, level: .untested,
                                      verified: ["固定版 Mash の手本の有無だけ（画面の判定は未検証）"],
                                      missingTemplates: missing, templateFolder: templateFolder(for: server),
                                      requiredChecks: [inspect, "手本がない画面に来たときに止まることを確かめる", device])
        case .en, .kr:
            return FgaServerReadiness(server: server, level: .untested,
                                      verified: ["別の言語の手本を参照しないことを代替画像で検査しただけ（実際の画面は未検証）"],
                                      missingTemplates: missing, templateFolder: templateFolder(for: server),
                                      requiredChecks: ["docs/epic2/servers.md の手順で16種類の手本を登録する", inspect, device])
        }
    }

    /// Whether `fgo check` can accept a run for this server here. Missing
    /// fixed templates for Taiwan only stop the run at those screens.
    var canStart: Bool {
        missingTemplates.isEmpty || server == .tw
    }

    var badge: String {
        if !canStart { return "手本不足" }
        switch level {
        case .reference: return "基準"
        case .partial: return "一部検証"
        case .untested: return "未検証"
        }
    }

    var summary: String {
        switch (level, canStart) {
        case (_, false): return "\(server.label): 手本が足りないため周回を始められません"
        case (.reference, true): return "\(server.label): 基準のサーバー"
        case (.partial, true): return "\(server.label): 一部の画面だけ検証済み。周回は未検証です"
        case (.untested, true): return "\(server.label): 周回は未検証です"
        }
    }

    var lines: [String] {
        var out = ["検証済みの範囲: " + verified.joined(separator: "、")]
        if !missingTemplates.isEmpty {
            let names = missingTemplates.map { $0.split(separator: "/").last.map(String.init) ?? $0 }
            out.append("不足している手本（\(missingTemplates.count)件、\(templateFolder)）: " + names.joined(separator: "、"))
        }
        if !requiredChecks.isEmpty {
            out.append("必要な検証: " + requiredChecks.joined(separator: "／"))
        }
        return out
    }
}

// MARK: - Bindings an imported config still needs

enum FgaBindingCheck {
    static func notes(for config: FgaBattleConfig, workspaceRoot: URL,
                      fileExists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }) -> [FgaTransferNote] {
        var notes: [FgaTransferNote] = []
        func need(_ key: String, _ detail: String) {
            notes.append(FgaTransferNote(key: key, status: .needsBinding, detail: detail))
        }
        let binding = config.macBinding
        var baseKeys: Set<String> = []
        if let path = binding?.baseYamlPath {
            if fileExists(path), let text = try? String(contentsOfFile: path, encoding: .utf8) {
                baseKeys = Set(FgaYamlParser(text).parseDocument().entries.map(\.key))
            } else {
                need("baseYamlPath", "継承元の YAML（\(URL(fileURLWithPath: path).lastPathComponent)）が見つかりません。開始時の「Mac 用の紐付け」で選び直してください。")
            }
        }
        let partyKey = binding?.partyKey?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if partyKey.isEmpty && !baseKeys.contains("party") {
            need("party", "編成: .local/catalog.json に登録した編成を、開始時の「Mac 用の紐付け」で選んでください（旧 YAML を継承元にしても構いません）。")
        }
        if binding?.apCost == nil && !baseKeys.contains("ap_cost") {
            need("ap_cost", "AP 回復を使う場合は、開始時にクエストの消費 AP を入力してください。")
        }
        let command = config.skillCommand.trimmingCharacters(in: .whitespacesAndNewlines)
        if !command.isEmpty {
            do {
                let steps = try FgaSkillCommandParser.parse(command)
                if FgaSkillCommandParser.containsCommandSpell(steps) && !baseKeys.contains("command_spell") {
                    need("command_spell", "令呪: command_spell を持つベース YAML の継承が必要です。")
                }
                if FgaSkillCommandParser.containsChoiceOrTwoAlly(steps) && !baseKeys.contains("skill_choice_dialogs") {
                    need("skill_choice_dialogs", "選択式・2体対象のスキル: skill_choice_dialogs を持つベース YAML の継承が必要です。")
                }
            } catch {
                notes.append(FgaTransferNote(key: "autoskill_cmd", status: .unconvertible,
                                             detail: "スキルコマンドを Mac の構文で読めません（\(error.localizedDescription)）。開始時に止まります。"))
            }
        }
        let spamSlots = config.spam.prefix(3).enumerated().compactMap { index, member -> Int? in
            member.np.spam != .none || member.skills.contains { $0.spam != .none } ? index + 1 : nil
        }
        let unbound = spamSlots.filter { binding?.actorIdMap[$0]?.isEmpty ?? true }
        if !unbound.isEmpty {
            need("spam_x", "連打: 前衛 \(unbound.map(String.init).joined(separator: "・")) の actor ID を周回設定の詳細で紐付けてください。")
        }
        let tokens = config.cardPriority.uppercased()
            .components(separatedBy: CharacterSet(charactersIn: ",\n"))
            .map { $0.trimmingCharacters(in: .whitespaces) }
        if tokens.contains(where: { $0.count == 2 && ($0.hasPrefix("W") || $0.hasPrefix("R")) }) || config.shuffleCards == .noEffective {
            need("card_priority", "カードの相性: 編成に弱点・耐性の手本を登録してください（登録しない場合は3色の順に変更できます）。")
        }
        if !config.materials.isEmpty {
            need("battle_config_mat", "素材 \(config.materials.count) 件: 素材の画像を登録してください（未登録なら開始時に止まります）。")
        }
        let support = config.support
        if !support.preferredServants.isEmpty || !support.preferredCEs.isEmpty || !support.friendNames.isEmpty {
            need("support", "サポート: 希望サーヴァント・礼装・フレンドの画像をサポート画像に登録してください。")
        }
        return notes
    }
}

// MARK: - Two-step import

struct FgaReportSection: Identifiable, Equatable {
    var id: String { title }
    let title: String
    let lines: [String]
}

struct FgaImportCandidate: Identifiable {
    var id: String { config.id }
    var config: FgaBattleConfig
    let source: String
    let format: FgaImportFormat
    var notes: [FgaTransferNote]
    var budget: FgaLegacyBudget?
    var readiness: FgaServerReadiness?

    func notes(_ status: FgaTransferStatus) -> [FgaTransferNote] {
        notes.filter { $0.status == status }
    }

    /// The import report, most important first. Converted and defaulted keys
    /// are listed on one line each.
    var sections: [FgaReportSection] {
        var out: [FgaReportSection] = []
        let detailed: [FgaTransferStatus] = [.caution, .conflict, .unconvertible, .notImported, .needsBinding, .storedOnly, .inherited]
        for status in detailed {
            let lines = notes(status).map(\.detail)
            if !lines.isEmpty { out.append(FgaReportSection(title: status.label, lines: lines)) }
            if status == .needsBinding, let readiness = readiness, readiness.level != .reference || !readiness.canStart {
                out.append(FgaReportSection(title: "サーバー " + readiness.summary, lines: readiness.lines))
            }
        }
        for status in [FgaTransferStatus.defaulted, .converted] {
            let keys = notes(status).map(\.key)
            if !keys.isEmpty {
                out.append(FgaReportSection(title: "\(status.label)（\(keys.count) 項目）", lines: [keys.joined(separator: "、")]))
            }
        }
        return out
    }
}

struct FgaImportFailure: Equatable {
    let source: String
    let message: String
}

struct FgaImportPreview: Identifiable {
    let id = UUID()
    var candidates: [FgaImportCandidate]
    var failures: [FgaImportFailure]

    var summary: String {
        var parts = ["\(candidates.count) 件を取り込めます"]
        let losses = candidates.filter { !$0.notes(.unconvertible).isEmpty || !$0.notes(.notImported).isEmpty }.count
        if losses > 0 { parts.append("\(losses) 件に変換できない・取り込まない項目があります") }
        let cautions = candidates.filter { !$0.notes(.caution).isEmpty }.count
        if cautions > 0 { parts.append("\(cautions) 件に確かめてほしい点があります") }
        if !failures.isEmpty { parts.append("\(failures.count) 件のファイルを読めません") }
        return parts.joined(separator: "。") + "。取り込むまで何も保存しません。"
    }
}

enum FgaConfigTransfer {
    /// Reads the files and reports what each config would bring, without
    /// writing anything. Cancelling just drops the preview.
    static func preview(urls: [URL], store: FgaStore, workspaceRoot: URL,
                        fileExists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }) -> FgaImportPreview {
        var decoded: [(source: String, item: FgaDecodedConfig)] = []
        var failures: [FgaImportFailure] = []
        for url in urls {
            let name = url.lastPathComponent
            do {
                let ext = url.pathExtension.lowercased()
                if ext == "yaml" || ext == "yml" {
                    decoded.append((name, try store.importLegacyQuestYAMLWithNotes(at: url)))
                } else {
                    let items = try store.decodeImportData(Data(contentsOf: url))
                    for (index, item) in items.enumerated() {
                        decoded.append((items.count == 1 ? name : "\(name) の \(index + 1) 件目", item))
                    }
                }
            } catch {
                failures.append(FgaImportFailure(source: name, message: error.localizedDescription))
            }
        }
        return preview(decoded: decoded, failures: failures, store: store, workspaceRoot: workspaceRoot, fileExists: fileExists)
    }

    static func preview(decoded: [(source: String, item: FgaDecodedConfig)], failures: [FgaImportFailure],
                        store: FgaStore, workspaceRoot: URL,
                        fileExists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }) -> FgaImportPreview {
        let existing = store.listConfigs()
        var takenIds = Set(existing.map(\.id))
        var takenNames = Set(existing.map(\.name))
        var candidates: [FgaImportCandidate] = []
        for (source, item) in decoded {
            var config = item.config
            var notes = item.notes
            if takenIds.contains(config.id) {
                notes.insert(FgaTransferNote(key: "id", status: .conflict,
                                             detail: "ID が既存または同時に取り込む設定と同じです。既存の設定と生成済み YAML は変えず、新しい ID で追加します。"), at: 0)
            }
            takenIds.insert(config.id)
            // Every import gets a fresh ID, so its generated YAML never shares a path with an older run.
            config.id = UUID().uuidString
            if takenNames.contains(config.name) {
                notes.insert(FgaTransferNote(key: "name", status: .conflict,
                                             detail: "同名の設定「\(config.name)」があります。既存の設定は変えず、別の設定として追加します。"), at: 0)
            }
            takenNames.insert(config.name)
            notes += FgaBindingCheck.notes(for: config, workspaceRoot: workspaceRoot, fileExists: fileExists)
            let readiness = config.server.map { FgaServerReadiness.check($0, workspaceRoot: workspaceRoot, fileExists: fileExists) }
            candidates.append(FgaImportCandidate(config: config, source: source, format: item.format, notes: notes,
                                                 budget: item.budget, readiness: readiness))
        }
        return FgaImportPreview(candidates: candidates, failures: failures)
    }

    /// Saves the previewed configs as new ones; nothing existing changes.
    static func commit(_ preview: FgaImportPreview, store: FgaStore) throws -> [FgaBattleConfig] {
        try store.addImportedConfigs(preview.candidates.map(\.config))
    }

    /// What an Android export of these configs leaves out.
    static func exportReport(_ configs: [FgaBattleConfig], store: FgaStore) -> [String] {
        configs.flatMap { config in
            store.androidExportNotes(config).map { "\(config.name): \($0.detail)" }
        }
    }
}
