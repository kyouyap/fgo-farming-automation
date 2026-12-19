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

    // MARK: - Android FGA 972ff4c3 JSON Import / Export

    func importAndroidFgaJSON(_ data: Data) throws -> [FgaBattleConfig] {
        let raw = try JSONSerialization.jsonObject(with: data, options: [])
        if let dict = raw as? [String: Any] {
            return [try decodeConfigObject(dict, rawData: data)]
        }
        if let array = raw as? [[String: Any]] {
            return try array.map { item in
                let itemData = try JSONSerialization.data(withJSONObject: item, options: [])
                return try decodeConfigObject(item, rawData: itemData)
            }
        }
        throw NSError(domain: "FgaStore", code: 10, userInfo: [
            NSLocalizedDescriptionKey: "FGA設定JSONはオブジェクトまたは配列である必要があります。"
        ])
    }

    func exportAndroidFgaJSON(_ configs: [FgaBattleConfig]) throws -> Data {
        let encodedMaps = configs.map(encodeAndroidFgaMap)
        let payload: Any = encodedMaps.count == 1 ? encodedMaps[0] : encodedMaps
        return try JSONSerialization.data(withJSONObject: payload, options: [.prettyPrinted, .sortedKeys])
    }

    private func decodeConfigObject(_ dict: [String: Any], rawData: Data) throws -> FgaBattleConfig {
        let isAndroidWire = dict.keys.contains { key in
            key.hasPrefix("autoskill_") || key.hasPrefix("support_") || key.hasPrefix("battle_config_") ||
            key == "spam_x" || [
                "card_priority", "servant_priority", "chain_priority", "shuffle_cards", "shuffle_cards_wave",
                "use_servant_priority", "use_chain_priority", "use_servant_priority_per_wave",
                "use_chain_priority_per_wave", "auto_skill_rearrange_cards", "auto_skill_brave_chains"
            ].contains(key)
        }
        if !isAndroidWire, let internalCfg = try? decoder.decode(FgaBattleConfig.self, from: rawData) {
            var copy = internalCfg
            if copy.id.isEmpty { copy.id = UUID().uuidString }
            return copy
        }
        return try decodeAndroidFgaMap(dict)
    }

    private func decodeAndroidFgaMap(_ map: [String: Any]) throws -> FgaBattleConfig {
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
        var cfg = FgaBattleConfig()
        cfg.id = UUID().uuidString
        cfg.name = stringValue(map["autoskill_name"]) ?? "--"
        cfg.skillCommand = stringValue(map["autoskill_cmd"]) ?? ""
        cfg.notes = stringValue(map["autoskill_notes"]) ?? ""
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
            guard let text = rawShuffle as? String, let parsed = FgaShuffleCards(rawValue: text) else {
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
        if let spamRaw = stringValue(map["spam_x"]),
           let spamData = spamRaw.data(using: .utf8),
           let decodedSpam = try? decoder.decode([FgaServantSpamConfig].self, from: spamData),
           !decodedSpam.isEmpty {
            var padded = decodedSpam
            while padded.count < 6 { padded.append(FgaServantSpamConfig()) }
            cfg.spam = Array(padded.prefix(6))
        }
        cfg.party = intValue(map["autoskill_party"]) ?? -1
        cfg.materials = stringArray(map["battle_config_mat"])
        if let srvRaw = stringValue(map["battle_config_server"]), !srvRaw.isEmpty {
            cfg.server = FgaGameServer(serialized: srvRaw)
        }
        cfg.autoChooseTarget = boolValue(map["auto_choose_target"]) ?? false
        cfg.addRaidTurnDelay = boolValue(map["add_raid_delay"]) ?? false
        cfg.raidTurnDelaySeconds = intValue(map["raid_delay_seconds"]) ?? 3

        var support = FgaSupportPrefs()
        support.friendNames = stringArray(map["support_friend_names_list"])
        support.preferredServants = stringArray(map["support_pref_servant_list"])
        support.mlb = boolValue(map["support_pref_ce_mlb"]) ?? false
        support.preferredCEs = stringArray(map["support_pref_ce_list"])
        support.friendsOnly = boolValue(map["support_friends_only"]) ?? false
        if let rawMode = stringValue(map["support_mode"]),
           let parsed = FgaSupportSelectionMode(rawValue: rawMode) {
            support.selectionMode = parsed
        }
        if let rawFallback = stringValue(map["support_fallback"]),
           let parsed = FgaSupportFallback(rawValue: rawFallback) {
            support.fallbackTo = parsed
        }
        if let rawClass = stringValue(map["autoskill_support_class"]),
           let parsed = FgaSupportClass(rawValue: rawClass) {
            support.supportClass = parsed
        }
        support.alsoCheckAll = boolValue(map["also_check_all"]) ?? false
        support.maxAscended = boolValue(map["support_max_ascended"]) ?? false
        support.skill1Max = boolValue(map["support_skill_max_1"]) ?? false
        support.skill2Max = boolValue(map["support_skill_max_2"]) ?? false
        support.skill3Max = boolValue(map["support_skill_max_3"]) ?? false
        support.grandServant = boolValue(map["support_grand_servant"]) ?? false
        if let rawBond = stringValue(map["support_bond_ce_effect"]),
           let parsed = FgaBondCEEffect(rawValue: rawBond) {
            support.bondCEEffect = parsed
        }
        support.requireBothNormalAndRewardMatch =
            boolValue(map["support_require_both_normal_and_reward_match"]) ?? false
        cfg.support = support
        return cfg
    }

    private func encodeAndroidFgaMap(_ cfg: FgaBattleConfig) -> [String: Any] {
        var out: [String: Any] = [
            "autoskill_name": cfg.name,
            "autoskill_cmd": cfg.skillCommand,
            "autoskill_notes": cfg.notes,
            "card_priority": cfg.cardPriority,
            "auto_skill_rearrange_cards": cfg.rearrangeCards.map { $0 ? "T" : "F" }.joined(separator: ","),
            "auto_skill_brave_chains": cfg.braveChains.map { $0 == .avoidEnding ? "Avoid" : $0.rawValue }.joined(separator: ","),
            "shuffle_cards": cfg.shuffleCards.rawValue,
            "shuffle_cards_wave": cfg.shuffleCardsWave,
            "use_servant_priority": cfg.useServantPriority,
            "use_servant_priority_per_wave": cfg.useServantPriorityPerWave.map { $0 ? "T" : "F" }.joined(separator: ","),
            "servant_priority": cfg.servantPriority,
            "use_chain_priority": cfg.useChainPriority,
            "use_chain_priority_per_wave": cfg.useChainPriorityPerWave.map { $0 ? "T" : "F" }.joined(separator: ","),
            "chain_priority": cfg.chainPriority,
            "autoskill_party": String(cfg.party),
            "battle_config_mat": cfg.materials,
            "battle_config_server": cfg.server?.rawValue ?? "",
            "auto_choose_target": cfg.autoChooseTarget,
            "add_raid_delay": cfg.addRaidTurnDelay,
            "raid_delay_seconds": String(cfg.raidTurnDelaySeconds),
            "support_friend_names_list": cfg.support.friendNames,
            "support_pref_servant_list": cfg.support.preferredServants,
            "support_pref_ce_mlb": cfg.support.mlb,
            "support_pref_ce_list": cfg.support.preferredCEs,
            "support_friends_only": cfg.support.friendsOnly,
            "support_mode": cfg.support.selectionMode.rawValue,
            "support_fallback": cfg.support.fallbackTo.rawValue,
            "autoskill_support_class": cfg.support.supportClass.rawValue,
            "also_check_all": cfg.support.alsoCheckAll,
            "support_max_ascended": cfg.support.maxAscended,
            "support_skill_max_1": cfg.support.skill1Max,
            "support_skill_max_2": cfg.support.skill2Max,
            "support_skill_max_3": cfg.support.skill3Max,
            "support_grand_servant": cfg.support.grandServant,
            "support_bond_ce_effect": cfg.support.bondCEEffect.rawValue,
            "support_require_both_normal_and_reward_match": cfg.support.requireBothNormalAndRewardMatch
        ]
        if let spamData = try? JSONEncoder().encode(cfg.spam),
           let spamString = String(data: spamData, encoding: .utf8) {
            out["spam_x"] = spamString
        }
        return out
    }

    // MARK: - Legacy .local/*.yaml Importer

    func importLegacyQuestYAML(at url: URL) throws -> FgaBattleConfig {
        let text = try String(contentsOf: url, encoding: .utf8)
        let lines = text.components(separatedBy: .newlines)

        var cfg = FgaBattleConfig()
        cfg.id = UUID().uuidString
        cfg.name = scalar(named: "quest", in: lines) ?? url.deletingPathExtension().lastPathComponent
        if let srv = scalar(named: "server", in: lines), let parsed = FgaGameServer(serialized: srv) {
            cfg.server = parsed
        } else {
            cfg.server = .jp
        }
        if let partySel = scalar(named: "party_selection", in: lines), let num = Int(partySel) {
            cfg.party = num
        }
        if let mode = nestedScalar(parent: "support", key: "mode", in: lines) {
            switch mode.lowercased() {
            case "first": cfg.support.selectionMode = .first
            case "manual": cfg.support.selectionMode = .manual
            case "preferred": cfg.support.selectionMode = .preferred
            default: break
            }
        }
        if let fallback = nestedScalar(parent: "support", key: "fallback", in: lines) {
            switch fallback.lowercased() {
            case "first": cfg.support.fallbackTo = .first
            case "manual": cfg.support.fallbackTo = .manual
            case "stop", "none": cfg.support.fallbackTo = .none
            default: break
            }
        }
        if let cls = nestedScalar(parent: "support", key: "class", in: lines),
           let parsed = FgaSupportClass.allCases.first(where: { $0.rawValue.lowercased() == cls.lowercased() }) {
            cfg.support.supportClass = parsed
        }
        if let fgaPriority = scalar(named: "fga_card_priority", in: lines) {
            cfg.cardPriority = fgaPriority
        } else if let cp = scalar(named: "card_priority", in: lines) {
            let mapped = cp
                .trimmingCharacters(in: CharacterSet(charactersIn: "[] "))
                .split(separator: ",")
                .compactMap { raw -> String? in
                    switch raw.trimmingCharacters(in: .whitespaces).lowercased() {
                    case "buster", "b": return "B"
                    case "arts", "a": return "A"
                    case "quick", "q": return "Q"
                    default: return nil
                    }
                }
            cfg.cardPriority = mapped.isEmpty ? "B, A, Q" : mapped.joined(separator: ", ")
        } else {
            cfg.cardPriority = "B, A, Q"
        }
        cfg.skillCommand = extractSkillCommandFromLegacyYAML(lines)

        let partyKey = scalar(named: "party", in: lines)
        let apCost = scalar(named: "ap_cost", in: lines).flatMap(Int.init)
        cfg.macBinding = FgaMacBinding(
            baseYamlPath: url.path,
            partyKey: partyKey,
            apCost: apCost
        )
        return cfg
    }

    private func extractSkillCommandFromLegacyYAML(_ lines: [String]) -> String {
        var inTurns = false
        var waves: [(wave: Int, tokens: [String])] = []
        var currentWave: Int?
        var currentTokens: [String] = []
        let skillLetters = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
        let masterLetters = ["j", "k", "l"]

        func flush() {
            if let w = currentWave {
                waves.append((w, currentTokens))
            }
            currentWave = nil
            currentTokens = []
        }

        for rawLine in lines {
            let trimmed = rawLine.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty || trimmed.hasPrefix("#") { continue }
            if !rawLine.hasPrefix(" ") && !rawLine.hasPrefix("\t") {
                if inTurns { flush(); inTurns = false }
                if trimmed == "turns:" { inTurns = true }
                continue
            }
            guard inTurns else { continue }
            if trimmed.hasPrefix("- wave:") {
                flush()
                let numStr = trimmed.dropFirst("- wave:".count).trimmingCharacters(in: .whitespaces)
                currentWave = Int(numStr) ?? (waves.count + 1)
                continue
            }
            if trimmed.hasPrefix("- skill:") {
                let body = String(trimmed.dropFirst("- skill:".count))
                    .trimmingCharacters(in: .whitespaces)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "{}"))
                let kv = parseInlineMap(body)
                if let srv = kv["servant"].flatMap(Int.init), (1...3).contains(srv),
                   let sl = kv["slot"].flatMap(Int.init), (1...3).contains(sl) {
                    var tok = skillLetters[(srv - 1) * 3 + (sl - 1)]
                    if let t = kv["target"].flatMap(Int.init), (1...3).contains(t) { tok += "\(t)" }
                    currentTokens.append(tok)
                }
            } else if trimmed.hasPrefix("- np:") {
                let numStr = trimmed.dropFirst("- np:".count).trimmingCharacters(in: .whitespaces)
                if let np = Int(numStr), (1...3).contains(np) {
                    currentTokens.append("\(np + 3)")
                }
            } else if trimmed.hasPrefix("- enemy_target:") {
                let numStr = trimmed.dropFirst("- enemy_target:".count).trimmingCharacters(in: .whitespaces)
                if let enemy = Int(numStr), (1...6).contains(enemy) {
                    currentTokens.append("t\(enemy)")
                }
            } else if trimmed.hasPrefix("- master_skill:") {
                let body = String(trimmed.dropFirst("- master_skill:".count))
                    .trimmingCharacters(in: .whitespaces)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "{}"))
                let kv = parseInlineMap(body)
                if let sl = kv["slot"].flatMap(Int.init), (1...3).contains(sl) {
                    var tok = masterLetters[sl - 1]
                    if let t = kv["target"].flatMap(Int.init), (1...3).contains(t) { tok += "\(t)" }
                    currentTokens.append(tok)
                }
            } else if trimmed.hasPrefix("- {") && trimmed.hasSuffix("}") {
                let inner = String(trimmed.dropFirst(3).dropLast(1))
                let kv = parseInlineMap(inner)
                if let skillIdx = kv["skill"].flatMap(Int.init), (1...9).contains(skillIdx) {
                    var tok = skillLetters[skillIdx - 1]
                    if let t = kv["target"].flatMap(Int.init), (1...3).contains(t) {
                        tok += String(t)
                    }
                    currentTokens.append(tok)
                } else if let ms = kv["master_skill"].flatMap(Int.init), (1...3).contains(ms) {
                    var tok = masterLetters[ms - 1]
                    if let t = kv["target"].flatMap(Int.init), (1...3).contains(t) {
                        tok += String(t)
                    }
                    currentTokens.append(tok)
                } else if let np = kv["np"].flatMap(Int.init), (1...3).contains(np) {
                    currentTokens.append(String(np + 3))
                } else if let enemy = kv["enemy"].flatMap(Int.init), (1...6).contains(enemy) {
                    currentTokens.append("t\(enemy)")
                } else if let front = kv["front"].flatMap(Int.init), let back = kv["back"].flatMap(Int.init) {
                    currentTokens.append("x\(front)\(back)")
                }
            }
        }
        flush()
        guard !waves.isEmpty else { return "" }
        var turnStrings: [String] = []
        var prevWave = waves[0].wave
        for (idx, entry) in waves.enumerated() {
            let body = entry.tokens.isEmpty ? "0" : entry.tokens.joined()
            if idx == 0 {
                turnStrings.append(body)
            } else if entry.wave > prevWave {
                turnStrings.append("#")
                turnStrings.append(body)
                prevWave = entry.wave
            } else {
                turnStrings.append(body)
            }
        }
        return turnStrings.joined(separator: ",")
    }

    private func parseInlineMap(_ body: String) -> [String: String] {
        var result: [String: String] = [:]
        for part in body.split(separator: ",") {
            let pair = part.split(separator: ":", maxSplits: 1)
            if pair.count == 2 {
                let k = pair[0].trimmingCharacters(in: .whitespaces)
                let v = pair[1].trimmingCharacters(in: .whitespaces).trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                result[k] = v
            }
        }
        return result
    }

    private func scalar(named key: String, in lines: [String]) -> String? {
        let prefix = "\(key):"
        for line in lines where !line.hasPrefix(" ") && !line.hasPrefix("\t") {
            if line.hasPrefix(prefix) {
                let raw = String(line.dropFirst(prefix.count))
                    .trimmingCharacters(in: .whitespaces)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                return raw.isEmpty ? nil : raw
            }
        }
        return nil
    }

    private func nestedScalar(parent: String, key: String, in lines: [String]) -> String? {
        var inside = false
        let prefix = "\(key):"
        for line in lines {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty || trimmed.hasPrefix("#") { continue }
            if !line.hasPrefix(" ") && !line.hasPrefix("\t") {
                inside = (trimmed == "\(parent):")
                continue
            }
            if inside && trimmed.hasPrefix(prefix) {
                let raw = String(trimmed.dropFirst(prefix.count))
                    .trimmingCharacters(in: .whitespaces)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                return raw.isEmpty ? nil : raw
            }
        }
        return nil
    }

    private func stringValue(_ raw: Any?) -> String? {
        if let s = raw as? String { return s }
        if let n = raw as? NSNumber { return n.stringValue }
        return nil
    }

    private func intValue(_ raw: Any?) -> Int? {
        if let i = raw as? Int { return i }
        if let s = raw as? String { return Int(s.trimmingCharacters(in: .whitespaces)) }
        if let n = raw as? NSNumber { return n.intValue }
        return nil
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

    private func stringArray(_ raw: Any?) -> [String] {
        if let arr = raw as? [String] { return arr }
        if let arr = raw as? [Any] { return arr.compactMap(stringValue) }
        return []
    }
}
