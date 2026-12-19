import Foundation
import CoreFoundation

final class FgaStore {
    let dirRoot: URL
    private let fm = FileManager.default
    private let encoder: JSONEncoder
    private let decoder: JSONDecoder

    init(dirRoot: URL) {
        self.dirRoot = dirRoot
        let enc = JSONEncoder()
        enc.outputFormatting = [.prettyPrinted, .sortedKeys]
        self.encoder = enc
        self.decoder = JSONDecoder()
    }

    var prefsURL: URL { dirRoot.appendingPathComponent("prefs.json") }
    var battleConfigsDir: URL { dirRoot.appendingPathComponent("battle_configs", isDirectory: true) }
    var generatedDir: URL { dirRoot.appendingPathComponent("generated", isDirectory: true) }
    var panelJobsDir: URL { dirRoot.appendingPathComponent("panel_jobs", isDirectory: true) }

    func ensureDirectories() throws {
        for dir in [dirRoot, battleConfigsDir, generatedDir, panelJobsDir] {
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        }
    }

    func loadPrefs() -> FgaPrefs {
        guard let data = try? Data(contentsOf: prefsURL),
              var decoded = try? decoder.decode(FgaPrefs.self, from: data) else {
            var defaults = FgaPrefs()
            defaults.dirRoot = dirRoot.path
            return defaults
        }
        if decoded.dirRoot.isEmpty {
            decoded.dirRoot = dirRoot.path
        }
        return decoded
    }

    func savePrefs(_ prefs: FgaPrefs) throws {
        try ensureDirectories()
        let data = try encoder.encode(prefs)
        try data.write(to: prefsURL, options: .atomic)
    }

    func configURL(id: String) -> URL {
        battleConfigsDir.appendingPathComponent("\(id).json")
    }

    func listConfigs(server: FgaGameServer? = nil) -> [FgaBattleConfig] {
        guard let files = try? fm.contentsOfDirectory(at: battleConfigsDir, includingPropertiesForKeys: nil) else {
            return []
        }
        let prefs = loadPrefs()
        let orderIndex = Dictionary(uniqueKeysWithValues: prefs.battleConfigList.enumerated().map { ($1, $0) })
        let all: [FgaBattleConfig] = files
            .filter { $0.pathExtension.lowercased() == "json" }
            .compactMap { url in
                guard let data = try? Data(contentsOf: url) else { return nil }
                return try? decoder.decode(FgaBattleConfig.self, from: data)
            }
            .filter { cfg in
                guard let server = server else { return true }
                return cfg.server == nil || cfg.server == server
            }
        return all.sorted { a, b in
            let ia = orderIndex[a.id] ?? Int.max
            let ib = orderIndex[b.id] ?? Int.max
            if ia != ib { return ia < ib }
            return a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
        }
    }

    func loadConfig(id: String) -> FgaBattleConfig? {
        guard let data = try? Data(contentsOf: configURL(id: id)) else { return nil }
        return try? decoder.decode(FgaBattleConfig.self, from: data)
    }

    func saveConfig(_ config: FgaBattleConfig) throws {
        try ensureDirectories()
        let data = try encoder.encode(config)
        try data.write(to: configURL(id: config.id), options: .atomic)
        var prefs = loadPrefs()
        if !prefs.battleConfigList.contains(config.id) {
            prefs.battleConfigList.append(config.id)
            try savePrefs(prefs)
        }
    }

    func deleteConfig(id: String) throws {
        let url = configURL(id: id)
        if fm.fileExists(atPath: url.path) {
            try fm.removeItem(at: url)
        }
        var prefs = loadPrefs()
        prefs.battleConfigList.removeAll { $0 == id }
        for server in FgaGameServer.allCases {
            var sp = prefs.serverPrefs(for: server)
            if sp.selectedAutoSkillConfig == id {
                sp.selectedAutoSkillConfig = ""
                prefs.setServerPrefs(sp, for: server)
            }
        }
        try savePrefs(prefs)
    }

    // MARK: - Import without overwriting

    /// Adds imported configs and changes nothing that exists: each config gets
    /// a fresh ID, files are written without overwriting, and prefs only gain
    /// the new IDs at the end of the list. A failure removes the files this
    /// call created and leaves prefs as they were.
    func addImportedConfigs(_ configs: [FgaBattleConfig]) throws -> [FgaBattleConfig] {
        guard !configs.isEmpty else { return [] }
        var prefs = try loadPrefsForUpdate()
        try ensureDirectories()
        var created: [URL] = []
        var added: [FgaBattleConfig] = []
        do {
            for config in configs {
                var copy = config
                var url: URL
                repeat {
                    copy.id = UUID().uuidString
                    url = configURL(id: copy.id)
                } while fm.fileExists(atPath: url.path) || prefs.battleConfigList.contains(copy.id)
                try encoder.encode(copy).write(to: url, options: .withoutOverwriting)
                created.append(url)
                added.append(copy)
            }
            prefs.battleConfigList.append(contentsOf: added.map(\.id))
            try savePrefs(prefs)
        } catch {
            for url in created { try? fm.removeItem(at: url) }
            throw error
        }
        return added
    }

    /// Prefs to change and save again. Unlike `loadPrefs`, an unreadable file
    /// stops the change instead of being replaced by defaults.
    private func loadPrefsForUpdate() throws -> FgaPrefs {
        guard fm.fileExists(atPath: prefsURL.path) else { return loadPrefs() }
        let data = try Data(contentsOf: prefsURL)
        guard let prefs = try? decoder.decode(FgaPrefs.self, from: data) else {
            throw NSError(domain: "FgaStore", code: 20, userInfo: [
                NSLocalizedDescriptionKey: "prefs.json を読めないため取込を中止しました。設定ファイルは変更していません。"
            ])
        }
        return prefs
    }

    // MARK: - Android FGA 972ff4c3 JSON Import / Export

    static let androidKeys: [FgaAndroidKey] = [
        FgaAndroidKey(key: "autoskill_name", label: "設定名", androidDefault: .string("--"), note: ""),
        FgaAndroidKey(key: "autoskill_cmd", label: "スキルコマンド", androidDefault: .string(""),
                      note: "Mac の構文で読めないコマンドは開始時に止める"),
        FgaAndroidKey(key: "autoskill_notes", label: "メモ", androidDefault: .string(""), note: ""),
        FgaAndroidKey(key: "card_priority", label: "カード優先順", androidDefault: .string("WB, WA, WQ, B, A, Q, RB, RA, RQ"),
                      note: "壊れた値は取込を中止する"),
        FgaAndroidKey(key: "auto_skill_rearrange_cards", label: "カード並べ替え（Wave別）", androidDefault: .string(""),
                      note: "壊れた値は取込を中止する"),
        FgaAndroidKey(key: "auto_skill_brave_chains", label: "ブレイブチェイン（Wave別）", androidDefault: .string(""),
                      note: "壊れた値は取込を中止する"),
        FgaAndroidKey(key: "shuffle_cards", label: "シャッフル", androidDefault: .string("None"),
                      note: "以前の Mac が書き出した NoMatching も読む"),
        FgaAndroidKey(key: "shuffle_cards_wave", label: "シャッフルの Wave", androidDefault: .int(3),
                      note: "1〜255 以外は取込を中止する"),
        FgaAndroidKey(key: "use_servant_priority", label: "所属優先を使う", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "use_servant_priority_per_wave", label: "所属優先を使う（Wave別）", androidDefault: .string(""), note: ""),
        FgaAndroidKey(key: "servant_priority", label: "所属優先", androidDefault: .string("1,2,3,4,5,6"), note: ""),
        FgaAndroidKey(key: "use_chain_priority", label: "チェイン優先を使う", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "use_chain_priority_per_wave", label: "チェイン優先を使う（Wave別）", androidDefault: .string(""), note: ""),
        FgaAndroidKey(key: "chain_priority", label: "チェイン優先", androidDefault: .string("Mighty,Buster,Arts,Quick,!Avoid"), note: ""),
        FgaAndroidKey(key: "spam_x", label: "スキル・宝具の連打", androidDefault: .string(spamWireText(FgaServantSpamConfig.defaultList())),
                      note: "使う前衛ごとに actor ID の紐付けが必要"),
        FgaAndroidKey(key: "autoskill_party", label: "編成番号", androidDefault: .string("-1"),
                      note: "Android は 0 始まり（0〜14）。Mac では 1〜15 と表示する"),
        FgaAndroidKey(key: "battle_config_mat", label: "追跡する素材", androidDefault: .strings([]), note: "素材画像の登録が必要"),
        FgaAndroidKey(key: "battle_config_server", label: "サーバー", androidDefault: .string(""),
                      note: "BetterFGO の区別は保存のみ"),
        FgaAndroidKey(key: "auto_choose_target", label: "敵の自動選択", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "add_raid_delay", label: "レイドの待機を足す", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "raid_delay_seconds", label: "レイドの待機秒数", androidDefault: .string("3"), note: ""),
        FgaAndroidKey(key: "support_friend_names_list", label: "サポート: フレンド名", androidDefault: .strings([]),
                      note: "サポート画像の登録が必要"),
        FgaAndroidKey(key: "support_pref_servant_list", label: "サポート: 希望サーヴァント", androidDefault: .strings([]),
                      note: "サポート画像の登録が必要"),
        FgaAndroidKey(key: "support_pref_ce_mlb", label: "サポート: 礼装の最大解放", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "support_pref_ce_list", label: "サポート: 希望礼装", androidDefault: .strings([]),
                      note: "サポート画像の登録が必要"),
        FgaAndroidKey(key: "support_friends_only", label: "サポート: フレンドのみ", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "support_mode", label: "サポート: 選択モード", androidDefault: .string("Preferred"), note: ""),
        FgaAndroidKey(key: "support_fallback", label: "サポート: 代替動作", androidDefault: .string("Manual"),
                      note: "Android の Preferred は Mac にない。Mac の「停止する」は Android にない"),
        FgaAndroidKey(key: "autoskill_support_class", label: "サポート: クラス", androidDefault: .string("None"), note: ""),
        FgaAndroidKey(key: "also_check_all", label: "サポート: ALL タブも確認", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "support_max_ascended", label: "サポート: 最終再臨", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "support_skill_max_1", label: "サポート: スキル1 Lv10", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "support_skill_max_2", label: "サポート: スキル2 Lv10", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "support_skill_max_3", label: "サポート: スキル3 Lv10", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "support_grand_servant", label: "サポート: 冠位", androidDefault: .bool(false), note: ""),
        FgaAndroidKey(key: "support_bond_ce_effect", label: "サポート: 絆礼装の効果", androidDefault: .string("Ignore"),
                      note: "Android の Default は Mac の「絆/報酬ボーナス」"),
        FgaAndroidKey(key: "support_require_both_normal_and_reward_match", label: "サポート: 通常と報酬の両方が一致",
                      androidDefault: .bool(false), note: "")
    ]

    static func spamWireText(_ spam: [FgaServantSpamConfig]) -> String {
        let enc = JSONEncoder()
        enc.outputFormatting = [.sortedKeys]
        guard let data = try? enc.encode(spam) else { return "[]" }
        return String(decoding: data, as: UTF8.self)
    }

    /// Marks the Mac's array export, which counts Android parties from 0.
    /// Arrays without it come from the Mac before that change.
    static let macArrayMarker = "fga_mac_array_party_index_from_0"

    func importAndroidFgaJSON(_ data: Data) throws -> [FgaBattleConfig] {
        try decodeImportData(data).map(\.config)
    }

    /// Reads a `.fga`/`.json` file: one Android config, an array of them, or
    /// the Mac's own config JSON. Nothing is saved.
    func decodeImportData(_ data: Data) throws -> [FgaDecodedConfig] {
        let raw = try JSONSerialization.jsonObject(with: data, options: [])
        if var dict = raw as? [String: Any] {
            dict.removeValue(forKey: Self.macArrayMarker)
            return [try decodeConfigObject(dict, rawData: JSONSerialization.data(withJSONObject: dict, options: []))]
        }
        if let array = raw as? [Any] {
            return try array.enumerated().map { index, item in
                guard var dict = item as? [String: Any] else {
                    throw NSError(domain: "FgaStore", code: 10, userInfo: [
                        NSLocalizedDescriptionKey: "配列の\(index + 1)件目が設定のオブジェクトではありません。"
                    ])
                }
                let marked = dict.removeValue(forKey: Self.macArrayMarker) != nil
                let itemData = try JSONSerialization.data(withJSONObject: dict, options: [])
                var decoded = try decodeConfigObject(dict, rawData: itemData)
                if !marked && decoded.format == .android {
                    decoded.notes.insert(FgaTransferNote(key: "autoskill_party", status: .caution,
                                                         detail: "配列形式は Mac の一括書出です。この版より前の Mac が書き出したファイルなら、編成番号が1つ大きく読まれます。取込後に編成番号を確かめてください。"), at: 0)
                }
                return decoded
            }
        }
        throw NSError(domain: "FgaStore", code: 10, userInfo: [
            NSLocalizedDescriptionKey: "FGA設定JSONはオブジェクトまたは配列である必要があります。"
        ])
    }

    /// The Android map of a config: its own values, the extension keys, and
    /// any imported original the Mac has not changed since.
    func androidWireMap(_ cfg: FgaBattleConfig) -> [String: FgaWireValue] {
        var out = androidKnownMap(cfg)
        for (key, value) in cfg.androidExtras ?? [:] where out[key] == nil {
            out[key] = value
        }
        for (key, original) in cfg.androidOriginals ?? [:] where out[key] == original.importedAs {
            out[key] = original.raw
        }
        return out
    }

    /// One config as one Android object, several as the Mac's array file.
    func exportAndroidFgaJSON(_ configs: [FgaBattleConfig]) throws -> Data {
        var maps = configs.map { androidWireMap($0).mapValues(\.json) }
        if maps.count > 1 {
            for index in maps.indices { maps[index][Self.macArrayMarker] = true }
        }
        let payload: Any = maps.count == 1 ? maps[0] : maps
        return try JSONSerialization.data(withJSONObject: payload, options: [.prettyPrinted, .sortedKeys])
    }

    /// One `.fga` per config, as Android exports a list. Names never repeat
    /// each other or `existing`.
    func androidExportFiles(_ configs: [FgaBattleConfig], existing: Set<String> = []) throws -> [(name: String, data: Data)] {
        var taken = Set(existing.map { $0.lowercased() })
        return try configs.map { cfg in
            let base = Self.fileStem(cfg.name)
            var name = "\(base).fga"
            var counter = 2
            while taken.contains(name.lowercased()) {
                name = "\(base) (\(counter)).fga"
                counter += 1
            }
            taken.insert(name.lowercased())
            return (name, try exportAndroidFgaJSON([cfg]))
        }
    }

    static func fileStem(_ name: String) -> String {
        let cleaned = name
            .components(separatedBy: CharacterSet(charactersIn: "/:\\").union(.newlines).union(.controlCharacters))
            .joined(separator: "_")
            .trimmingCharacters(in: .whitespaces)
        let trimmed = cleaned.hasPrefix(".") ? "_" + cleaned.dropFirst() : cleaned
        return trimmed.isEmpty ? "battle-config" : String(trimmed.prefix(120))
    }

    /// Mac settings an Android export cannot carry.
    func androidExportNotes(_ cfg: FgaBattleConfig) -> [FgaTransferNote] {
        var notes: [FgaTransferNote] = []
        if cfg.support.fallbackTo == .none {
            notes.append(FgaTransferNote(key: "support_fallback", status: .unconvertible,
                                         detail: "代替動作「停止する」は Android にありません。Android では「手動選択」になります。"))
        }
        if cfg.macBinding != nil {
            notes.append(FgaTransferNote(key: "macBinding", status: .notImported,
                                         detail: "Mac 用の紐付け（編成・AP・継承 YAML・actor ID）は書き出しません。"))
        }
        if cfg.lootSource != nil {
            notes.append(FgaTransferNote(key: "lootSource", status: .notImported,
                                         detail: "戦利品設定の扱い（Mac 独自）は書き出しません。"))
        }
        if !(1...15).contains(cfg.party) && cfg.party != -1 {
            notes.append(FgaTransferNote(key: "autoskill_party", status: .unconvertible,
                                         detail: "編成番号 \(cfg.party) は範囲外のため、未指定として書き出します。"))
        }
        return notes
    }

    private func androidKnownMap(_ cfg: FgaBattleConfig) -> [String: FgaWireValue] {
        func flags(_ values: [Bool]) -> FgaWireValue {
            .string(values.map { $0 ? "T" : "F" }.joined(separator: ","))
        }
        let support = cfg.support
        return [
            "autoskill_name": .string(cfg.name),
            "autoskill_cmd": .string(cfg.skillCommand),
            "autoskill_notes": .string(cfg.notes),
            "card_priority": .string(cfg.cardPriority),
            "auto_skill_rearrange_cards": flags(cfg.rearrangeCards),
            "auto_skill_brave_chains": .string(cfg.braveChains.map(\.androidName).joined(separator: ",")),
            "shuffle_cards": .string(cfg.shuffleCards.androidName),
            "shuffle_cards_wave": .int(cfg.shuffleCardsWave),
            "use_servant_priority": .bool(cfg.useServantPriority),
            "use_servant_priority_per_wave": flags(cfg.useServantPriorityPerWave),
            "servant_priority": .string(cfg.servantPriority),
            "use_chain_priority": .bool(cfg.useChainPriority),
            "use_chain_priority_per_wave": flags(cfg.useChainPriorityPerWave),
            "chain_priority": .string(cfg.chainPriority),
            "spam_x": .string(Self.spamWireText(cfg.spam)),
            "autoskill_party": .string(String((1...15).contains(cfg.party) ? cfg.party - 1 : -1)),
            "battle_config_mat": .strings(cfg.materials),
            "battle_config_server": .string(cfg.server?.rawValue ?? ""),
            "auto_choose_target": .bool(cfg.autoChooseTarget),
            "add_raid_delay": .bool(cfg.addRaidTurnDelay),
            "raid_delay_seconds": .string(String(cfg.raidTurnDelaySeconds)),
            "support_friend_names_list": .strings(support.friendNames),
            "support_pref_servant_list": .strings(support.preferredServants),
            "support_pref_ce_mlb": .bool(support.mlb),
            "support_pref_ce_list": .strings(support.preferredCEs),
            "support_friends_only": .bool(support.friendsOnly),
            "support_mode": .string(support.selectionMode.rawValue),
            "support_fallback": .string(support.fallbackTo.rawValue),
            "autoskill_support_class": .string(support.supportClass.rawValue),
            "also_check_all": .bool(support.alsoCheckAll),
            "support_max_ascended": .bool(support.maxAscended),
            "support_skill_max_1": .bool(support.skill1Max),
            "support_skill_max_2": .bool(support.skill2Max),
            "support_skill_max_3": .bool(support.skill3Max),
            "support_grand_servant": .bool(support.grandServant),
            "support_bond_ce_effect": .string(support.bondCEEffect.androidName),
            "support_require_both_normal_and_reward_match": .bool(support.requireBothNormalAndRewardMatch)
        ]
    }

    private func decodeConfigObject(_ dict: [String: Any], rawData: Data) throws -> FgaDecodedConfig {
        let isAndroidWire = dict.keys.contains { key in
            key.hasPrefix("autoskill_") || key.hasPrefix("support_") || key.hasPrefix("battle_config_") ||
            Self.androidKeys.contains { $0.key == key }
        }
        if !isAndroidWire, let internalCfg = try? decoder.decode(FgaBattleConfig.self, from: rawData) {
            return FgaDecodedConfig(config: internalCfg, format: .macInternal, notes: [
                FgaTransferNote(key: "macInternal", status: .converted,
                                detail: "Mac の内部形式です。紐付けも含めて取り込みます。")
            ])
        }
        return try decodeAndroidFgaMap(dict)
    }

    private func decodeAndroidFgaMap(_ map: [String: Any]) throws -> FgaDecodedConfig {
        func invalid(_ key: String) -> NSError {
            NSError(domain: "FgaStore", code: 11, userInfo: [NSLocalizedDescriptionKey: "カード設定 \(key) の値に未対応です。設定を破棄せず取込を中止しました。"])
        }
        func optionalText(_ key: String) throws -> String? {
            guard let raw = map[key] else { return nil }
            guard let value = raw as? String else { throw invalid(key) }
            return value.isEmpty ? nil : value
        }
        func optionalBoolean(_ key: String) throws -> Bool? {
            guard let raw = map[key] else { return nil }
            guard let value = raw as? NSNumber, CFGetTypeID(value) == CFBooleanGetTypeID() else { throw invalid(key) }
            return value.boolValue
        }
        func optionalWave(_ key: String) throws -> Int? {
            guard let raw = map[key] else { return nil }
            guard let value = raw as? NSNumber, CFGetTypeID(value) != CFBooleanGetTypeID(),
                  let wave = Int(exactly: value.doubleValue), (1...255).contains(wave) else { throw invalid(key) }
            return wave
        }
        func flags(_ key: String) throws -> [Bool] {
            guard let raw = map[key] else { return [] }
            guard let text = raw as? String else { throw invalid(key) }
            if text.isEmpty { return [] }
            return try text.split(separator: ",", omittingEmptySubsequences: false).map { value in
                guard value == "T" || value == "F" else { throw invalid(key) }
                return value == "T"
            }
        }

        var notes: [FgaTransferNote] = []
        var lossy: [String: FgaWireValue] = [:]
        let labels = Dictionary(uniqueKeysWithValues: Self.androidKeys.map { ($0.key, $0.label) })
        let olderMac = [("shuffle_cards", "NoMatching"), ("support_bond_ce_effect", "Bonus"), ("support_fallback", "None")]
            .filter { map[$0.0] as? String == $0.1 }.map { "\($0.0): \($0.1)" }
        if !olderMac.isEmpty {
            notes.append(FgaTransferNote(key: "autoskill_party", status: .caution,
                                         detail: "以前の Mac の書出に特有の値（\(olderMac.joined(separator: "、"))）があります。以前の Mac は編成番号を1始まりで書き出していたため、編成番号が1つ大きく読まれている可能性があります。取込後に確かめてください。"))
        }
        func wire(_ key: String) -> FgaWireValue? { map[key].flatMap(FgaWireValue.init(json:)) }
        /// The value could not be read: keep it for the export and say what the Mac uses.
        func unreadable(_ key: String, _ used: String) {
            if let raw = wire(key) { lossy[key] = raw }
            let shown = wire(key)?.display ?? "読めない形式"
            notes.append(FgaTransferNote(key: key, status: .unconvertible,
                                         detail: "\(labels[key] ?? key): \(shown) を Mac で表せないため \(used) を使います。書出では元の値を戻します。"))
        }
        func text(_ key: String) -> String? {
            guard let raw = map[key] else { return nil }
            if let value = raw as? String { return value }
            if let number = raw as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID() {
                lossy[key] = wire(key)
                return number.stringValue
            }
            unreadable(key, "既定値")
            return nil
        }
        func bool(_ key: String) -> Bool? {
            guard let raw = map[key] else { return nil }
            if let number = raw as? NSNumber, CFGetTypeID(number) == CFBooleanGetTypeID() { return number.boolValue }
            if let parsed = boolValue(raw) {
                lossy[key] = wire(key)
                return parsed
            }
            unreadable(key, "false")
            return nil
        }
        func list(_ key: String) -> [String] {
            guard map[key] != nil else { return [] }
            if case .strings(let values)? = wire(key) { return values }
            unreadable(key, "空の一覧")
            return []
        }
        func choice<T>(_ key: String, _ fallback: T, _ fallbackName: String, _ parse: (String) -> T?) -> T {
            guard map[key] != nil else { return fallback }
            if let name = map[key] as? String, let value = parse(name) { return value }
            unreadable(key, fallbackName)
            return fallback
        }

        var cfg = FgaBattleConfig()
        cfg.id = UUID().uuidString
        cfg.name = text("autoskill_name") ?? "--"
        cfg.skillCommand = text("autoskill_cmd") ?? ""
        cfg.notes = text("autoskill_notes") ?? ""
        // Preserve the Android defaults when these settings are absent.
        cfg.cardPriority = try optionalText("card_priority")
            ?? "WB, WA, WQ, B, A, Q, RB, RA, RQ"
        cfg.rearrangeCards = try flags("auto_skill_rearrange_cards")
        if let rawBrave = map["auto_skill_brave_chains"] {
            guard let text = rawBrave as? String else { throw invalid("auto_skill_brave_chains") }
            if !text.isEmpty {
                cfg.braveChains = try text.split(separator: ",", omittingEmptySubsequences: false).map { raw in
                    if raw == "Avoid" { return .avoidEnding }
                    guard let value = FgaBraveChain(rawValue: String(raw)) else { throw invalid("auto_skill_brave_chains") }
                    return value
                }
            }
        }
        if let rawShuffle = map["shuffle_cards"] {
            guard let text = rawShuffle as? String else { throw invalid("shuffle_cards") }
            // Older Mac exports wrote NoMatching; Android 972ff4c writes NoNPMatching.
            guard let parsed = text == "NoNPMatching" ? .noMatching : FgaShuffleCards(rawValue: text) else {
                throw invalid("shuffle_cards")
            }
            cfg.shuffleCards = parsed
        }
        cfg.shuffleCardsWave = try optionalWave("shuffle_cards_wave") ?? 3
        cfg.useServantPriority = try optionalBoolean("use_servant_priority") ?? false
        cfg.useServantPriorityPerWave = try flags("use_servant_priority_per_wave")
        cfg.servantPriority = try optionalText("servant_priority") ?? "1,2,3,4,5,6"
        cfg.useChainPriority = try optionalBoolean("use_chain_priority") ?? false
        cfg.useChainPriorityPerWave = try flags("use_chain_priority_per_wave")
        if let value = try optionalText("chain_priority") { cfg.chainPriority = value }
        if map["spam_x"] != nil {
            if let raw = map["spam_x"] as? String, let decoded = Self.decodeSpamWire(raw) {
                cfg.spam = decoded.spam
                if !decoded.exact { unreadable("spam_x", "先頭6騎・各3スキルまで") }
            } else {
                unreadable("spam_x", "既定値（連打なし）")
            }
        }
        if map["autoskill_party"] != nil {
            // Android selects party index 0...14 (PartySelection.kt); the Mac shows 1...15.
            let raw = text("autoskill_party").flatMap { Int($0.trimmingCharacters(in: .whitespaces)) }
            if raw == -1 {
                cfg.party = -1
            } else if let index = raw, (0...14).contains(index) {
                cfg.party = index + 1
            } else if map["autoskill_party"] is String || map["autoskill_party"] is NSNumber {
                lossy["autoskill_party"] = wire("autoskill_party")
                notes.append(FgaTransferNote(key: "autoskill_party", status: .unconvertible,
                                             detail: "編成番号: \(wire("autoskill_party")?.display ?? "?") は 0〜14 の範囲外のため、編成を切り替えません。書出では元の値を戻します。"))
            }
        }
        cfg.materials = list("battle_config_mat")
        if map["battle_config_server"] != nil {
            let raw = (map["battle_config_server"] as? String) ?? ""
            if raw.isEmpty && map["battle_config_server"] is String {
                cfg.server = nil
            } else if let exact = FgaGameServer(rawValue: raw) {
                cfg.server = exact
            } else if raw.hasSuffix(" BFGO"), let base = FgaGameServer(rawValue: String(raw.dropLast(5))) {
                cfg.server = base
                lossy["battle_config_server"] = .string(raw)
                notes.append(FgaTransferNote(key: "battle_config_server", status: .storedOnly,
                                             detail: "サーバー: \(raw) は \(base.label) として扱います。BetterFGO の区別は保存だけで、書出では元の値を戻します。"))
            } else if let alias = FgaGameServer(serialized: raw) {
                cfg.server = alias
                notes.append(FgaTransferNote(key: "battle_config_server", status: .converted,
                                             detail: "サーバー: \(raw) を \(alias.label) として読み、書出では Android の表記 \(alias.rawValue) にします。"))
            } else {
                unreadable("battle_config_server", "サーバー指定なし")
            }
        }
        cfg.autoChooseTarget = bool("auto_choose_target") ?? false
        cfg.addRaidTurnDelay = bool("add_raid_delay") ?? false
        if map["raid_delay_seconds"] != nil {
            if let value = text("raid_delay_seconds").flatMap({ Int($0.trimmingCharacters(in: .whitespaces)) }) {
                cfg.raidTurnDelaySeconds = value
            } else if !notes.contains(where: { $0.key == "raid_delay_seconds" }) {
                unreadable("raid_delay_seconds", "3 秒")
            }
        }

        var support = FgaSupportPrefs()
        support.friendNames = list("support_friend_names_list")
        support.preferredServants = list("support_pref_servant_list")
        support.mlb = bool("support_pref_ce_mlb") ?? false
        support.preferredCEs = list("support_pref_ce_list")
        support.friendsOnly = bool("support_friends_only") ?? false
        support.selectionMode = choice("support_mode", .preferred, "Preferred") { FgaSupportSelectionMode(rawValue: $0) }
        // "None" is what older Mac exports wrote for the Mac-only "stop".
        support.fallbackTo = choice("support_fallback", .manual, "Manual") { FgaSupportFallback(rawValue: $0) }
        support.supportClass = choice("autoskill_support_class", FgaSupportClass.none, "None") { FgaSupportClass(rawValue: $0) }
        support.alsoCheckAll = bool("also_check_all") ?? false
        support.maxAscended = bool("support_max_ascended") ?? false
        support.skill1Max = bool("support_skill_max_1") ?? false
        support.skill2Max = bool("support_skill_max_2") ?? false
        support.skill3Max = bool("support_skill_max_3") ?? false
        support.grandServant = bool("support_grand_servant") ?? false
        support.bondCEEffect = choice("support_bond_ce_effect", .ignore, "Ignore") { name in
            // Android calls the bonus effect Default; older Mac exports wrote Bonus.
            name == "Default" ? .bonus : FgaBondCEEffect(rawValue: name)
        }
        support.requireBothNormalAndRewardMatch = bool("support_require_both_normal_and_reward_match") ?? false
        cfg.support = support

        var extras: [String: FgaWireValue] = [:]
        for key in map.keys.sorted() where labels[key] == nil {
            if let value = wire(key) {
                extras[key] = value
                notes.append(FgaTransferNote(key: key, status: .storedOnly,
                                             detail: "拡張キー \(key) = \(value.display)。Mac では使わず、書出でそのまま戻します。"))
            } else {
                notes.append(FgaTransferNote(key: key, status: .unconvertible,
                                             detail: "拡張キー \(key) はオブジェクトか null で、Android でも取り込まれない形式のため保存しません。"))
            }
        }
        cfg.androidExtras = extras.isEmpty ? nil : extras

        let mac = androidKnownMap(cfg)
        var originals: [String: FgaWireOriginal] = [:]
        for (key, raw) in lossy {
            guard let current = mac[key], current != raw else { continue }
            originals[key] = FgaWireOriginal(raw: raw, importedAs: current)
        }
        cfg.androidOriginals = originals.isEmpty ? nil : originals

        let reported = Set(notes.map(\.key))
        var known: [FgaTransferNote] = []
        for entry in Self.androidKeys where !reported.contains(entry.key) {
            if map[entry.key] == nil {
                known.append(FgaTransferNote(key: entry.key, status: .defaulted,
                                             detail: "\(entry.label): 未設定のため Android の既定値 \(entry.androidDefault.display) を使います。"))
            } else if entry.key == "autoskill_party" && cfg.party >= 1 {
                known.append(FgaTransferNote(key: entry.key, status: .converted,
                                             detail: "\(entry.label): Android の \(cfg.party - 1)（0 始まり）を編成 \(cfg.party) として取り込みます。"))
            } else {
                known.append(FgaTransferNote(key: entry.key, status: .converted, detail: entry.label))
            }
        }
        return FgaDecodedConfig(config: cfg, format: .android, notes: known + notes)
    }

    /// Reads `spam_x` the way kotlinx.serialization does for `ServantSpamConfig`:
    /// a missing field takes its default. `exact` is false when entries past
    /// the six servants or three skills had to be dropped.
    static func decodeSpamWire(_ text: String) -> (spam: [FgaServantSpamConfig], exact: Bool)? {
        guard let list = (try? JSONSerialization.jsonObject(with: Data(text.utf8))) as? [Any] else { return nil }
        func waves(_ raw: Any?) -> [Int]? {
            guard let raw = raw else { return [1, 2, 3] }
            guard let items = raw as? [Any] else { return nil }
            var out: [Int] = []
            for item in items {
                guard let number = item as? NSNumber, CFGetTypeID(number) != CFBooleanGetTypeID(),
                      let wave = Int(exactly: number.doubleValue) else { return nil }
                out.append(wave)
            }
            return out
        }
        func mode(_ raw: Any?) -> FgaSpamMode? {
            guard let raw = raw else { return FgaSpamMode.none }
            return (raw as? String).flatMap(FgaSpamMode.init(rawValue:))
        }
        var exact = list.count <= 6
        var servants: [FgaServantSpamConfig] = []
        for item in list {
            guard let object = item as? [String: Any] else { return nil }
            var servant = FgaServantSpamConfig()
            if let rawNp = object["np"] {
                guard let np = rawNp as? [String: Any], let w = waves(np["waves"]), let m = mode(np["spam"]) else { return nil }
                servant.np = FgaNpSpamConfig(spam: m, waves: w)
            }
            if let rawSkills = object["skills"] {
                guard let skills = rawSkills as? [Any] else { return nil }
                var parsed: [FgaSkillSpamConfig] = []
                for rawSkill in skills {
                    guard let skill = rawSkill as? [String: Any], let w = waves(skill["waves"]), let m = mode(skill["spam"]) else { return nil }
                    var target = FgaSpamTarget.none
                    if let rawTarget = skill["target"] {
                        guard let name = rawTarget as? String, let value = FgaSpamTarget(rawValue: name) else { return nil }
                        target = value
                    }
                    parsed.append(FgaSkillSpamConfig(spam: m, target: target, waves: w))
                }
                if parsed.count > 3 { exact = false }
                while parsed.count < 3 { parsed.append(FgaSkillSpamConfig()) }
                servant.skills = Array(parsed.prefix(3))
            }
            servants.append(servant)
        }
        while servants.count < 6 { servants.append(FgaServantSpamConfig()) }
        return (Array(servants.prefix(6)), exact)
    }

    // MARK: - Legacy .local/*.yaml Importer

    func importLegacyQuestYAML(at url: URL) throws -> FgaBattleConfig {
        try importLegacyQuestYAMLWithNotes(at: url).config
    }

    /// Reads an old quest YAML and records where each of its keys goes: into
    /// the config, inherited from the YAML at compile time, the start
    /// dialog's budget, or nowhere.
    func importLegacyQuestYAMLWithNotes(at url: URL) throws -> FgaDecodedConfig {
        let text = try String(contentsOf: url, encoding: .utf8)
        return decodeLegacyQuestYAML(text, path: url.path, fallbackName: url.deletingPathExtension().lastPathComponent)
    }

    static let legacyInheritedKeys: Set<String> = [
        "party", "ap_cost", "ap_cap", "flow", "skill_choice_dialogs", "command_spell", "loot", "mirror_canvas"
    ]
    static let legacyBudgetKeys: Set<String> = [
        "apples", "runs", "natural_ap_wait_secs", "allow_quartz", "batch_refill", "initial_refill"
    ]
    private static let legacyGeneratedKeys: [String: String] = [
        "version": "生成時に決める",
        "mirrored": "生成時に決める",
        "confirm_departure": "聖晶石・令呪の有無から生成時に決める",
        "withdraw_on_defeat": "共通設定（撤退）から生成する",
        "stop_on_first_clear_rewards": "共通設定（初回報酬で停止）から生成する",
        "stop_on_ce_get": "共通設定（礼装ドロップで停止）から生成する",
        "screenshot_bond": "共通設定（絆の保存）から生成する",
        "skip_servant_face_card_check": "共通設定から生成する",
        "treat_support_like_own_servant": "共通設定から生成する",
        "record_screen": "共通設定（画面録画）から生成する",
        "similarity": "Fine-Tune から生成する",
        "timing": "Fine-Tune から生成する",
        "card_order": "Mac のカード設定（FGA 方式）から生成する",
        "wave_cards": "Mac のカード設定から生成する",
        "rearrange_cards": "Mac のカード設定から生成する",
        "brave_chain": "Mac のカード設定から生成する",
        "servant_priority": "Mac のカード設定から生成する",
        "card_owner_priority": "Mac のカード設定から生成する",
        "spam": "Mac の連打設定（actor ID）から生成する"
    ]

    func decodeLegacyQuestYAML(_ text: String, path: String, fallbackName: String) -> FgaDecodedConfig {
        let parser = FgaYamlParser(text)
        let root = parser.parseDocument()
        var notes: [FgaTransferNote] = []
        func add(_ key: String, _ status: FgaTransferStatus, _ detail: String) {
            notes.append(FgaTransferNote(key: key, status: status, detail: detail))
        }

        var cfg = FgaBattleConfig()
        cfg.id = UUID().uuidString
        var partyKey: String?
        var apCost: Int?
        var budget = FgaLegacyBudget()
        var hasBudget = false
        var turnsNode: FgaYamlNode?

        for entry in root.entries {
            let key = entry.key
            let value = entry.value
            switch key {
            case "quest":
                cfg.name = value.text ?? fallbackName
                add(key, .converted, "設定名")
            case "server":
                if let raw = value.text, let server = FgaGameServer(serialized: raw) {
                    cfg.server = server
                    add(key, .converted, "サーバー \(server.label)")
                } else {
                    cfg.server = .jp
                    add(key, .unconvertible, "server: \(value.display) を読めないため日本版にします。")
                }
            case "notes":
                cfg.notes = value.text ?? ""
                add(key, .converted, "メモ")
            case "party_selection":
                if let slot = value.int, (1...15).contains(slot) {
                    cfg.party = slot
                    add(key, .converted, "編成番号 \(slot)")
                } else {
                    add(key, .unconvertible, "party_selection: \(value.display) は 1〜15 ではないため、編成を切り替えません。")
                }
            case "card_priority":
                if let mapped = Self.colorPriority(value) {
                    if root["fga_card_priority"] == nil { cfg.cardPriority = mapped }
                    add(key, .converted, "色の順 \(mapped) を FGA 方式のカード優先順として使います。")
                } else {
                    add(key, .unconvertible, "card_priority: \(value.display) を読めないため B, A, Q を使います。")
                }
            case "fga_card_priority":
                cfg.cardPriority = value.text ?? cfg.cardPriority
                add(key, .converted, "カード優先順")
            case "auto_choose_target":
                if let flag = value.bool {
                    cfg.autoChooseTarget = flag
                    add(key, .converted, "敵の自動選択")
                } else {
                    add(key, .unconvertible, "auto_choose_target: \(value.display) を読めません。")
                }
            case "shuffle":
                let mode: FgaShuffleCards? = {
                    switch value["when"]?.text {
                    case "no_effective": return .noEffective
                    case "no_np_matching": return .noMatching
                    default: return nil
                    }
                }()
                if let mode = mode, let wave = value["wave"]?.int, (1...255).contains(wave),
                   value.entries.allSatisfy({ ["when", "wave"].contains($0.key) }) {
                    cfg.shuffleCards = mode
                    cfg.shuffleCardsWave = wave
                    add(key, .converted, "シャッフル")
                } else {
                    add(key, .notImported, "shuffle: \(value.display)（Mac のカード設定で指定し直してください）")
                }
            case "turns":
                turnsNode = value
            case "support":
                decodeLegacySupport(value, into: &cfg.support, notes: &notes)
            case "party":
                partyKey = value.text
                add(key, .inherited, "編成 \(value.display)（catalog.json の登録）を紐付けとして使います。")
            case "ap_cost":
                apCost = value.int
                add(key, .inherited, "クエスト消費 AP \(value.display)")
            case "mirror_canvas":
                add(key, .inherited, "画面の位置設定。Fine-Tune のゲーム領域がカスタムのときは使いません。")
            case _ where Self.legacyInheritedKeys.contains(key):
                add(key, .inherited, "\(key) を生成時にそのまま使います。")
            case _ where Self.legacyBudgetKeys.contains(key):
                hasBudget = true
                switch key {
                case "apples":
                    budget.apples = value.items.map {
                        FgaLegacyBudget.Apple(type: $0["type"]?.text ?? "?", limit: $0["limit"]?.int ?? 0,
                                              batchMax: $0["batch_max"]?.int)
                    }
                case "runs": budget.runs = value.int
                case "natural_ap_wait_secs": budget.naturalWaitSecs = value.int
                case "allow_quartz": budget.allowQuartz = value.bool
                case "batch_refill": budget.batchRefill = value.bool
                default: budget.initialRefill = value.bool
                }
                add(key, .notImported, "予算 \(key): \(value.display)。取込では変えず、開始時の AP 回復・周回数で指定します。")
            default:
                if let reason = Self.legacyGeneratedKeys[key] {
                    add(key, .notImported, "\(key): \(value.display)（\(reason)）")
                } else {
                    add(key, .notImported, "\(key): \(value.display)（Mac の周回設定にない項目のため取り込みません）")
                }
            }
        }
        if root["quest"] == nil {
            cfg.name = fallbackName
            add("quest", .defaulted, "quest がないためファイル名を設定名にします。")
        }
        if root["server"] == nil {
            cfg.server = .jp
            add("server", .defaulted, "server がないため日本版にします。")
        }
        if root["card_priority"] == nil && root["fga_card_priority"] == nil {
            cfg.cardPriority = "B, A, Q"
        }

        let issues = parser.issues
        for issue in issues {
            add("yaml", .unconvertible, "\(issue.line) 行目: \(issue.message)")
        }
        let hasTurnsLine = text.components(separatedBy: "\n").contains { $0.hasPrefix("turns:") }
        if !issues.isEmpty {
            // Keys after the unread place are not in the tree; say so instead of using defaults silently.
            let parsed = Set(root.entries.map(\.key))
            var listed: Set<String> = []
            for line in text.components(separatedBy: "\n") where !line.hasPrefix(" ") && !line.hasPrefix("\t") && !line.hasPrefix("#") {
                guard let pair = FgaYamlParser.splitKey(line), pair.key != "turns", !parsed.contains(pair.key),
                      listed.insert(pair.key).inserted else { continue }
                if Self.legacyInheritedKeys.contains(pair.key) {
                    add(pair.key, .inherited, "\(pair.key): 読めない箇所の後にありますが、生成時に旧 YAML からそのまま使います。")
                } else {
                    add(pair.key, .notImported, "\(pair.key): 読めない箇所の後にあるため取り込んでいません。")
                }
            }
            if turnsNode != nil || hasTurnsLine {
                add("turns", .inherited, "読めない箇所があるため、スキルコマンドは空にして生成時に旧 YAML の turns をそのまま使います。")
            }
        } else if let turns = turnsNode {
            let converted = Self.legacyTurnsCommand(turns)
            if converted.problems.isEmpty {
                cfg.skillCommand = converted.command
                add("turns", .converted, "スキルコマンド \(converted.command)")
            } else {
                add("turns", .inherited, "skillCommand で表せない内容があるため、スキルコマンドは空にして生成時に旧 YAML の turns をそのまま使います: "
                    + converted.problems.joined(separator: "、"))
            }
        }
        if hasBudget {
            let start = budget.startSettings(from: FgaServerPrefs())
            var detail = "開始ダイアログで \(budget.summary) を指定すると旧 YAML と同じ予算になります。"
            if !start.unmatched.isEmpty { detail += " 同じにできない項目: " + start.unmatched.joined(separator: "、") }
            add("budget", .notImported, detail)
        }

        cfg.macBinding = FgaMacBinding(baseYamlPath: path, partyKey: partyKey, apCost: apCost)
        return FgaDecodedConfig(config: cfg, format: .legacyYaml, notes: notes, budget: hasBudget ? budget : nil)
    }

    private func decodeLegacySupport(_ support: FgaYamlNode, into prefs: inout FgaSupportPrefs, notes: inout [FgaTransferNote]) {
        func add(_ key: String, _ status: FgaTransferStatus, _ detail: String) {
            notes.append(FgaTransferNote(key: "support.\(key)", status: status, detail: detail))
        }
        guard case .map = support else {
            notes.append(FgaTransferNote(key: "support", status: .unconvertible,
                                         detail: "support: \(support.display) はマッピングではないため読めません。サポートは Mac の既定値になります。"))
            return
        }
        for entry in support.entries {
            let value = entry.value
            switch entry.key {
            case "mode":
                if let mode = FgaSupportSelectionMode.allCases.first(where: { $0.yamlValue == value.text }) {
                    prefs.selectionMode = mode
                    add(entry.key, .converted, "サポートの選択モード")
                } else {
                    add(entry.key, .unconvertible, "mode: \(value.display) を読めません。")
                }
            case "fallback":
                if let fallback = [FgaSupportFallback.first, .manual].first(where: { $0.yamlValue == value.text }) {
                    prefs.fallbackTo = fallback
                    add(entry.key, .converted, "サポートの代替動作")
                } else {
                    add(entry.key, .unconvertible, "fallback: \(value.display) を読めません。")
                }
            case "class_tab":
                if let cls = FgaSupportClass.allCases.first(where: { $0.yamlValue == value.text }) {
                    prefs.supportClass = cls
                    add(entry.key, .converted, "サポートのクラス")
                } else {
                    add(entry.key, .unconvertible, "class_tab: \(value.display) を読めません。")
                }
            case "also_check_all":
                prefs.alsoCheckAll = value.bool ?? false
                add(entry.key, .converted, "ALL タブも確認")
            case "fga_preferred":
                let known = ["servants", "friend_names", "equipped_ces"]
                prefs.preferredServants = value["servants"]?.items.compactMap(\.text) ?? []
                prefs.friendNames = value["friend_names"]?.items.compactMap(\.text) ?? []
                prefs.preferredCEs = value["equipped_ces"]?.items.compactMap(\.text) ?? []
                add(entry.key, .converted, "希望サーヴァント・フレンド・礼装")
                for extra in value.entries where !known.contains(extra.key) {
                    add("fga_preferred.\(extra.key)", .notImported, "\(extra.key): \(extra.value.display)")
                }
            case "max_refreshes", "swipes_per_update":
                add(entry.key, .notImported, "\(entry.key): \(value.display)（共通設定のサポート更新回数・スワイプ回数から生成する）")
            default:
                add(entry.key, .notImported, "\(entry.key): \(value.display)（サポート条件は Mac の周回設定で指定し直してください）")
            }
        }
    }

    private static func colorPriority(_ node: FgaYamlNode) -> String? {
        let names: [String] = node.items.isEmpty
            ? (node.text?.trimmingCharacters(in: CharacterSet(charactersIn: "[] ")).split(separator: ",").map(String.init) ?? [])
            : node.items.compactMap(\.text)
        let letters = names.compactMap { raw -> String? in
            switch raw.trimmingCharacters(in: .whitespaces).lowercased() {
            case "buster", "b": return "B"
            case "arts", "a": return "A"
            case "quick", "q": return "Q"
            default: return nil
            }
        }
        guard letters.count == names.count, Set(letters).count == 3, letters.count == 3 else { return nil }
        return letters.joined(separator: ", ")
    }

    /// The FGA skill command for old `turns`, or the parts it cannot express.
    static func legacyTurnsCommand(_ turns: FgaYamlNode) -> (command: String, problems: [String]) {
        let skillLetters = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
        let masterLetters = ["j", "k", "l"]
        var problems: [String] = []
        var parts: [String] = []
        var previousWave: Int?
        func inRange(_ node: FgaYamlNode?, _ range: ClosedRange<Int>) -> Int? {
            node?.int.flatMap { range.contains($0) ? $0 : nil }
        }
        guard case .seq(let items) = turns else { return ("", ["turns が配列ではない"]) }
        for (index, turn) in items.enumerated() {
            guard case .map = turn, let wave = turn["wave"]?.int else {
                problems.append("turns の \(index + 1) 件目に wave がない")
                continue
            }
            for extra in turn.entries where !["wave", "actions"].contains(extra.key) {
                problems.append("Wave \(wave) の \(extra.key)")
            }
            guard case .seq(let actions)? = turn["actions"] else {
                problems.append("Wave \(wave) の actions が配列ではない（\(turn["actions"]?.display ?? "なし")）")
                continue
            }
            var tokens: [String] = []
            for action in actions {
                let entries = action.entries
                let keys = Set(entries.map(\.key))
                func reject() { problems.append("Wave \(wave) の \(action.display)") }
                if entries.count == 1, let body = entries.first {
                    switch body.key {
                    case "skill":
                        if let index = inRange(body.value, 1...9) {
                            tokens.append(skillLetters[index - 1])
                        } else if let servant = inRange(body.value["servant"], 1...3), let slot = inRange(body.value["slot"], 1...3),
                                  body.value.entries.allSatisfy({ ["servant", "slot", "target"].contains($0.key) }),
                                  body.value["target"] == nil || inRange(body.value["target"], 1...3) != nil {
                            tokens.append(skillLetters[(servant - 1) * 3 + (slot - 1)] + (body.value["target"]?.text ?? ""))
                        } else { reject() }
                    case "np":
                        if let np = inRange(body.value, 1...3) { tokens.append(String(np + 3)) } else { reject() }
                    case "enemy_target", "enemy":
                        if let enemy = inRange(body.value, 1...6) { tokens.append("t\(enemy)") } else { reject() }
                    case "master_skill":
                        let m = body.value
                        if let slot = inRange(m, 1...3) {
                            tokens.append(masterLetters[slot - 1])
                        } else if let change = m["order_change"], inRange(m["slot"], 3...3) != nil,
                                  let front = inRange(change["front"], 1...3), let back = inRange(change["back"], 4...6),
                                  m.entries.allSatisfy({ ["slot", "order_change"].contains($0.key) }),
                                  change.entries.allSatisfy({ ["front", "back"].contains($0.key) }) {
                            tokens.append("x\(front)\(back - 3)")
                        } else if let slot = inRange(m["slot"], 1...3),
                                  m.entries.allSatisfy({ ["slot", "target"].contains($0.key) }),
                                  m["target"] == nil || inRange(m["target"], 1...3) != nil {
                            tokens.append(masterLetters[slot - 1] + (m["target"]?.text ?? ""))
                        } else { reject() }
                    default:
                        reject()
                    }
                } else if keys == ["skill", "target"], let index = inRange(action["skill"], 1...9),
                          let target = inRange(action["target"], 1...3) {
                    tokens.append(skillLetters[index - 1] + String(target))
                } else if keys == ["master_skill", "target"], let slot = inRange(action["master_skill"], 1...3),
                          let target = inRange(action["target"], 1...3) {
                    tokens.append(masterLetters[slot - 1] + String(target))
                } else if keys == ["front", "back"], let front = action["front"]?.int, let back = action["back"]?.int {
                    tokens.append("x\(front)\(back)")
                } else {
                    reject()
                }
            }
            let body = tokens.isEmpty ? "0" : tokens.joined()
            if let previous = previousWave {
                if wave > previous + 1 {
                    problems.append("Wave \(previous) から \(wave) へ飛んでいる")
                } else if wave < previous {
                    problems.append("Wave \(previous) の後に Wave \(wave) がある")
                }
                if wave > previous { parts.append("#") }
            } else if wave != 1 {
                problems.append("最初のターンが Wave \(wave)")
            }
            parts.append(body)
            previousWave = wave
        }
        return (parts.joined(separator: ","), problems)
    }

    private func boolValue(_ raw: Any?) -> Bool? {
        if let b = raw as? Bool { return b }
        if let s = raw as? String {
            switch s.lowercased() {
            case "true", "t", "1": return true
            case "false", "f", "0": return false
            default: return nil
            }
        }
        return nil
    }
}

// MARK: - Transfer records

/// How one imported or exported key was handled.
enum FgaTransferStatus: String, CaseIterable {
    case caution
    case conflict
    case unconvertible
    case notImported
    case needsBinding
    case storedOnly
    case inherited
    case defaulted
    case converted

    var label: String {
        switch self {
        case .caution: return "要確認"
        case .conflict: return "衝突"
        case .unconvertible: return "変換不能"
        case .notImported: return "取込対象外"
        case .needsBinding: return "Mac 用の紐付けが必要"
        case .storedOnly: return "保存のみ（Mac では使わない）"
        case .inherited: return "ベース YAML から継承"
        case .defaulted: return "未設定（既定値を使う）"
        case .converted: return "対応"
        }
    }
}

struct FgaTransferNote: Equatable {
    var key: String
    var status: FgaTransferStatus
    var detail: String
}

enum FgaImportFormat: String {
    case android
    case macInternal
    case legacyYaml

    var label: String {
        switch self {
        case .android: return "Android FGA (.fga)"
        case .macInternal: return "Mac の内部形式 JSON"
        case .legacyYaml: return "旧 YAML"
        }
    }
}

/// A config read from a file, before anything is saved.
struct FgaDecodedConfig {
    var config: FgaBattleConfig
    var format: FgaImportFormat
    var notes: [FgaTransferNote]
    var budget: FgaLegacyBudget? = nil
}

/// One key of the Android FGA 972ff4c battle config (`BattleConfigCore` and
/// `SupportPrefsCore`), with the value Android uses when the key is absent.
struct FgaAndroidKey: Equatable {
    let key: String
    let label: String
    let androidDefault: FgaWireValue
    let note: String
}

/// The budget keys of an old quest YAML. The import never applies them; the
/// start dialog does, so the shared per-server settings stay as they were.
struct FgaLegacyBudget: Equatable {
    struct Apple: Equatable {
        var type: String
        var limit: Int
        var batchMax: Int?
    }

    var apples: [Apple] = []
    /// `nil` runs without a limit.
    var runs: Int? = nil
    var naturalWaitSecs: Int? = nil
    var allowQuartz: Bool? = nil
    var batchRefill: Bool? = nil
    var initialRefill: Bool? = nil

    /// The start-dialog values that give the generated YAML the same budget,
    /// and what they cannot carry.
    func startSettings(from base: FgaServerPrefs) -> (prefs: FgaServerPrefs, unmatched: [String]) {
        var prefs = base
        var unmatched: [String] = []
        var resources: [FgaRefillResource] = []
        for apple in apples {
            guard let resource = FgaRefillResource.allCases.first(where: { $0.yamlType == apple.type }) else {
                unmatched.append("apples の \(apple.type)（不明な種類）")
                continue
            }
            resources.append(resource)
            prefs.setCount(apple.limit, for: resource)
            if apple.batchMax != nil { unmatched.append("apples の \(apple.type) の batch_max") }
        }
        for resource in FgaRefillResource.allCases where !resources.contains(resource) {
            prefs.setCount(0, for: resource)
        }
        prefs.refill.resources = resources
        prefs.refill.shouldLimitRuns = runs != nil
        if let runs = runs { prefs.refill.limitRuns = runs }
        prefs.waitAPRegen = naturalWaitSecs != nil
        if let wait = naturalWaitSecs, wait != 300 {
            unmatched.append("natural_ap_wait_secs: \(wait)（Mac は 300 秒で生成する）")
        }
        if resources.contains(.sq) {
            unmatched.append("聖晶石: 共通設定で聖晶石を隠している場合は表示に戻す必要がある")
        }
        let lowFruit = resources.contains(.copper) || resources.contains(.bronze)
        if let batch = batchRefill, batch != lowFruit { unmatched.append("batch_refill: \(batch)") }
        if let quartz = allowQuartz, quartz != resources.contains(.sq) { unmatched.append("allow_quartz: \(quartz)") }
        if initialRefill == true { unmatched.append("initial_refill: true") }
        return (prefs, unmatched)
    }

    var summary: String {
        var parts: [String] = apples.map { apple in
            let name = FgaRefillResource.allCases.first(where: { $0.yamlType == apple.type })?.label ?? apple.type
            return "\(name) \(apple.limit) 個"
        }
        if apples.isEmpty { parts.append("AP 回復なし") }
        parts.append(runs.map { "周回 \($0) 回" } ?? "周回 上限なし")
        if let wait = naturalWaitSecs { parts.append("自然回復待ち \(wait) 秒") }
        return parts.joined(separator: "、")
    }
}

extension FgaBraveChain {
    var androidName: String { self == .avoidEnding ? "Avoid" : rawValue }
}

extension FgaShuffleCards {
    var androidName: String { self == .noMatching ? "NoNPMatching" : rawValue }
}

extension FgaBondCEEffect {
    var androidName: String { self == .bonus ? "Default" : rawValue }
}

// MARK: - A small YAML reader for old quest files

struct FgaYamlEntry: Equatable {
    let key: String
    let value: FgaYamlNode
}

/// The block and flow YAML that quest files use: mappings, sequences (also
/// unindented under a key), flow `{}`/`[]`, quoted and block scalars.
indirect enum FgaYamlNode: Equatable {
    case null
    case scalar(String)
    case map([FgaYamlEntry])
    case seq([FgaYamlNode])

    subscript(key: String) -> FgaYamlNode? {
        entries.first { $0.key == key }?.value
    }

    var entries: [FgaYamlEntry] {
        if case .map(let entries) = self { return entries }
        return []
    }

    var items: [FgaYamlNode] {
        if case .seq(let items) = self { return items }
        return []
    }

    var text: String? {
        if case .scalar(let text) = self { return text }
        return nil
    }

    var int: Int? { text.flatMap { Int($0) } }

    var bool: Bool? {
        switch text?.lowercased() {
        case "true": return true
        case "false": return false
        default: return nil
        }
    }

    /// One line for reports, shortened.
    var display: String {
        let full: String
        switch self {
        case .null: full = "null"
        case .scalar(let text): full = text.contains("\n") ? "\"" + text.replacingOccurrences(of: "\n", with: "\\n") + "\"" : text
        case .map(let entries): full = "{" + entries.map { "\($0.key): \($0.value.display)" }.joined(separator: ", ") + "}"
        case .seq(let items): full = "[" + items.map(\.display).joined(separator: ", ") + "]"
        }
        return full.count > 120 ? String(full.prefix(117)) + "..." : full
    }
}

/// A place in an old YAML the reader could not use, or could not read
/// without changing the value. The import lists every one.
struct FgaYamlIssue: Equatable {
    let line: Int
    let message: String
}

final class FgaYamlParser {
    /// Deeper nesting is refused instead of overflowing the stack.
    static let maxDepth = 64

    private let raw: [String]
    private var pos = 0
    private var depth = 0
    private var stopped = false
    private var anchors: [String: FgaYamlNode] = [:]
    private(set) var issues: [FgaYamlIssue]

    /// The first line (1-based) the reader could not use, if any.
    var unreadLine: Int? { issues.map(\.line).min() }

    init(_ text: String) {
        let lines = text.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        var kept: [String] = []
        var found: [FgaYamlIssue] = []
        var content = false
        for (index, line) in lines.enumerated() {
            let start = line == "---" || line.hasPrefix("--- ")
            let end = line == "..." || line.hasPrefix("... ")
            if start || end {
                let trailing = String(line.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                let rest = lines[(index + 1)...].contains(where: Self.significant)
                if start && !content && (trailing.isEmpty || trailing.hasPrefix("#")) {
                    kept.append("")
                    continue
                }
                if start || rest {
                    found.append(FgaYamlIssue(line: index + 1, message: start && !content
                        ? "文書の開始行（---）に値があるため読めません"
                        : "2つ目以降の文書（--- の後）は読みません"))
                }
                break
            }
            if Self.significant(line) { content = true }
            kept.append(line)
        }
        raw = kept
        issues = found
    }

    func parseDocument() -> FgaYamlNode {
        let root = parseBlock(minIndent: 0)
        if !stopped, peek() != nil {
            fail("字下げの位置が合わないため、ここから後を読めません", line: pos + 1)
        }
        return root
    }

    // MARK: Lines

    private static func indent(of line: String) -> Int {
        line.prefix { $0 == " " }.count
    }

    static func significant(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        return !trimmed.isEmpty && !trimmed.hasPrefix("#")
    }

    /// Stops reading: the caller lists everything after this line as not read.
    private func fail(_ message: String, line: Int) {
        guard !stopped else { return }
        issues.append(FgaYamlIssue(line: line, message: message))
        stopped = true
        pos = raw.count
    }

    /// Keeps reading, but the value may differ from what YAML means.
    private func warn(_ message: String, line: Int) {
        issues.append(FgaYamlIssue(line: line, message: message))
    }

    private func peek() -> (indent: Int, content: String)? {
        while !stopped && pos < raw.count && !Self.significant(raw[pos]) { pos += 1 }
        guard !stopped, pos < raw.count else { return nil }
        let line = raw[pos]
        let indent = Self.indent(of: line)
        let rest = line.dropFirst(indent)
        if rest.first == "\t" {
            fail("タブで字下げした行は読めません", line: pos + 1)
            return nil
        }
        return (indent, Self.stripComment(String(rest)))
    }

    static func stripComment(_ text: String) -> String {
        var inSingle = false
        var inDouble = false
        var previous: Character = " "
        var out = ""
        for ch in text {
            if ch == "\"" && !inSingle && previous != "\\" {
                inDouble.toggle()
            } else if ch == "'" && !inDouble && (inSingle || previous == " " || previous == "[" || previous == "{" || previous == ",") {
                inSingle.toggle()
            } else if ch == "#" && !inSingle && !inDouble && (previous == " " || previous == "\t") {
                break
            }
            out.append(ch)
            previous = ch
        }
        return out.trimmingCharacters(in: .whitespaces)
    }

    private static func isSequenceItem(_ content: String) -> Bool {
        content == "-" || content.hasPrefix("- ")
    }

    /// `key: value` outside quotes and brackets.
    static func splitKey(_ text: String) -> (key: String, value: String)? {
        let chars = Array(text)
        guard let first = chars.first, first != "{", first != "[", first != "&", first != "*", first != "!",
              first != "-" || chars.count == 1 || chars[1] != " " else {
            return nil
        }
        var inSingle = false
        var inDouble = false
        var depth = 0
        for index in chars.indices {
            let ch = chars[index]
            if ch == "\"" && !inSingle {
                inDouble.toggle()
            } else if ch == "'" && !inDouble && (inSingle || index == 0) {
                inSingle.toggle()
            } else if !inSingle && !inDouble {
                if ch == "{" || ch == "[" { depth += 1 }
                if ch == "}" || ch == "]" { depth -= 1 }
                if ch == ":" && depth == 0 && (index + 1 == chars.count || chars[index + 1] == " ") {
                    var key = String(chars[..<index]).trimmingCharacters(in: .whitespaces)
                    let value = String(chars[(index + 1)...]).trimmingCharacters(in: .whitespaces)
                    if key.count >= 2, let q = key.first, (q == "\"" || q == "'"), key.last == q {
                        key = String(key.dropFirst().dropLast())
                    }
                    return key.isEmpty ? nil : (key, value)
                }
            }
        }
        return nil
    }

    /// `&name rest` → the anchor name and the rest.
    private static func splitAnchor(_ text: String) -> (name: String, rest: String) {
        let body = text.dropFirst()
        let name = body.prefix { !" \t,[]{}".contains($0) }
        return (String(name), String(body.dropFirst(name.count)).trimmingCharacters(in: .whitespaces))
    }

    private func enter(line: Int) -> Bool {
        guard depth < Self.maxDepth else {
            fail("入れ子が深すぎるため読めません", line: line)
            return false
        }
        depth += 1
        return true
    }

    // MARK: Block structure

    private func parseBlock(minIndent: Int) -> FgaYamlNode {
        guard let next = peek(), next.indent >= minIndent else { return .null }
        if Self.isSequenceItem(next.content) { return parseSequence(indent: next.indent) }
        if Self.splitKey(next.content) != nil { return parseMapping(indent: next.indent, firstLine: nil) }
        pos += 1
        return parseValue(next.content, keyIndent: next.indent, line: pos)
    }

    private func parseSequence(indent: Int) -> FgaYamlNode {
        guard enter(line: pos + 1) else { return .null }
        defer { depth -= 1 }
        var items: [FgaYamlNode] = []
        while let next = peek(), next.indent == indent, Self.isSequenceItem(next.content) {
            let rest = next.content == "-" ? "" : String(next.content.dropFirst(2))
            var trimmed = rest.trimmingCharacters(in: .whitespaces)
            var offset = indent + 2 + (rest.count - rest.drop { $0 == " " }.count)
            var anchor: String?
            if trimmed.hasPrefix("&") {
                let split = Self.splitAnchor(trimmed)
                if Self.splitKey(split.rest) != nil {
                    anchor = split.name
                    offset += trimmed.count - split.rest.count
                    trimmed = split.rest
                }
            }
            if Self.splitKey(trimmed) != nil {
                let node = parseMapping(indent: offset, firstLine: trimmed)
                if let name = anchor { anchors[name] = node }
                items.append(node)
            } else {
                pos += 1
                items.append(parseValue(trimmed, keyIndent: indent, line: pos))
            }
        }
        return .seq(items)
    }

    private func parseMapping(indent: Int, firstLine: String?) -> FgaYamlNode {
        guard enter(line: pos + 1) else { return .null }
        defer { depth -= 1 }
        var entries: [FgaYamlEntry] = []
        var pending = firstLine
        while !stopped {
            let content: String
            if let first = pending {
                content = first
                pending = nil
            } else {
                guard let next = peek(), next.indent == indent, !Self.isSequenceItem(next.content) else { break }
                content = next.content
            }
            guard let pair = Self.splitKey(content) else { break }
            pos += 1
            if pair.key == "<<" {
                fail("マージキー（<<）は読めません", line: pos)
                break
            }
            entries.append(FgaYamlEntry(key: pair.key, value: parseValue(pair.value, keyIndent: indent, line: pos)))
        }
        return .map(entries)
    }

    private func parseValue(_ value: String, keyIndent: Int, line: Int) -> FgaYamlNode {
        var text = value
        var anchor: String?
        if text.hasPrefix("&") {
            let split = Self.splitAnchor(text)
            guard !split.name.isEmpty else {
                fail("名前のないアンカー（&）は読めません", line: line)
                return .null
            }
            anchor = split.name
            text = split.rest
        }
        let node: FgaYamlNode
        if text.isEmpty {
            if let next = peek(), next.indent > keyIndent {
                node = parseBlock(minIndent: next.indent)
            } else if let next = peek(), next.indent == keyIndent, Self.isSequenceItem(next.content) {
                node = parseSequence(indent: keyIndent)
            } else {
                node = .null
            }
        } else if text.hasPrefix("|") || text.hasPrefix(">") {
            node = .scalar(blockScalar(header: text, keyIndent: keyIndent, line: line))
        } else {
            if text.hasPrefix("{") || text.hasPrefix("[") {
                // A flow collection may go on over lines indented below its key.
                while Self.unbalanced(text), pos < raw.count {
                    let next = raw[pos]
                    if Self.significant(next) && Self.indent(of: next) <= keyIndent { break }
                    text += " " + Self.stripComment(next.trimmingCharacters(in: .whitespaces))
                    pos += 1
                }
                if Self.unbalanced(text) {
                    fail("括弧が閉じていないため読めません", line: line)
                    return .null
                }
            }
            node = parseInline(text, line: line)
        }
        if let name = anchor, !stopped { anchors[name] = node }
        return node
    }

    private static func unbalanced(_ text: String) -> Bool {
        var depth = 0
        var inSingle = false
        var inDouble = false
        var previous: Character = " "
        for ch in text {
            if ch == "\"" && !inSingle && previous != "\\" { inDouble.toggle() }
            else if ch == "'" && !inDouble { inSingle.toggle() }
            else if !inSingle && !inDouble {
                if ch == "{" || ch == "[" { depth += 1 }
                if ch == "}" || ch == "]" { depth -= 1 }
            }
            previous = ch
        }
        return depth > 0
    }

    private func blockScalar(header: String, keyIndent: Int, line: Int) -> String {
        let folded = header.hasPrefix(">")
        let indicator = header.dropFirst()
        guard indicator.allSatisfy({ "+-123456789".contains($0) }), indicator.count <= 2 else {
            fail("ブロック形式の見出し \(header) を読めません", line: line)
            return ""
        }
        var blockIndent: Int? = indicator.first(where: \.isNumber).flatMap { Int(String($0)) }.map { keyIndent + $0 }
        var body: [String] = []
        while pos < raw.count {
            let text = raw[pos]
            if text.trimmingCharacters(in: .whitespaces).isEmpty {
                body.append("")
                pos += 1
                continue
            }
            let indent = Self.indent(of: text)
            if indent <= keyIndent { break }
            if blockIndent == nil { blockIndent = indent }
            guard let base = blockIndent, indent >= base else { break }
            body.append(String(text.dropFirst(base)))
            pos += 1
        }
        var trailing = 0
        while let last = body.last, last.isEmpty {
            body.removeLast()
            trailing += 1
        }
        var text: String
        if folded {
            if body.contains(where: { $0.hasPrefix(" ") || $0.hasPrefix("\t") }) {
                warn("折り返し（>）の中の字下げした行は、改行の扱いが変わることがあります", line: line)
            }
            text = ""
            var previousEmpty = true
            for row in body {
                if row.isEmpty {
                    text += "\n"
                    previousEmpty = true
                } else {
                    if !previousEmpty { text += " " }
                    text += row
                    previousEmpty = false
                }
            }
        } else {
            text = body.joined(separator: "\n")
        }
        if indicator.contains("+") {
            text += String(repeating: "\n", count: trailing + 1)
        } else if !indicator.contains("-") && !body.isEmpty {
            text += "\n"
        }
        return text
    }

    // MARK: Flow values

    private struct Cursor {
        let chars: [Character]
        let insideFlow: Bool
        var i = 0

        init(_ text: String) {
            chars = Array(text.trimmingCharacters(in: .whitespaces))
            insideFlow = chars.first == "{" || chars.first == "["
        }

        var current: Character? { i < chars.count ? chars[i] : nil }

        mutating func skipSpaces() {
            while let ch = current, ch == " " || ch == "\t" { i += 1 }
        }

        mutating func name() -> String {
            var out = ""
            while let ch = current, !" \t,[]{}".contains(ch) {
                out.append(ch)
                i += 1
            }
            return out
        }
    }

    private func parseInline(_ text: String, line: Int) -> FgaYamlNode {
        var cursor = Cursor(text)
        let node = flowValue(&cursor, depth: 0, line: line)
        cursor.skipSpaces()
        if !stopped && cursor.insideFlow && cursor.current != nil {
            fail("括弧の後の \(String(cursor.chars[cursor.i...])) を読めません", line: line)
        }
        return node
    }

    private func flowValue(_ c: inout Cursor, depth: Int, line: Int) -> FgaYamlNode {
        c.skipSpaces()
        guard !stopped, let ch = c.current else { return .null }
        guard depth < Self.maxDepth else {
            fail("入れ子が深すぎるため読めません", line: line)
            return .null
        }
        switch ch {
        case "{":
            c.i += 1
            var entries: [FgaYamlEntry] = []
            while !stopped {
                c.skipSpaces()
                guard let next = c.current else {
                    fail("括弧が閉じていないため読めません", line: line)
                    return .null
                }
                if next == "}" { c.i += 1; return .map(entries) }
                if next == "," { c.i += 1; continue }
                let start = c.i
                let key = scalar(&c, stops: [":", ",", "}"], line: line)
                c.skipSpaces()
                var item = FgaYamlNode.null
                if c.current == ":" {
                    c.i += 1
                    item = flowValue(&c, depth: depth + 1, line: line)
                }
                if key == "<<" {
                    fail("マージキー（<<）は読めません", line: line)
                    return .null
                }
                entries.append(FgaYamlEntry(key: key, value: item))
                if c.i == start { c.i += 1 }
            }
            return .null
        case "[":
            c.i += 1
            var items: [FgaYamlNode] = []
            while !stopped {
                c.skipSpaces()
                guard let next = c.current else {
                    fail("括弧が閉じていないため読めません", line: line)
                    return .null
                }
                if next == "]" { c.i += 1; return .seq(items) }
                if next == "," { c.i += 1; continue }
                let start = c.i
                items.append(flowValue(&c, depth: depth + 1, line: line))
                if c.i == start { c.i += 1 }
            }
            return .null
        case "&":
            c.i += 1
            let name = c.name()
            guard !name.isEmpty else {
                fail("名前のないアンカー（&）は読めません", line: line)
                return .null
            }
            let node = flowValue(&c, depth: depth + 1, line: line)
            if !stopped { anchors[name] = node }
            return node
        case "*":
            c.i += 1
            let name = c.name()
            guard let node = anchors[name] else {
                fail("エイリアス *\(name) の参照先がないため読めません", line: line)
                return .null
            }
            return node
        case "!":
            fail("タグ（!）は読めません", line: line)
            return .null
        default:
            let quoted = ch == "\"" || ch == "'"
            let text = scalar(&c, stops: [",", "]", "}"], line: line)
            if !quoted && (text == "null" || text == "~" || text.isEmpty) { return .null }
            return .scalar(text)
        }
    }

    /// A quoted scalar, or plain text up to one of `stops` inside a flow
    /// collection (at the top level the whole text is the scalar).
    private func scalar(_ c: inout Cursor, stops: Set<Character>, line: Int) -> String {
        c.skipSpaces()
        guard let quote = c.current else { return "" }
        if quote == "\"" || quote == "'" {
            return quotedScalar(&c, quote: quote, line: line)
        }
        var out = ""
        while let ch = c.current {
            if c.insideFlow && stops.contains(ch) {
                let next = c.i + 1 < c.chars.count ? c.chars[c.i + 1] : " "
                if ch != ":" || next == " " || next == "," || next == "}" { break }
            }
            out.append(ch)
            c.i += 1
        }
        return out.trimmingCharacters(in: .whitespaces)
    }

    private func quotedScalar(_ c: inout Cursor, quote: Character, line: Int) -> String {
        c.i += 1
        var out = ""
        while let ch = c.current {
            if quote == "'" {
                c.i += 1
                if ch == "'" {
                    if c.current == "'" {
                        out.append("'")
                        c.i += 1
                        continue
                    }
                    return out
                }
                out.append(ch)
                continue
            }
            c.i += 1
            if ch == "\"" { return out }
            guard ch == "\\" else {
                out.append(ch)
                continue
            }
            guard let escape = c.current else { break }
            c.i += 1
            let simple: [Character: String] = [
                "0": "\u{0}", "a": "\u{07}", "b": "\u{08}", "t": "\t", "\t": "\t", "n": "\n", "v": "\u{0B}",
                "f": "\u{0C}", "r": "\r", "e": "\u{1B}", " ": " ", "\"": "\"", "/": "/", "\\": "\\",
                "N": "\u{85}", "_": "\u{A0}", "L": "\u{2028}", "P": "\u{2029}"
            ]
            if let value = simple[escape] {
                out += value
                continue
            }
            let width = escape == "x" ? 2 : escape == "u" ? 4 : escape == "U" ? 8 : 0
            let end = c.i + width
            guard width > 0, end <= c.chars.count,
                  let code = UInt32(String(c.chars[c.i..<end]), radix: 16), let scalar = Unicode.Scalar(code) else {
                fail("二重引用符の中の \\\(escape) を読めません", line: line)
                return out
            }
            out.unicodeScalars.append(scalar)
            c.i = end
        }
        fail("引用符が行内で閉じていないため読めません（複数行の引用は読めません）", line: line)
        return out
    }
}
