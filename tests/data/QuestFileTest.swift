import Foundation
import SwiftUI

@main
enum QuestFileTest {
    static func main() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let fm = FileManager.default
        try fm.createDirectory(at: dir.appendingPathComponent("target/debug"), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        try fm.createSymbolicLink(at: dir.appendingPathComponent("target/debug/fgo"),
                                  withDestinationURL: URL(fileURLWithPath: CommandLine.arguments[1]))
        let dest = dir.appendingPathComponent("copy.yaml")
        let text = try String(contentsOfFile: "examples/lancer-vi.yaml", encoding: .utf8)
        if CommandLine.arguments.dropFirst(2).first == "--turns-only" {
            try turns(root: dir, anchored: text)
            return
        }
        if CommandLine.arguments.dropFirst(2).first == "--recording-only" {
            try recording(root: dir, existing: text)
            return
        }
        if CommandLine.arguments.dropFirst(2).first == "--similarity-only" {
            try similarity(root: dir, existing: text)
            return
        }
        if CommandLine.arguments.dropFirst(2).first == "--apples-only" {
            try apples(root: dir)
            try rememberedApples(root: dir)
            return
        }
        if CommandLine.arguments.dropFirst(2).first == "--quartz-only" {
            try quartz(root: dir)
            return
        }
        try QuestFile.saveCopy(text, to: dest, root: dir)
        let copy = try String(contentsOf: dest, encoding: .utf8)
        precondition(copy.utf8.elementsEqual(text.utf8))
        print(try QuestFile.validate(copy, root: dir))
        do {
            try QuestFile.saveCopy(copy + "\n", to: dest, root: dir)
            fatalError("overwrote existing file")
        } catch {}
        let bad = dir.appendingPathComponent("invalid.yaml")
        do {
            try QuestFile.saveCopy("version: 2", to: bad, root: dir)
            fatalError("saved invalid settings")
        } catch {}
        precondition(!fm.fileExists(atPath: bad.path))
        let diagnostic = try QuestFile.addingDiagnostics(to: text, root: dir)
        precondition(diagnostic.hasPrefix(text) && diagnostic.hasSuffix("diagnostic_frames: 20\n"))
        do {
            _ = try QuestFile.addingDiagnostics(to: diagnostic, root: dir)
            fatalError("Added a second diagnostics setting")
        } catch {}
        let emptyNotes = try QuestFile.notes(text, root: dir)
        precondition(emptyNotes.isEmpty)
        let scaffold = try QuestFile.addingNotes(to: text, root: dir)
        let noted = scaffold + "  初回: 確認 \"A\"\n\n  # 次の手順を保存\n"
        let note = "初回: 確認 \"A\"\n\n# 次の手順を保存"
        let output = dir.appendingPathComponent("notes.yaml")
        try QuestFile.saveCopy(noted, to: output, root: dir)
        let edited = try String(contentsOf: output, encoding: .utf8)
        let readback = try QuestFile.notes(edited, root: dir)
        precondition(edited == noted && readback == note)
        do {
            _ = try QuestFile.addingNotes(to: edited, root: dir)
            fatalError("Added a second notes field")
        } catch {}
        let retained = try String(contentsOf: dest, encoding: .utf8)
        precondition(retained == text)
        try servers(root: dir, existing: retained)
        try similarity(root: dir, existing: retained)
        try recording(root: dir, existing: retained)
        try turns(root: dir, anchored: retained)
        try apples(root: dir)
        try rememberedApples(root: dir)
        try quartz(root: dir)
    }

    private static func quartz(root: URL) throws {
        let suite = "fgo.quartz.test." + UUID().uuidString
        guard let defaults = UserDefaults(suiteName: suite) else { fatalError("Isolated defaults unavailable") }
        defer { defaults.removePersistentDomain(forName: suite) }
        let quartzPreferences = QuestQuartzPreferences(defaults: defaults)
        let apples = QuestApplePreferences(defaults: defaults)
        let quartz = QuestAppleBudget(apple: .quartz, limit: 3)
        let silver = QuestAppleBudget(apple: .silver, limit: 5)
        let gold = QuestAppleBudget(apple: .gold, limit: 8)
        let base = QuestFile.newDraft(server: .jp) + "mirrored: true\nap_cost: 40\n"
        precondition(!quartzPreferences.visible(for: .jp) && quartzPreferences.rememberedLimit(for: .jp) == nil)
        precondition(!QuestApple.apples.contains(.quartz))
        quartzPreferences.setVisible(true, for: .jp)
        precondition(quartzPreferences.visible(for: .jp) && !quartzPreferences.visible(for: .cn))
        let ordinary = try QuestFile.settingAppleBudgets([silver], in: base, root: root)
        precondition(!ordinary.contains("quartz"))
        let scoped = ordinary + "allow_quartz: false # 許可の注記\n"
        let draft = try QuestFile.settingAppleBudgets([quartz, silver, gold], in: scoped, root: root)
        precondition(draft.contains("allow_quartz: true # 許可の注記"))
        precondition(draft.contains("{ type: quartz, limit: 3 }"))
        let parsed = try QuestFile.appleBudgets(draft, root: root)
        precondition(parsed == [quartz, silver, gold])
        let prioritizing = QuestEditor.AppleInput.prioritizing(.gold, in: parsed.map(QuestEditor.AppleInput.init))
        precondition(prioritizing?.map(\.id) == [.quartz, .gold, .silver])
        let disabled = try QuestFile.settingAppleBudgets([silver], in: draft, root: root)
        precondition(disabled == scoped)
        let appended = try QuestFile.settingAppleBudgets([quartz], in: base, root: root)
        precondition(appended.hasSuffix("allow_quartz: true\n"))
        var count = quartz
        count.limit = 1
        let updated = try QuestFile.settingAppleBudgets([count], in: appended, root: root)
        precondition(updated == appended.replacingOccurrences(of: "limit: 3", with: "limit: 1"))
        for invalid in [base.replacingOccurrences(of: "mirrored: true", with: "mirrored: false"),
                         base.replacingOccurrences(of: "confirm_departure: true", with: "confirm_departure: false"),
                         base + "'allow_quartz': false\n",
                         base + "notes: |-\n  allow_quartz: false\n'allow_quartz': false\n"] {
            do {
                _ = try QuestFile.settingAppleBudgets([quartz], in: invalid, root: root)
                fatalError("Invalid or ambiguous quartz opt-in was accepted")
            } catch {}
        }
        for forbidden in [QuestAppleBudget(apple: .quartz, limit: 0), QuestAppleBudget(apple: .quartz, limit: 1, batchMax: 1)] {
            do {
                _ = try QuestFile.settingAppleBudgets([forbidden], in: base, root: root)
                fatalError("Invalid quartz allowance was accepted")
            } catch {}
        }
        let file = root.appendingPathComponent("quartz-allowance.yaml")
        try QuestFile.saveCopy(draft, to: file, root: root, applePreferences: apples, quartzPreferences: quartzPreferences)
        precondition(quartzPreferences.rememberedLimit(for: .jp) == 3 && quartzPreferences.rememberedLimit(for: .cn) == nil)
        precondition(apples.remembered(for: .jp) == .silver)
        let unconfigured = try QuestFile.settingAppleBudgets([gold], in: base, root: root)
        precondition(!unconfigured.contains("quartz"))
        do {
            try QuestFile.saveCopy(updated, to: file, root: root, quartzPreferences: quartzPreferences)
            fatalError("Existing profile was overwritten")
        } catch {}
        precondition(quartzPreferences.rememberedLimit(for: .jp) == 3)
        print("Quartz opt-in preserves order and comments, requires its own permission and limit, and remembers an inert per-server hint")
    }

    private static func turns(root: URL, anchored: String) throws {
        let original = QuestFile.newDraft(server: .jp)
        let prefix = String(original[..<original.range(of: "turns:")!.lowerBound]) + "mirrored: true\n"
        let section = """
        turns: # 履歴の注記
          - wave: 1 # 初手
            actions:
              - enemy_target: 2
            rearrange_cards: true
          # 次の手順
          - wave: 1
            actions: [{np: 1}]
          - wave: 2
            actions: []
            if_enemies_remain: {max_turns: 1}
        notes: |-
          ここは維持する
        """ + "\n"
        let markdown = (prefix + section).replacingOccurrences(of: "\n", with: "\r\n")
        let parsed = try QuestTurnHistory.open(markdown, root: root)
        let originalTitles = ["Wave 1 · ターン 1", "Wave 1 · ターン 2", "Wave 2 · ターン 1"]
        precondition(parsed.turns.map(\.title) == originalTitles)
        var draft = QuestTurnDraft(parsed)

        try draft.apply(.insert, root: root)
        precondition(draft.history.turns.map(\.wave) == [1, 1, 1, 2] && draft.selected == 0)
        precondition(draft.history.body(at: 0) == "    actions: []\r\n")
        precondition(draft.history.body(at: 1) == parsed.body(at: 0))
        draft.undo()
        precondition(draft.history.yaml.utf8.elementsEqual(markdown.utf8))

        try draft.apply(.duplicate, root: root)
        precondition(draft.history.body(at: 0) == parsed.body(at: 0)
                     && draft.history.body(at: 1) == parsed.body(at: 0))
        precondition(draft.history.yaml.components(separatedBy: "# 次の手順").count == 2)
        try draft.apply(.delete, root: root)
        precondition(draft.history.yaml.utf8.elementsEqual(markdown.utf8))
        draft.undo()
        draft.undo()
        precondition(!draft.canUndo && draft.selected == 0)

        draft.select(1)
        let body = draft.history.body(at: 1) + "    brave_chain: with_np\r\n"
        try draft.apply(.replace(wave: 1, body: body), root: root)
        precondition(draft.history.body(at: 1) == body)
        precondition(draft.history.yaml.contains("notes: |-\r\n  ここは維持する\r\n"))
        let edited = draft.history.yaml
        for change: QuestTurnHistory.Edit in [
            .replace(wave: 3, body: body),
            .replace(wave: 1, body: "actions: []\r\n"),
            .replace(wave: 1, body: "    actions: &reuse []\r\n"),
        ] {
            do {
                try draft.apply(change, root: root)
                fatalError("Accepted movement outside the selected turn or an invalid Wave sequence")
            } catch {}
            precondition(draft.history.yaml.utf8.elementsEqual(edited.utf8))
        }
        draft.undo()
        precondition(draft.history.yaml.utf8.elementsEqual(markdown.utf8) && draft.selected == 1)

        draft.select(2)
        do {
            try draft.apply(.duplicate, root: root)
            fatalError("Copied a follow-up into two turns of the same Wave")
        } catch {}
        try draft.apply(.duplicateAsWave, root: root)
        precondition(draft.history.turns.map(\.wave) == [1, 1, 2, 3])
        precondition(draft.history.body(at: 3) == parsed.body(at: 2))
        draft.undo()
        try draft.apply(.appendWave, root: root)
        precondition(draft.selected == 3 && draft.history.turns[3].wave == 3)
        let savedFile = root.appendingPathComponent("structured-turns.yaml")
        try QuestFile.saveCopy(draft.history.yaml, to: savedFile, root: root)
        let saved = try String(contentsOf: savedFile, encoding: .utf8)
        let reopened = try QuestTurnHistory.open(saved, root: root)
        precondition(reopened.turns.map(\.wave) == [1, 1, 2, 3] && reopened.body(at: 2) == parsed.body(at: 2))

        let imported = try QuestFile.importTurns("t2a3n14,0,#,x236", root: root)
        let indentationless = try QuestTurnHistory.open(prefix + imported, root: root)
        precondition(indentationless.turns.map(\.title) == originalTitles)
        var normal = QuestTurnDraft(indentationless)
        try normal.apply(.insert, root: root)
        precondition(normal.history.yaml.contains("turns:\n- wave: 1\n  actions: []\n- wave: 1\n"))

        let dependencies = try QuestTurnHistory.open(anchored, root: root)
        var guarded = QuestTurnDraft(dependencies)
        precondition(dependencies.turns.first?.hasAnchor == true)
        for change: QuestTurnHistory.Edit in [.duplicate, .duplicateAsWave, .replace(wave: 1, body: "    actions: []\n")] {
            do {
                try guarded.apply(change, root: root)
                fatalError("An edit modified shared anchor definitions")
            } catch QuestTurnHistory.Failure.anchor {}
        }
        try guarded.apply(.insert, root: root)
        precondition(guarded.history.yaml.contains("actions: &melu") && guarded.history.yaml.contains("actions: *melu"))
        guarded.undo()
        precondition(guarded.history.yaml.utf8.elementsEqual(anchored.utf8))

        let flow = prefix + "turns: [{wave: 1, actions: []}]\n"
        let lookalike = flow.replacingOccurrences(of: "quest: クエスト名",
                                                  with: "quest: \"item\nturns:\n- wave: 1\n  actions: []\nend\"")
        for unsupported in [flow, lookalike] {
            _ = try QuestFile.validate(unsupported, root: root)
            do {
                _ = try QuestTurnHistory.open(unsupported, root: root)
                fatalError("A lookalike block or a flow sequence was editable")
            } catch QuestTurnHistory.Failure.layout {}
        }
        print("Turn history preserves YAML, supports undo and both block layouts, and rejects alias and Wave errors")
    }

    private static func rememberedApples(root: URL) throws {
        let suite = "fgo.remembered-apple.test." + UUID().uuidString
        guard let defaults = UserDefaults(suiteName: suite) else { fatalError("Isolated defaults unavailable") }
        defer { defaults.removePersistentDomain(forName: suite) }
        let preferences = QuestApplePreferences(defaults: defaults)
        let goldOff = QuestAppleBudget(apple: .gold, limit: 0)
        let gold = QuestAppleBudget(apple: .gold, limit: 6)
        let silver = QuestAppleBudget(apple: .silver, limit: 9, batchMax: 2)
        let bronze = QuestAppleBudget(apple: .bronze, limit: 18, batchMax: 3)
        func draft(_ server: QuestServer, _ budgets: [QuestAppleBudget]) throws -> String {
            let base = QuestFile.newDraft(server: server) + "mirrored: true\nap_cost: 40\n"
            return try QuestFile.settingAppleBudgets(budgets, in: base, root: root)
        }
        func save(_ yaml: String, name: String) throws {
            let file = root.appendingPathComponent(name + ".yaml")
            try QuestFile.saveCopy(yaml, to: file, root: root, applePreferences: preferences)
            let saved = try String(contentsOf: file, encoding: .utf8)
            precondition(saved == yaml)
        }
        func remembered(_ yaml: String) -> QuestApple? {
            QuestFile.rememberedApple(in: yaml, root: root, preferences: preferences)
        }

        let jp = try draft(.jp, [goldOff, silver, bronze])
        let cn = try draft(.cn, [bronze, silver]).replacingOccurrences(of: "server: cn", with: "server: 'cn' # 地域")
        let alternate = try draft(.jp, [bronze, silver])
        precondition(remembered(jp) == nil && remembered(cn) == nil)
        try save(jp, name: "remembered-jp")
        try save(cn, name: "remembered-cn")
        precondition(remembered(jp) == .silver && remembered(cn) == .bronze)
        precondition(remembered(alternate) == .silver)
        precondition(preferences.remembered(for: .tw) == nil)
        precondition((defaults.persistentDomain(forName: suite) as? [String: String]) == [
            "monitor.rememberedApple.jp": "silver", "monitor.rememberedApple.cn": "bronze",
        ])

        for (text, name) in [(alternate, "remembered-jp"),
                             (alternate.replacingOccurrences(of: "server: jp", with: "server: invalid"), "invalid-server")] {
            do {
                try save(text, name: name)
                fatalError("Saved a duplicate destination or invalid YAML")
            } catch {}
            precondition(preferences.remembered(for: .jp) == .silver)
        }

        try save(draft(.jp, [goldOff]), name: "remembered-disabled")
        try save(draft(.jp, []), name: "remembered-no-apples")
        precondition(remembered(jp) == .silver)
        let quotedKey = try draft(.tw, [silver]).replacingOccurrences(of: "server: tw", with: "\"server\": tw")
        try save(quotedKey, name: "remembered-quoted-key")
        precondition(remembered(quotedKey) == nil && remembered(jp) == .silver)
        let unresolved = quotedKey
            .replacingOccurrences(of: "quest: クエスト名", with: "quest: \"start\nserver: cn\nend\"")
        try save(unresolved, name: "remembered-unresolved")
        precondition(remembered(unresolved) == nil && remembered(cn) == .bronze)
        let anchored = alternate.replacingOccurrences(of: "apples: [", with: "apples: &budget [")
        try save(anchored, name: "remembered-anchored-budget")
        precondition(remembered(jp) == .silver)
        let implicitJP = try draft(.jp, [gold, silver]).replacingOccurrences(of: "server: jp\n", with: "")
        try save(implicitJP, name: "remembered-implicit-jp")
        precondition(remembered(implicitJP) == .gold && remembered(cn) == .bronze)

        let inputs = [goldOff, bronze, silver].map(QuestEditor.AppleInput.init)
        let reorder = QuestEditor.AppleInput.prioritizing
        precondition(reorder(.gold, inputs) == nil && reorder(.blue, inputs) == nil)
        guard let moved = reorder(.silver, inputs) else { fatalError("Did not move the enabled fruit") }
        precondition(moved == [inputs[2], inputs[0], inputs[1]])
        precondition(reorder(.silver, moved) == nil)
        precondition(remembered(jp) == .gold && remembered(cn) == .bronze)
        print("Apple preference follows a successful save and reorders only enabled rows by request")
    }

    private static func apples(root: URL) throws {
        let base = QuestFile.newDraft(server: .jp) + "mirrored: true\nap_cost: 40\n"
        let empty = try QuestFile.appleBudgets(base, root: root)
        precondition(empty.isEmpty)
        let unchanged = try QuestFile.settingAppleBudgets([], in: base, root: root)
        precondition(unchanged == base)

        let gold = QuestAppleBudget(apple: .gold, limit: 7)
        let bronze = QuestAppleBudget(apple: .bronze, limit: 18, batchMax: 3)
        let blue = QuestAppleBudget(apple: .blue, limit: 0)
        let silver = QuestAppleBudget(apple: .silver, limit: 9, batchMax: 2)
        let flow = "apples: [{type: gold, limit: 7}, {type: bronze, limit: 18, batch_max: 3}] # 予算\n" + base
        let batch = "batch_refill: true\n" + flow
        let inactive = [QuestAppleBudget(apple: .bronze, limit: 0, batchMax: 3)]
        let disabled = try QuestFile.settingAppleBudgets(inactive, in: batch, root: root)
        let reopened = try QuestFile.appleBudgets(disabled, root: root)
        precondition(reopened == inactive && disabled.contains("batch_refill: true"))
        let removed = try QuestFile.settingAppleBudgets([], in: batch, root: root)
        let afterRemoval = try QuestFile.appleBudgets(removed, root: root)
        precondition(afterRemoval.isEmpty && removed.contains("batch_refill: true"))
        let readFlow = try QuestFile.appleBudgets(flow, root: root)
        precondition(readFlow == [gold, bronze])
        let kept = try QuestFile.settingAppleBudgets(readFlow, in: flow, root: root)
        precondition(kept.utf8.elementsEqual(flow.utf8))
        let planned = [silver, bronze, blue, gold]
        let updated = try QuestFile.settingAppleBudgets(planned, in: flow, root: root)
        let readUpdated = try QuestFile.appleBudgets(updated, root: root)
        precondition(readUpdated == planned && updated.hasSuffix(" # 予算\n" + base))
        let output = root.appendingPathComponent("apple-budget-copy.yaml")
        try QuestFile.saveCopy(updated, to: output, root: root)
        let saved = try String(contentsOf: output, encoding: .utf8)
        precondition(saved == updated)

        let block = """
        apples: # 回復の優先順
          - type: blue # 青銅のメモ
            limit: 0 # 初期予算
          - { type: silver, limit: 9, batch_max: 2 } # 白銀のメモ
          - type: bronze
            limit: 18
            batch_max: 3 # 一括上限のメモ

        """.replacingOccurrences(of: "\n", with: "\r\n") + base.replacingOccurrences(of: "\n", with: "\r\n")
        let readBlock = try QuestFile.appleBudgets(block, root: root)
        precondition(readBlock == [blue, silver, bronze])
        var editedBlue = blue
        editedBlue.limit = 5
        editedBlue.batchMax = 2
        var editedBronze = bronze
        editedBronze.batchMax = nil
        let reordered = [silver, editedBronze, editedBlue, gold]
        let changedBlock = try QuestFile.settingAppleBudgets(reordered, in: block, root: root)
        let readChanged = try QuestFile.appleBudgets(changedBlock, root: root)
        precondition(readChanged == reordered)
        precondition(changedBlock.contains("    limit: 5 # 初期予算\r\n    batch_max: 2"))
        precondition(changedBlock.contains("    # 一括上限のメモ\r\n"))
        precondition(changedBlock.contains(" } # 白銀のメモ\r\n"))
        precondition(changedBlock.hasPrefix("apples: # 回復の優先順\r\n"))
        precondition(changedBlock.hasSuffix(base.replacingOccurrences(of: "\n", with: "\r\n")))

        let cleared = try QuestFile.settingAppleBudgets([], in: "apples:\n  - type: bronze\n    limit: 4\n" + base, root: root)
        let restored = try QuestFile.settingAppleBudgets([bronze], in: cleared, root: root)
        precondition(cleared.hasPrefix("apples: []\n"))
        let restoredBudgets = try QuestFile.appleBudgets(restored, root: root)
        precondition(restoredBudgets == [bronze])

        for complex in [
            "apples: &order [{type: bronze, limit: 4}]\n" + base,
            "\"apples\": [{type: bronze, limit: 4}]\n" + base,
            "apples: [\n  {type: bronze, limit: 4}\n]\n" + base,
            "apples:\n  - {type: bronze, limit: 4}\n  # 使用順のメモ\n  - {type: gold, limit: 7}\n" + base
        ] {
            _ = try QuestFile.validate(complex, root: root)
            do {
                _ = try QuestFile.settingAppleBudgets([gold, bronze], in: complex, root: root)
                fatalError("Reordered an unsupported YAML budget")
            } catch {}
        }
        for invalid in [[bronze, bronze], [QuestAppleBudget(apple: .bronze, limit: 1, batchMax: 0)]] {
            do {
                _ = try QuestFile.settingAppleBudgets(invalid, in: base, root: root)
                fatalError("Accepted an invalid budget")
            } catch {}
        }
        print("Apple budget edits preserve ordering and comments and require explicit additions")
    }

    private static func similarity(root: URL, existing: String) throws {
        let defaults = try QuestFile.similarity(existing, root: root)
        precondition(defaults.isEmpty)
        let unchanged = try QuestFile.settingSimilarity([:], in: existing, root: root)
        precondition(unchanged.utf8.elementsEqual(existing.utf8))
        let requested: [QuestSimilarityField: Int] = [
            .minimum: 1, .mlb: 97, .stageCounter: 96, .npCardType: 99, .npCardDetection: 100
        ]
        let added = try QuestFile.settingSimilarity(requested, in: existing, root: root)
        precondition(added == existing + """
        similarity:
          minimum: 1
          mlb: 97
          stage_counter: 96
          np_card_type: 99
          np_card_detection: 100

        """)
        let readback = try QuestFile.similarity(added, root: root)
        precondition(readback == requested)

        let original = "similarity: # しきい値の説明\r\n"
            + "    minimum: 97 # 通常認識のメモ\r\n"
            + "    # 運用上のメモ\r\n"
            + "    mlb : 98 # 最大解放のメモ\r\n"
            + existing.replacingOccurrences(of: "\n", with: "\r\n")
        let changed = try QuestFile.settingSimilarity([.minimum: 99, .npCardDetection: 100], in: original, root: root)
        let expected = original.replacingOccurrences(of: "minimum: 97", with: "minimum: 99")
            .replacingOccurrences(of: "mlb : 98 # 最大解放のメモ",
                                  with: "# 最大解放のメモ\r\n    np_card_detection: 100")
        precondition(changed.utf8.elementsEqual(expected.utf8))
        let output = root.appendingPathComponent("similarity-copy.yaml")
        try QuestFile.saveCopy(changed, to: output, root: root)
        let saved = try String(contentsOf: output, encoding: .utf8)
        precondition(saved == changed)
        let reset = try QuestFile.settingSimilarity([:], in: changed, root: root)
        let resetValues = try QuestFile.similarity(reset, root: root)
        precondition(resetValues.isEmpty)
        precondition(reset.hasPrefix("# しきい値の説明\r\n    # 通常認識のメモ\r\n    # 運用上のメモ\r\n    # 最大解放のメモ\r\n"))
        precondition(reset.hasSuffix(existing.replacingOccurrences(of: "\n", with: "\r\n")))

        for value in [0, 101] {
            do {
                _ = try QuestFile.settingSimilarity([.minimum: value], in: existing, root: root)
                fatalError("Accepted an out-of-range threshold")
            } catch {}
        }
        for complex in [
            "similarity: {minimum: 96}\n" + existing,
            "\"similarity\": {minimum: 96}\n" + existing,
            "similarity: &strict\n  minimum: 96\n" + existing,
            QuestFile.newDraft(server: .jp).replacingOccurrences(
                of: "quest: クエスト名", with: "quest: \"start\nsimilarity:\n  minimum: 96\nend\""
            )
        ] {
            _ = try QuestFile.validate(complex, root: root)
            do {
                _ = try QuestFile.settingSimilarity([.minimum: 100], in: complex, root: root)
                fatalError("Edited an unsupported YAML shape")
            } catch {}
        }
        print("Similarity fields preserve comments and CRLF, omit empty overrides, and reject unsupported YAML")
    }

    private static func recording(root: URL, existing: String) throws {
        func read(_ text: String, expecting mode: QuestRecordingMode) throws {
            let actual = try QuestFile.recordingMode(text, root: root)
            precondition(actual == mode, "Expected \(mode), got \(actual)")
        }

        try read(existing, expecting: .off)
        let legacy = try QuestFile.settingRecordingMode(.off, in: existing, root: root)
        precondition(legacy.utf8.elementsEqual(existing.utf8))

        let first = try QuestFile.settingRecordingMode(.first, in: existing, root: root)
        precondition(first == existing + "record_screen: true\n")
        try read(first, expecting: .first)
        let latest = try QuestFile.settingRecordingMode(.latest, in: first, root: root)
        precondition(latest == first + "record_window: latest\n")
        try read(latest, expecting: .latest)
        let explicitFirst = try QuestFile.settingRecordingMode(.first, in: latest, root: root)
        precondition(explicitFirst == first + "record_window: first\n")
        try read(explicitFirst, expecting: .first)
        let full = try QuestFile.settingRecordingMode(.fullRun, in: latest, root: root)
        precondition(full == first + "record_scope: run\n")
        try read(full, expecting: .fullRun)
        let battle = try QuestFile.settingRecordingMode(.first, in: full, root: root)
        precondition(battle == first)
        try read(battle, expecting: .first)
        let off = try QuestFile.settingRecordingMode(.off, in: latest, root: root)
        precondition(off == existing + "record_screen: false\n")
        try read(off, expecting: .off)

        let prefix = "# 記録の設定\r\nrecord_window : latest    # 保存範囲  \r\nrecord_screen:  true # 戦闘録画\r\n"
        let original = prefix + existing.replacingOccurrences(of: "\n", with: "\r\n")
        let same = try QuestFile.settingRecordingMode(.latest, in: original, root: root)
        precondition(same.utf8.elementsEqual(original.utf8))
        let reset = try QuestFile.settingRecordingMode(.off, in: original, root: root)
        let expected = original.replacingOccurrences(of: "record_window : latest    # 保存範囲",
                                                      with: "# 保存範囲")
            .replacingOccurrences(of: "record_screen:  true", with: "record_screen:  false")
        precondition(reset.utf8.elementsEqual(expected.utf8))
        try read(reset, expecting: .off)
        let output = root.appendingPathComponent("recording-copy.yaml")
        try QuestFile.saveCopy(reset, to: output, root: root)
        let saved = try String(contentsOf: output, encoding: .utf8)
        precondition(saved.utf8.elementsEqual(expected.utf8))

        for unsupported in [
            "\"record_screen\": true\n" + existing,
            "record_screen: &enabled true\n" + existing,
            "record_screen: true\nrecord_window: \"latest\"\n" + existing,
            "record_screen: true\nrecord_scope: \"run\"\n" + existing,
            QuestFile.newDraft(server: .jp).replacingOccurrences(
                of: "quest: クエスト名", with: "quest: \"start\nrecord_screen: true\nend\""
            ),
        ] {
            _ = try QuestFile.validate(unsupported, root: root)
            do {
                _ = try QuestFile.recordingMode(unsupported, root: root)
                fatalError("Displayed an unsupported recording setting")
            } catch {}
            do {
                _ = try QuestFile.settingRecordingMode(.off, in: unsupported, root: root)
                fatalError("Edited an unsupported recording setting")
            } catch {}
        }
        for invalid in [
            "record_window: latest\n" + existing,
            "record_screen: false\nrecord_window: first\n" + existing,
            "record_screen: true\nrecord_window: others\n" + existing,
            "record_screen: true\nrecord_scope: everywhere\n" + existing,
            "record_scope: run\n" + existing,
            "record_screen: true\nrecord_window: latest\nrecord_scope: run\n" + existing,
            "record_screen: true\nrecord_screen: false\n" + existing,
        ] {
            do {
                _ = try QuestFile.settingRecordingMode(.latest, in: invalid, root: root)
                fatalError("Edited an invalid recording setting")
            } catch {}
        }
        print("Recording modes round-trip through Rust without rewriting comments or unsupported YAML")
    }

    private static func servers(root: URL, existing: String) throws {
        let initial = VisibleQuestServers(rawValue: "")
        precondition(initial.servers == [.jp])
        let suite = "fgo.quest-servers.test." + UUID().uuidString
        guard let defaults = UserDefaults(suiteName: suite) else { fatalError("Isolated defaults unavailable") }
        defer { defaults.removePersistentDomain(forName: suite) }
        let storage = AppStorage(wrappedValue: VisibleQuestServers.initial, VisibleQuestServers.key, store: defaults)
        precondition(storage.wrappedValue.servers == [.jp])
        var visible = VisibleQuestServers(rawValue: "de,cn,cn,jp,unused")
        precondition(visible.servers == [.jp, .cn])
        visible.set(.tw, visible: true)
        visible.set(.jp, visible: false)
        visible.set(.en, visible: true)
        visible.set(.kr, visible: true)
        storage.wrappedValue = visible
        let reopened = AppStorage(wrappedValue: VisibleQuestServers.initial, VisibleQuestServers.key, store: defaults)
        precondition(reopened.wrappedValue.servers == [.cn, .tw, .en, .kr])
        visible.set(.en, visible: false)
        visible.set(.kr, visible: false)
        visible.set(.cn, visible: false)
        visible.set(.tw, visible: false)
        precondition(visible.servers == [.tw])

        for (server, code) in [(QuestServer.jp, "jp"), (.cn, "cn"), (.tw, "tw"), (.en, "en"), (.kr, "kr")] {
            let draft = QuestFile.newDraft(server: server)
            precondition(draft.contains("\nserver: \(code)\n"))
            try QuestFile.saveCopy(draft, to: root.appendingPathComponent("\(code).yaml"), root: root)
        }
        let added = try QuestFile.settingServer(.cn, in: existing, root: root)
        precondition(added == existing + "server: cn\n")
        let quoted = "server: 'cn' # keep this\r\n" + existing.replacingOccurrences(of: "\n", with: "\r\n")
        let changed = try QuestFile.settingServer(.tw, in: quoted, root: root)
        precondition(changed == quoted.replacingOccurrences(of: "'cn'", with: "'tw'"))
        let copy = root.appendingPathComponent("changed-server.yaml")
        try QuestFile.saveCopy(changed, to: copy, root: root)
        let saved = try String(contentsOf: copy, encoding: .utf8)
        precondition(saved == changed)

        let cn = QuestFile.newDraft(server: .cn)
        let quotedValue = cn.replacingOccurrences(of: "server: cn", with: "server: \"cn\"")
        let changedValue = try QuestFile.settingServer(.jp, in: quotedValue, root: root)
        precondition(changedValue.contains("server: \"jp\""))
        let quotedEnglish = quoted.replacingOccurrences(of: "'cn'", with: "'en'")
        let changedToKorean = try QuestFile.settingServer(.kr, in: quotedEnglish, root: root)
        precondition(changedToKorean == quotedEnglish.replacingOccurrences(of: "'en'", with: "'kr'"))
        let changedToEnglish = try QuestFile.settingServer(.en, in: changedToKorean, root: root)
        precondition(changedToEnglish == quotedEnglish)
        let unknown = cn.replacingOccurrences(of: "server: cn", with: "server: de")
        do {
            _ = try QuestFile.settingServer(.kr, in: unknown, root: root)
            fatalError("Changed an unknown server")
        } catch {}
        let unsupported = [
            cn.replacingOccurrences(of: "server: cn", with: "\"server\": cn"),
            cn.replacingOccurrences(of: "server: cn", with: "server: &region cn"),
            cn.replacingOccurrences(of: "server: cn\nquest: クエスト名", with: "quest: \"start\nserver: cn\nend\"")
        ]
        for text in unsupported {
            _ = try QuestFile.validate(text, root: root)
            do {
                _ = try QuestFile.settingServer(.tw, in: text, root: root)
                fatalError("Changed a server outside the supported YAML syntax")
            } catch {}
        }
        let original = try String(contentsOf: root.appendingPathComponent("copy.yaml"), encoding: .utf8)
        precondition(original == existing)
    }
}
