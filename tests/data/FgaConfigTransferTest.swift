import Foundation

/// Android `.fga` files and old quest YAML through the monitor's two-step
/// import, the store and the export, without a device.
@main
enum FgaConfigTransferTest {
    static let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("fga_configs")
    static let repoRoot = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()

    static func main() {
        let args = CommandLine.arguments
        guard args.count >= 2 else {
            fputs("usage: FgaConfigTransferTest <fgo-binary>\n", stderr)
            exit(2)
        }
        let fgo = URL(fileURLWithPath: args[1])
        do {
            try androidFixturesRoundTrip()
            try reportsListEveryLoss()
            try importNeverOverwrites(fgo: fgo)
            try serverReadiness(fgo: fgo)
            try legacyYamlRoundTrip(fgo: fgo)
            try docsListEveryKey()
            try yamlReaderReportsWhatItCannotRead()
            try olderMacExportsAreFlagged()
            print("FgaConfigTransferTest passed")
        } catch {
            fputs("FgaConfigTransferTest failed: \(error)\n", stderr)
            exit(1)
        }
    }

    static func expect(_ condition: Bool, _ message: String) throws {
        guard condition else {
            throw NSError(domain: "FgaConfigTransferTest", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
        }
    }

    static func scratch(_ name: String) throws -> URL {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("\(name)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    static func wireObject(_ data: Data) throws -> [String: FgaWireValue] {
        guard let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw CocoaError(.fileReadCorruptFile)
        }
        return object.compactMapValues(FgaWireValue.init(json:))
    }

    /// Spam is a JSON string inside JSON; compare what it means.
    static func sameValue(_ key: String, _ a: FgaWireValue?, _ b: FgaWireValue?) -> Bool {
        if key == "spam_x", case .string(let x)? = a, case .string(let y)? = b {
            return FgaStore.decodeSpamWire(x).map(\.spam) == FgaStore.decodeSpamWire(y).map(\.spam)
        }
        return a == b
    }

    static let androidFiles = ["jp", "jp-bfgo", "en", "en-bfgo", "cn", "tw", "kr"]

    // MARK: - Acceptance 1: Android fixtures of every server

    static func androidFixturesRoundTrip() throws {
        let tmp = try scratch("fga-android-roundtrip")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let store = FgaStore(dirRoot: tmp.appendingPathComponent("fga"))
        let urls = androidFiles.map { fixtures.appendingPathComponent("\($0).fga") }
        let preview = FgaConfigTransfer.preview(urls: urls, store: store, workspaceRoot: tmp)
        try expect(preview.failures.isEmpty && preview.candidates.count == urls.count, "every fixture must preview: \(preview.failures)")
        let added = try FgaConfigTransfer.commit(preview, store: store)
        // Order: the configs keep the order they were imported in.
        try expect(store.listConfigs().map(\.id) == added.map(\.id), "imported configs must keep their order")
        let servers: [FgaGameServer] = [.jp, .jp, .en, .en, .cn, .tw, .kr]
        for (index, url) in urls.enumerated() {
            let original = try wireObject(Data(contentsOf: url))
            guard let saved = store.loadConfig(id: added[index].id) else { throw CocoaError(.fileReadCorruptFile) }
            try expect(saved.server == servers[index], "\(url.lastPathComponent): server \(String(describing: saved.server))")
            let candidate = preview.candidates[index]
            let reported = Set(candidate.notes.map(\.key))
            for key in original.keys {
                try expect(reported.contains(key), "\(url.lastPathComponent): \(key) must be in the import report")
            }
            for entry in FgaStore.androidKeys where original[entry.key] == nil {
                try expect(candidate.notes.contains { $0.key == entry.key && $0.status == .defaulted },
                           "\(url.lastPathComponent): absent \(entry.key) must be listed as defaulted")
            }
            try expect(candidate.notes(.unconvertible).isEmpty, "\(url.lastPathComponent) has no lossy values: \(candidate.notes(.unconvertible))")

            // Export from the store and through the one-file-per-config export.
            let single = try wireObject(store.exportAndroidFgaJSON([saved]))
            guard let file = try store.androidExportFiles([saved]).first else { throw CocoaError(.fileWriteUnknown) }
            let perFile = try wireObject(file.data)
            for exported in [single, perFile] {
                for (key, value) in original {
                    try expect(sameValue(key, exported[key], value),
                               "\(url.lastPathComponent): \(key) exported \(exported[key]?.display ?? "nil"), was \(value.display)")
                }
                for entry in FgaStore.androidKeys where original[entry.key] == nil {
                    try expect(sameValue(entry.key, exported[entry.key], entry.androidDefault),
                               "\(url.lastPathComponent): \(entry.key) must export Android's default, got \(exported[entry.key]?.display ?? "nil")")
                }
                try expect(Set(exported.keys) == Set(original.keys).union(FgaStore.androidKeys.map(\.key)),
                           "\(url.lastPathComponent): export must hold the known and the extension keys only")
            }
            // Importing the export again gives the same config.
            var again = try store.decodeImportData(file.data)[0].config
            again.id = saved.id
            try expect(again == saved, "\(url.lastPathComponent): a second round trip must not change the config")
        }
        let jp = try store.loadConfig(id: added[0].id) ?? { throw CocoaError(.fileReadCorruptFile) }()
        try expect(jp.name == "日本版・素材周回（往復確認）" && jp.notes == "1行目: 宝具は3ターン目\n2行目: サポートは術",
                   "Japanese name and notes must survive")
        try expect(jp.party == 13, "Android party index 12 is the 13th party, got \(jp.party)")
        try expect(jp.support.preferredServants == ["キャスター候補1", "キャスター候補2"] && jp.materials == ["Proof", "Bone", "Fang"],
                   "lists must keep their order")
        try expect(jp.cardPriority.hasSuffix("\nB, A, Q") && jp.braveChains == [.none, .avoidEnding] && jp.spam[0].skills[2].target == .slot2,
                   "tactics must survive")
        try expect(jp.androidExtras?["skill_delay"] == .int(600), "a Fine-Tune-like extension key is only kept")

        // The Mac's array file keeps the list order; Android gets one file per config.
        let configs = store.listConfigs()
        let array = try store.decodeImportData(store.exportAndroidFgaJSON(configs)).map(\.config.name)
        try expect(array == configs.map(\.name), "the array export must keep the order")
        let names = try store.androidExportFiles(configs).map(\.name)
        try expect(Set(names).count == names.count && names.allSatisfy { $0.hasSuffix(".fga") }, "file names must not repeat: \(names)")
    }

    // MARK: - Acceptance 1: what the import cannot carry is listed

    static func reportsListEveryLoss() throws {
        let tmp = try scratch("fga-losses")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let store = FgaStore(dirRoot: tmp.appendingPathComponent("fga"))
        let lossy: [String: Any] = [
            "autoskill_name": "損失の確認", "autoskill_party": "20", "support_fallback": "Preferred",
            "spam_x": "{broken", "battle_config_server": "Xx", "raid_delay_seconds": "soon",
            "future_object": ["nested": true], "future_text": "kept"
        ]
        let file = tmp.appendingPathComponent("lossy.fga")
        try JSONSerialization.data(withJSONObject: lossy).write(to: file)
        let preview = FgaConfigTransfer.preview(urls: [file], store: store, workspaceRoot: tmp)
        guard let candidate = preview.candidates.first else { throw CocoaError(.fileReadCorruptFile) }
        let unconvertible = Set(candidate.notes(.unconvertible).map(\.key))
        try expect(unconvertible.isSuperset(of: ["autoskill_party", "support_fallback", "spam_x", "battle_config_server",
                                                 "raid_delay_seconds", "future_object"]),
                   "every lossy value must be listed: \(unconvertible)")
        try expect(candidate.notes(.storedOnly).map(\.key) == ["future_text"], "extension keys are stored only")
        let titles = candidate.sections.map(\.title)
        try expect(titles.first == FgaTransferStatus.unconvertible.label, "losses come first: \(titles)")
        try expect(titles.contains(FgaTransferStatus.needsBinding.label), "missing bindings must be listed: \(titles)")
        try expect(preview.summary.contains("変換できない"), "the summary must mention the losses: \(preview.summary)")
        // Exporting without edits gives the original values back.
        let exported = try wireObject(store.exportAndroidFgaJSON([candidate.config]))
        for key in ["autoskill_party", "support_fallback", "spam_x", "battle_config_server", "raid_delay_seconds", "future_text"] {
            try expect(exported[key] == FgaWireValue(json: lossy[key] as Any), "\(key) must export as it was, got \(exported[key]?.display ?? "nil")")
        }
        // A broken card setting stops the file, not the others.
        let broken = tmp.appendingPathComponent("broken.fga")
        try Data(#"{"card_priority":[]}"#.utf8).write(to: broken)
        let mixed = FgaConfigTransfer.preview(urls: [broken, file], store: store, workspaceRoot: tmp)
        try expect(mixed.failures.map(\.source) == ["broken.fga"] && mixed.failures[0].message.contains("card_priority")
                   && mixed.candidates.count == 1, "a broken file must be reported alone: \(mixed.failures)")

        // Every top-level key of an old YAML is accounted for.
        let legacy = try store.importLegacyQuestYAMLWithNotes(at: fixtures.appendingPathComponent("legacy-quest.yaml"))
        func keys(_ status: FgaTransferStatus) -> Set<String> { Set(legacy.notes.filter { $0.status == status }.map(\.key)) }
        try expect(keys(.converted) == ["quest", "server", "notes", "party_selection", "card_priority", "turns", "support.mode",
                                        "support.fallback", "support.class_tab", "support.also_check_all", "support.fga_preferred"],
                   "converted: \(keys(.converted))")
        try expect(keys(.inherited) == ["party", "ap_cost", "ap_cap", "mirror_canvas"], "inherited: \(keys(.inherited))")
        try expect(keys(.notImported) == ["version", "mirrored", "runs", "apples", "natural_ap_wait_secs", "batch_refill",
                                          "skip_servant_face_card_check", "diagnostic_frames", "support.max_refreshes", "budget"],
                   "not imported: \(keys(.notImported))")
        try expect(keys(.unconvertible).isEmpty && keys(.defaulted).isEmpty, "no other losses: \(legacy.notes)")
        let cfg = legacy.config
        try expect(cfg.name == "素材集め（往復確認）" && cfg.notes == "1行目: 宝具は2ターン目\n2行目: 礼装は #付き の名前でも可\n",
                   "name and block notes: \(cfg.notes.debugDescription)")
        try expect(cfg.skillCommand == "ae1t2,j24,#,5,#,i6", "turns: \(cfg.skillCommand)")
        try expect(cfg.cardPriority == "A, B, Q" && cfg.party == 3 && cfg.support.supportClass == .caster
                   && cfg.support.alsoCheckAll && cfg.support.preferredCEs == ["礼装候補"], "support and cards: \(cfg)")
        try expect(cfg.macBinding?.partyKey == "往復確認編成" && cfg.macBinding?.apCost == 40, "bindings: \(String(describing: cfg.macBinding))")
        try expect(legacy.budget?.summary == "黄金の果実 2 個、赤銅の果実 30 個、周回 10 回、自然回復待ち 300 秒",
                   "budget summary: \(legacy.budget?.summary ?? "nil")")

        let inherit = try store.importLegacyQuestYAMLWithNotes(at: fixtures.appendingPathComponent("legacy-inherit.yaml"))
        try expect(inherit.config.skillCommand.isEmpty && inherit.config.notes == "メモ: 一行",
                   "unconvertible turns must leave the command empty: \(inherit.config.skillCommand)")
        try expect(inherit.notes.contains { $0.key == "turns" && $0.status == .inherited && $0.detail.contains("if_enemies_remain") },
                   "the turns that stay in the YAML must be named")
    }

    // MARK: - Acceptance 2: nothing existing is overwritten

    /// A path below `root`, starting with "/".
    static func relative(_ url: URL, to root: URL) -> String {
        String(url.resolvingSymlinksInPath().path.dropFirst(root.resolvingSymlinksInPath().path.count))
    }

    static func snapshot(_ root: URL) throws -> [String: Data] {
        var out: [String: Data] = [:]
        guard let walker = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.isRegularFileKey]) else { return out }
        for case let url as URL in walker where (try url.resourceValues(forKeys: [.isRegularFileKey])).isRegularFile == true {
            out[relative(url, to: root)] = try Data(contentsOf: url)
        }
        return out
    }

    static func importNeverOverwrites(fgo: URL) throws {
        let tmp = try scratch("fga-no-overwrite")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let workspace = tmp.appendingPathComponent("workspace", isDirectory: true)
        let dirRoot = workspace.appendingPathComponent(".local/fga", isDirectory: true)
        let store = FgaStore(dirRoot: dirRoot)
        var existing = FgaBattleConfig()
        existing.name = "既存の周回"
        existing.server = .jp
        existing.skillCommand = "a,#,4"
        existing.macBinding = FgaMacBinding(baseYamlPath: nil, partyKey: "fixture", apCost: nil)
        try store.saveConfig(existing)
        var prefs = store.loadPrefs()
        var jp = prefs.serverPrefs(for: .jp)
        jp.selectedAutoSkillConfig = existing.id
        prefs.setServerPrefs(jp, for: .jp)
        prefs.activePanelJobs = ["panel_jobs/fp-0000.yaml"]
        try store.savePrefs(prefs)
        // An unfinished run of the existing config: its generated YAML and the ledger.
        guard case let .ready(runYaml, _, _) = try FgaYamlCompiler.compileBattleYAML(
            config: existing, prefs: prefs, serverPrefs: jp, dirRoot: dirRoot, workspaceRoot: workspace, fgoBinary: fgo
        ) else { throw CocoaError(.fileWriteUnknown) }
        let ledger = workspace.appendingPathComponent(".local/runs.sqlite3")
        try Data("run 7 of \(runYaml.lastPathComponent) unfinished".utf8).write(to: ledger)
        let before = try snapshot(workspace)

        // Same ID and name (the Mac's own JSON), same name from Android, and the
        // same config with a changed command, which hashes differently.
        var changed = existing
        changed.skillCommand = "b,#,5"
        let sameId = tmp.appendingPathComponent("same-id.json")
        try JSONEncoder().encode(existing).write(to: sameId)
        let changedFile = tmp.appendingPathComponent("changed.json")
        try JSONEncoder().encode(changed).write(to: changedFile)
        let sameName = tmp.appendingPathComponent("same-name.fga")
        try JSONSerialization.data(withJSONObject: ["autoskill_name": "既存の周回", "autoskill_cmd": "c,#,6"]).write(to: sameName)

        let preview = FgaConfigTransfer.preview(urls: [sameId, sameName, changedFile], store: store, workspaceRoot: workspace)
        try expect(try snapshot(workspace) == before, "a preview must not write anything")
        try expect(preview.candidates.count == 3 && preview.candidates.allSatisfy { $0.config.id != existing.id },
                   "imports must get new IDs")
        try expect(preview.candidates[0].notes.contains { $0.key == "id" && $0.status == .conflict }
                   && preview.candidates[2].notes.contains { $0.key == "id" && $0.status == .conflict },
                   "an ID clash must be listed")
        try expect(preview.candidates.allSatisfy { $0.notes.contains { $0.key == "name" && $0.status == .conflict } },
                   "a name clash must be listed")

        // Cancelling is dropping the preview.
        _ = preview
        try expect(try snapshot(workspace) == before, "cancelling must leave everything as it was")

        let added = try FgaConfigTransfer.commit(preview, store: store)
        let after = try snapshot(workspace)
        let newFiles = Set(added.map { "/.local/fga/battle_configs/\($0.id).json" })
        for (path, data) in before where path != "/.local/fga/prefs.json" {
            try expect(after[path] == data, "\(path) must not change")
        }
        try expect(Set(after.keys).subtracting(before.keys) == newFiles, "only the new configs may be added")
        let reloaded = store.loadPrefs()
        var expected = prefs
        expected.battleConfigList += added.map(\.id)
        try expect(reloaded == expected, "prefs may only gain the new IDs at the end")
        try expect(reloaded.serverPrefs(for: .jp).selectedAutoSkillConfig == existing.id, "the selected config must stay")
        try expect(store.loadConfig(id: existing.id) == existing, "the existing config must stay")

        // The changed copy compiles to its own file; the existing run's YAML stays.
        guard let copy = store.loadConfig(id: added[2].id),
              case let .ready(copyYaml, _, _) = try FgaYamlCompiler.compileBattleYAML(
                config: copy, prefs: reloaded, serverPrefs: jp, dirRoot: dirRoot, workspaceRoot: workspace, fgoBinary: fgo),
              case let .ready(againYaml, _, _) = try FgaYamlCompiler.compileBattleYAML(
                config: existing, prefs: reloaded, serverPrefs: jp, dirRoot: dirRoot, workspaceRoot: workspace, fgoBinary: fgo)
        else { throw CocoaError(.fileWriteUnknown) }
        try expect(copyYaml.lastPathComponent.hasPrefix(copy.id) && copyYaml != runYaml, "the copy must not share the run's YAML")
        try expect(againYaml == runYaml, "the existing config must keep its generated YAML")
        try expect(try Data(contentsOf: runYaml) == before[relative(runYaml, to: workspace)]
                   && Data(contentsOf: ledger) == before["/.local/runs.sqlite3"], "the run's YAML and the ledger must not change")

        // An unreadable prefs.json stops the import instead of being reset.
        let prefsURL = dirRoot.appendingPathComponent("prefs.json")
        try Data("{not json".utf8).write(to: prefsURL)
        let guarded = try snapshot(workspace)
        do {
            _ = try FgaConfigTransfer.commit(preview, store: store)
            try expect(false, "an unreadable prefs.json must stop the import")
        } catch let error as NSError where error.domain == "FgaStore" {}
        try expect(try snapshot(workspace) == guarded, "a stopped import must not write anything")
    }

    // MARK: - Acceptance 3: a selectable server is not a supported one

    static func serverReadiness(fgo: URL) throws {
        let root = URL(fileURLWithPath: "/workspace")
        let mash = Set(FgaServerReadiness.battleTemplates.map {
            "/workspace/.local/upstream/mash/src-tauri/resources/servers/jp/templates/\($0)"
        })
        let jp = FgaServerReadiness.check(.jp, workspaceRoot: root) { mash.contains($0) }
        try expect(jp.level == .reference && jp.canStart && jp.missingTemplates.isEmpty && jp.badge == "基準", "JP: \(jp)")

        let en = FgaServerReadiness.check(.en, workspaceRoot: root) { _ in false }
        try expect(!en.canStart && en.missingTemplates.count == 16 && en.badge == "手本不足"
                   && en.requiredChecks.contains { $0.contains("16種類の手本を登録") } && en.summary.contains("始められません"),
                   "EN without templates must not count as supported: \(en)")
        try expect(en.lines.contains { $0.contains(".local/servers/en/templates") }, "EN must show where the templates go")
        let registered = Set(FgaServerReadiness.battleTemplates.map {
            "/workspace/.local/servers/kr/templates/server-kr-" + ($0.split(separator: "/").last.map(String.init) ?? $0)
        })
        let kr = FgaServerReadiness.check(.kr, workspaceRoot: root) { registered.contains($0) }
        try expect(kr.canStart && kr.level == .untested && kr.badge == "未検証" && !kr.requiredChecks.isEmpty,
                   "KR with templates still needs checks: \(kr)")
        let cn = FgaServerReadiness.check(.cn, workspaceRoot: root) { _ in true }
        try expect(cn.level == .partial && cn.verified.count == 2 && cn.badge == "一部検証", "CN: \(cn)")

        // The list matches docs/epic2/servers.md.
        let doc = try String(contentsOf: repoRoot.appendingPathComponent("docs/epic2/servers.md"), encoding: .utf8)
        let block = doc.components(separatedBy: "```text\n")[1].components(separatedBy: "```")[0]
        let documented = block.split(separator: "\n").map(String.init)
        try expect(documented == FgaServerReadiness.battleTemplates.map { $0.split(separator: "/").last.map(String.init) ?? $0 },
                   "the template list must match servers.md: \(documented)")
        // On a prepared checkout, Taiwan lacks exactly the three documented templates.
        let pinned = repoRoot.appendingPathComponent(".local/upstream/mash/src-tauri/resources/servers/jp/templates")
        if FileManager.default.fileExists(atPath: pinned.path) {
            let tw = FgaServerReadiness.check(.tw, workspaceRoot: repoRoot)
            try expect(tw.missingTemplates == ["battle-result/text_battle_result_equip_level_up.png",
                                               "battle-result/text_battle_result_loot_event.png",
                                               "battle-result/text_battle_result_bond_level_up.png"] && tw.canStart,
                       "TW: \(tw.missingTemplates)")
            try expect(FgaServerReadiness.check(.jp, workspaceRoot: repoRoot).missingTemplates.isEmpty, "JP Mash templates")
        }

        // The import report shows it.
        let tmp = try scratch("fga-servers")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let store = FgaStore(dirRoot: tmp.appendingPathComponent("fga"))
        let preview = FgaConfigTransfer.preview(urls: [fixtures.appendingPathComponent("kr.fga")], store: store, workspaceRoot: tmp)
        try expect(preview.candidates[0].sections.contains { $0.title.contains("KR") && $0.title.contains("始められません")
                       && $0.lines.contains { $0.contains("不足している手本（16件") } },
                   "the import must show the missing templates: \(preview.candidates[0].sections.map(\.title))")

        // The English server reaches Rust with its real code.
        var english = try store.decodeImportData(Data(contentsOf: fixtures.appendingPathComponent("en-bfgo.fga")))[0].config
        english.macBinding = FgaMacBinding(baseYamlPath: nil, partyKey: "fixture", apCost: nil)
        english.skillCommand = "a,#,4"
        english.cardPriority = "B, A, Q"
        let result = try FgaYamlCompiler.compileBattleYAML(
            config: english, prefs: FgaPrefs(), serverPrefs: FgaServerPrefs(),
            dirRoot: tmp.appendingPathComponent("fga"), workspaceRoot: tmp, fgoBinary: fgo)
        guard case let .ready(_, yaml, _) = result else {
            try expect(false, "an English config must pass fgo check: \(result)")
            return
        }
        try expect(yaml.contains("\nserver: en\n"), "the English YAML must say server: en")
    }

    // MARK: - Acceptance 1: old YAML through generation

    static func runFgo(_ fgo: URL, _ args: [String]) throws -> String {
        let process = Process()
        let pipe = Pipe()
        process.executableURL = fgo
        process.arguments = args
        process.standardOutput = pipe
        process.standardError = pipe
        try process.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let text = String(decoding: data, as: UTF8.self)
        try expect(process.terminationStatus == 0, "fgo \(args.joined(separator: " ")) failed: \(text)")
        return text
    }

    static func legacyYamlRoundTrip(fgo: URL) throws {
        let tmp = try scratch("fga-legacy-roundtrip")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let workspace = tmp.appendingPathComponent("workspace", isDirectory: true)
        let dirRoot = workspace.appendingPathComponent(".local/fga", isDirectory: true)
        try FileManager.default.createDirectory(at: workspace, withIntermediateDirectories: true)
        let store = FgaStore(dirRoot: dirRoot)
        let outDir = ProcessInfo.processInfo.environment["FGA_TEST_LEGACY_ROUNDTRIP_DIR"].map { URL(fileURLWithPath: $0) }
        for name in ["legacy-quest", "legacy-inherit", "legacy-anchors"] {
            let source = tmp.appendingPathComponent("\(name).yaml")
            try FileManager.default.copyItem(at: fixtures.appendingPathComponent("\(name).yaml"), to: source)
            let preview = FgaConfigTransfer.preview(urls: [source], store: store, workspaceRoot: workspace)
            guard let added = try FgaConfigTransfer.commit(preview, store: store).first,
                  let saved = store.loadConfig(id: added.id) else { throw CocoaError(.fileReadCorruptFile) }
            // The budget goes in through the start dialog, as the report says.
            let start = (preview.candidates[0].budget ?? FgaLegacyBudget()).startSettings(from: FgaServerPrefs())
            try expect(start.unmatched.isEmpty, "\(name): the start dialog must carry the budget: \(start.unmatched)")
            let result = try FgaYamlCompiler.compileBattleYAML(
                config: saved, prefs: FgaPrefs(), serverPrefs: start.prefs,
                dirRoot: dirRoot, workspaceRoot: workspace, fgoBinary: fgo)
            guard case let .ready(yamlURL, yaml, _) = result else {
                try expect(false, "\(name) must compile: \(result)")
                return
            }
            try expect(try runFgo(fgo, ["notes", yamlURL.path]) == runFgo(fgo, ["notes", source.path]),
                       "\(name): Rust must read the same notes")
            if let outDir = outDir {
                try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)
                try yaml.write(to: outDir.appendingPathComponent("\(name).yaml"), atomically: true, encoding: .utf8)
            }
        }
    }

    /// docs/epic2/config-transfer.md lists exactly the keys the store reads.
    static func docsListEveryKey() throws {
        let doc = try String(contentsOf: repoRoot.appendingPathComponent("docs/epic2/config-transfer.md"), encoding: .utf8)
        let section = doc.components(separatedBy: "## Android FGA のキー")[1].components(separatedBy: "\n## ")[0]
        let keys = section.split(separator: "\n").compactMap { line -> String? in
            guard line.hasPrefix("| `") else { return nil }
            return line.dropFirst(3).split(separator: "`").first.map(String.init)
        }
        try expect(keys == FgaStore.androidKeys.map(\.key), "config-transfer.md must list the Android keys in order: \(keys)")
    }

    // MARK: - The YAML reader never changes a value silently

    static func yamlReaderReportsWhatItCannotRead() throws {
        let tmp = try scratch("fga-yaml-reader")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let store = FgaStore(dirRoot: tmp.appendingPathComponent("fga"))
        func load(_ text: String) -> FgaDecodedConfig {
            store.decodeLegacyQuestYAML(text, path: tmp.appendingPathComponent("q.yaml").path, fallbackName: "q")
        }
        func issues(_ decoded: FgaDecodedConfig) -> [String] {
            decoded.notes.filter { $0.key == "yaml" }.map(\.detail)
        }
        func inheritsTurns(_ decoded: FgaDecodedConfig) -> Bool {
            decoded.config.skillCommand.isEmpty && decoded.notes.contains { $0.key == "turns" && $0.status == .inherited }
        }

        // Anchors and aliases resolve, in block and flow form.
        let block = try store.importLegacyQuestYAMLWithNotes(at: fixtures.appendingPathComponent("legacy-anchors.yaml"))
        try expect(block.config.skillCommand == "a4,#,a4,#,5" && issues(block).isEmpty,
                   "block anchors: \(block.config.skillCommand) \(issues(block))")
        try expect(block.config.notes == "宝具: 宝具!\ttab", "escapes: \(block.config.notes.debugDescription)")
        let flow = load("""
        quest: フローのアンカー
        turns: [{wave: 1, actions: &a [{skill: {servant: 1, slot: 1}}, {np: 1}]}, {wave: 2, actions: *a}, {wave: 3, actions: [{np: 2}]}]
        """)
        try expect(flow.config.skillCommand == "a4,#,a4,#,5" && issues(flow).isEmpty, "flow anchors: \(flow.config.skillCommand)")
        let lancer = try store.importLegacyQuestYAMLWithNotes(at: repoRoot.appendingPathComponent("examples/lancer-vi.yaml"))
        try expect(issues(lancer).isEmpty && inheritsTurns(lancer)
                   && lancer.notes.contains { $0.key == "turns" && $0.detail.contains("if_enemies_remain") },
                   "lancer-vi turns must stay in the YAML: \(lancer.notes.filter { $0.key == "turns" || $0.key == "yaml" })")
        try expect(lancer.notes.contains { $0.key == "support.routes" && $0.status == .notImported }
                   && lancer.notes.contains { $0.key == "support.grand" && $0.status == .notImported },
                   "lancer-vi support conditions must be listed")

        // Actions that are not a list keep the YAML's turns.
        let scalarActions = load("quest: q\nturns:\n  - wave: 1\n    actions: abc\n")
        try expect(inheritsTurns(scalarActions) && scalarActions.notes.contains { $0.key == "turns" && $0.detail.contains("actions") },
                   "scalar actions must not become an empty turn: \(scalarActions.config.skillCommand)")

        // Constructs the reader does not handle are listed, and the turns stay in the YAML.
        let turns = "turns:\n  - wave: 1\n    actions:\n      - np: 1\n"
        let cases: [(String, String)] = [
            ("quest: !!str タグ\n" + turns, "タグ"),
            ("base: &b {mode: first}\nsupport:\n  <<: *b\n" + turns, "マージキー"),
            ("quest: q\n" + turns + "---\nquest: 2つ目\n", "2つ目以降の文書"),
            ("quest: q\nsupport:\n\tmode: first\n" + turns, "タブ"),
            ("quest: q\ncard_priority: [Arts, Buster\nsupport:\n  mode: first\n" + turns, "括弧が閉じていない"),
            ("quest: q\nnotes: \"a\\qb\"\n" + turns, "\\q"),
            ("quest: q\nnotes: \"a\n  b\"\n" + turns, "引用符"),
            ("quest: q\nnotes: >\n  a\n    b\n  c\n" + turns, "折り返し"),
            ("quest: q\nturns: *missing\n", "参照先がない")
        ]
        for (text, word) in cases {
            let decoded = load(text)
            try expect(issues(decoded).contains { $0.contains(word) }, "\(word) must be listed: \(issues(decoded))")
            try expect(inheritsTurns(decoded), "\(word): turns must stay in the YAML, got \(decoded.config.skillCommand)")
        }
        let unclosed = load("quest: q\ncard_priority: [Arts, Buster\nsupport:\n  mode: first\n" + turns)
        try expect(unclosed.notes.contains { $0.key == "support" && $0.status == .notImported },
                   "keys after an unread place must be listed: \(unclosed.notes.map(\.key))")
        let notMapping = load("quest: q\nsupport: first\n" + turns)
        try expect(notMapping.notes.contains { $0.key == "support" && $0.status == .unconvertible }, "support must be a mapping")

        // Deep nesting is refused instead of crashing, also when a base YAML is checked.
        let deep = "card_priority: " + String(repeating: "[", count: 200_000) + String(repeating: "]", count: 200_000) + "\n" + turns
        let refused = load(deep)
        try expect(issues(refused).contains { $0.contains("入れ子が深すぎる") }, "deep nesting: \(issues(refused))")
        let base = tmp.appendingPathComponent("deep.yaml")
        try deep.write(to: base, atomically: true, encoding: .utf8)
        var config = FgaBattleConfig()
        config.macBinding = FgaMacBinding(baseYamlPath: base.path, partyKey: nil, apCost: nil)
        try expect(FgaBindingCheck.notes(for: config, workspaceRoot: tmp).contains { $0.key == "party" },
                   "a deep base YAML must still be checked")
    }

    /// Files the Mac wrote before parties counted from 0 are flagged.
    static func olderMacExportsAreFlagged() throws {
        let tmp = try scratch("fga-older-mac")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let store = FgaStore(dirRoot: tmp.appendingPathComponent("fga"))
        let older = try store.decodeImportData(JSONSerialization.data(withJSONObject: [
            "autoskill_name": "以前の Mac", "shuffle_cards": "NoMatching", "autoskill_party": "3"
        ]))[0]
        try expect(older.notes.contains { $0.status == .caution && $0.detail.contains("NoMatching") }, "an older Mac value must be flagged")
        let array = try JSONSerialization.data(withJSONObject: [["autoskill_name": "A"], ["autoskill_name": "B"]])
        try expect(try store.decodeImportData(array).allSatisfy { $0.notes.contains { $0.status == .caution } },
                   "an unmarked array must be flagged")
        let current = try store.decodeImportData(store.exportAndroidFgaJSON([FgaBattleConfig(name: "A"), FgaBattleConfig(name: "B")]))
        try expect(current.allSatisfy { !$0.notes.contains { $0.status == .caution } && $0.config.androidExtras == nil },
                   "the current array export must not be flagged or keep its marker")
        let android = try store.decodeImportData(Data(contentsOf: fixtures.appendingPathComponent("jp.fga")))[0]
        try expect(!android.notes.contains { $0.status == .caution }, "an Android file is not flagged")
    }
}
