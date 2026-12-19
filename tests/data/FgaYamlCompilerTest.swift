import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

extension FgaYamlCompilerTest {
    static func cardPolicyRoundTrip(fgoBin: URL) throws {
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("fga-card-policy-" + UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let store = FgaStore(dirRoot: tmp)
        try store.ensureDirectories()
        let android: [String: Any] = [
            "autoskill_name": "カード", "autoskill_cmd": "n14,#,5",
            "card_priority": "A,Q,B\nQ,B,A",
            "auto_skill_rearrange_cards": "F,T",
            "auto_skill_brave_chains": "Always,Avoid",
            "use_chain_priority": true, "use_chain_priority_per_wave": "F,T",
            "chain_priority": "Arts,Quick\nMighty,!Buster,Avoid",
            "use_servant_priority": true, "use_servant_priority_per_wave": "T,F",
            "servant_priority": "2,1,3\n3,2,1",
            "shuffle_cards": "NoMatching", "shuffle_cards_wave": 2
        ]
        func compiled(_ input: [String: Any], base: URL? = nil) throws -> FgaBattleCompileResult {
            var cfg = try store.importAndroidFgaJSON(JSONSerialization.data(withJSONObject: input))[0]
            cfg.macBinding = FgaMacBinding(baseYamlPath: base?.path, partyKey: "fixture", apCost: nil)
            try store.saveConfig(cfg)
            guard let saved = store.loadConfig(id: cfg.id) else { throw CocoaError(.fileReadCorruptFile) }
            return try FgaYamlCompiler.compileBattleYAML(
                config: saved, prefs: FgaPrefs(), serverPrefs: FgaServerPrefs(),
                dirRoot: tmp, workspaceRoot: tmp, fgoBinary: fgoBin
            )
        }
        guard case let .ready(_, yaml, _) = try compiled(android) else {
            try expect(false, "Two distinct Android waves must compile with actual Rust validator")
            return
        }
        for part in ["card_order: fga", "card_priority: [Arts, Quick, Buster]", "card_priority: [Quick, Buster, Arts]",
                     "brave_chain: always", "brave_chain: avoid", "rearrange_cards: false", "rearrange_cards: true",
                     "chain_priority: []", "chain_priority: [Mighty, Avoid]",
                     "fga_chain_priority_enabled: false", "fga_chain_priority_enabled: true",
                     "servant_priority: [2, 1, 3]", "servant_priority: []",
                     "when: no_np_matching", "cards_before_np: 1"] {
            try expect(yaml.contains(part), "Missing card policy fragment: " + part)
        }
        if let destination = ProcessInfo.processInfo.environment["FGA_TEST_CARD_YAML"] {
            try yaml.write(to: URL(fileURLWithPath: destination), atomically: true, encoding: .utf8)
        }
        var unreachableShuffle = android
        unreachableShuffle["shuffle_cards_wave"] = 3
        if case let .gated(gates) = try compiled(unreachableShuffle) {
            try expect(gates.contains(where: { $0.detail.contains("シャッフル") && $0.detail.contains("Wave 3") }),
                       "Out-of-range shuffle gate should identify the setting and wave")
        } else {
            try expect(false, "Shuffle on Wave 3 of a two-wave command silently has no effect")
        }
        unreachableShuffle["shuffle_cards"] = "None"
        if case .ready = try compiled(unreachableShuffle) {} else {
            try expect(false, "Dormant shuffle wave must not gate an otherwise valid quest")
        }
        let base = tmp.appendingPathComponent("inherited.yaml")
        try """
        turns:
        - wave: 1
          actions: []
        - wave: 2
          actions: []
        """.write(to: base, atomically: true, encoding: .utf8)
        var inherited = android
        inherited["autoskill_cmd"] = ""
        if case .ready = try compiled(inherited, base: base) {} else {
            try expect(false, "Blank command must validate active shuffle against inherited Wave 2")
        }
        inherited["shuffle_cards_wave"] = 3
        if case let .gated(gates) = try compiled(inherited, base: base) {
            try expect(gates.contains(where: { $0.detail.contains("シャッフル") && $0.detail.contains("Wave 3") }),
                       "Inherited waves must gate only an unreachable active shuffle")
        } else {
            try expect(false, "Inherited Wave 3 should not be accepted")
        }
        var unsupported = android
        unsupported["auto_skill_brave_chains"] = "Always,FutureMode"
        do {
            _ = try store.importAndroidFgaJSON(JSONSerialization.data(withJSONObject: unsupported))
            try expect(false, "Unsupported imported mode must be disclosed")
        } catch let error as NSError {
            try expect(error.domain == "FgaStore" && error.localizedDescription.contains("auto_skill_brave_chains"),
                       "Unsupported imported mode must report its field")
        }
        var swap = android
        swap["autoskill_cmd"] = "x115,#,5"
        guard case let .gated(gates) = try compiled(swap),
              gates.contains(where: { $0.detail.contains("actor ID") }) else {
            try expect(false, "Original position priority with an order change needs an actor binding")
            return
        }
        var affinity = android
        affinity["card_priority"] = "WB,WA,WQ,B,A,Q,RB,RA,RQ"
        guard case .gated = try compiled(affinity) else {
            try expect(false, "Missing affinity images must block without silent three-color downgrade")
            return
        }
        var excessive = android
        excessive["autoskill_cmd"] = "n245"
        excessive["shuffle_cards"] = "None"
        guard case .gated = try compiled(excessive) else {
            try expect(false, "Four planned taps must be blocked by the Rust validator")
            return
        }
    }
}

@main
enum FgaYamlCompilerTest {
    static func main() {
        do {
            guard CommandLine.arguments.count >= 3 else {
                throw NSError(domain: "FgaYamlCompilerTest", code: 2, userInfo: [
                    NSLocalizedDescriptionKey: "usage: FgaYamlCompilerTest <fgo-bin> <panel-action-bin>"
                ])
            }
            let fgoBin = URL(fileURLWithPath: CommandLine.arguments[1])
            let panelBin = URL(fileURLWithPath: CommandLine.arguments[2])
            try runAll(fgoBin: fgoBin, panelBin: panelBin)
            try giftBoxLimits(panelBin: panelBin)
            try derivedJobsStayGiftOnly(panelBin: panelBin)
            try cardPolicyRoundTrip(fgoBin: fgoBin)
            print("FgaYamlCompilerTest passed")
        } catch {
            fputs("FgaYamlCompilerTest failed: \(error)\n", stderr)
            exit(1)
        }
    }

    static func expect(_ cond: Bool, _ msg: String) throws {
        guard cond else {
            throw NSError(domain: "FgaYamlCompilerTest", code: 1, userInfo: [NSLocalizedDescriptionKey: msg])
        }
    }

    static func runAll(fgoBin: URL, panelBin: URL) throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("fga-yaml-compiler-test-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let dirRoot = tmp.appendingPathComponent("fga", isDirectory: true)
        let workspaceRoot = tmp.appendingPathComponent("workspace", isDirectory: true)
        try FileManager.default.createDirectory(at: workspaceRoot, withIntermediateDirectories: true)

        // 1. Missing party binding -> gated
        var cfg = FgaBattleConfig()
        cfg.id = "parade"
        cfg.name = "クリスマスパレード"
        cfg.skillCommand = "acde24,#,5,#,gh6"
        cfg.party = 13
        cfg.support.selectionMode = .first
        var prefs = FgaPrefs()
        var sp = prefs.serverPrefs(for: .jp)
        sp.copperAppleCount = 100
        sp.refill.resources = [.copper]

        let gated1 = try FgaYamlCompiler.compileBattleYAML(
            config: cfg, prefs: prefs, serverPrefs: sp, dirRoot: dirRoot, workspaceRoot: workspaceRoot, fgoBinary: fgoBin
        )
        if case .gated(let items) = gated1 {
            try expect(items.contains { $0.kind == .missingPartyBinding }, "expected missingPartyBinding gate")
        } else {
            try expect(false, "expected gated when party binding is missing")
        }

        // 2. Party bound, AP cost missing while apples active -> gated
        cfg.macBinding = FgaMacBinding(baseYamlPath: nil, partyKey: "クリスマス2026 パレード", apCost: nil)
        let gated2 = try FgaYamlCompiler.compileBattleYAML(
            config: cfg, prefs: prefs, serverPrefs: sp, dirRoot: dirRoot, workspaceRoot: workspaceRoot, fgoBinary: fgoBin
        )
        if case .gated(let items) = gated2 {
            try expect(items.contains { $0.kind == .missingApCost }, "expected missingApCost gate")
        } else {
            try expect(false, "expected gated when apCost is missing with apples")
        }

        // 3. Complete config compiles, passes real `fgo check --yaml-only`, confirm_departure defaults false
        cfg.macBinding?.apCost = 40
        let ready1 = try FgaYamlCompiler.compileBattleYAML(
            config: cfg, prefs: prefs, serverPrefs: sp, dirRoot: dirRoot, workspaceRoot: workspaceRoot, fgoBinary: fgoBin
        )
        guard case .ready(let url1, let yaml1, let confirm1) = ready1 else {
            try expect(false, "expected ready battle YAML, got \(ready1)")
            return
        }
        try expect(!confirm1, "confirm_departure should default to false")
        try expect(yaml1.contains("confirm_departure: false"), "yaml should contain confirm_departure: false")
        try expect(yaml1.contains("runs: unlimited"), "yaml should contain runs: unlimited")
        try expect(url1.lastPathComponent.hasPrefix("parade-"), "immutable hash filename expected")

        // 4. Enabling SQ auto-upgrades confirm_departure to true & mints distinct immutable file
        prefs.hideSQInAPResources = false
        sp.rainbowAppleCount = 1
        sp.refill.resources = [.sq]
        let ready2 = try FgaYamlCompiler.compileBattleYAML(
            config: cfg, prefs: prefs, serverPrefs: sp, dirRoot: dirRoot, workspaceRoot: workspaceRoot, fgoBinary: fgoBin
        )
        guard case .ready(let url2, let yaml2, let confirm2) = ready2 else {
            try expect(false, "expected ready SQ battle YAML, got \(ready2)")
            return
        }
        try expect(confirm2, "SQ must auto-upgrade confirm_departure to true")
        try expect(yaml2.contains("confirm_departure: true"), "yaml should contain confirm_departure: true")
        try expect(yaml2.contains("allow_quartz: true"), "yaml should contain allow_quartz: true")
        try expect(url2.path != url1.path, "mutated config must mint distinct immutable YAML path")
        try expect(FileManager.default.fileExists(atPath: url1.path), "prior immutable YAML must remain untouched")

        // 5. Spam without actorIdMap -> gated; with actorIdMap -> emits top-level `spam:`
        var spamCfg = cfg
        spamCfg.spam[0].np.spam = .spam
        spamCfg.spam[0].skills[0].spam = .danger
        spamCfg.spam[0].skills[0].target = .self
        let spamGated = try FgaYamlCompiler.compileBattleYAML(
            config: spamCfg, prefs: FgaPrefs(), serverPrefs: FgaServerPrefs(), dirRoot: dirRoot, workspaceRoot: workspaceRoot, fgoBinary: fgoBin
        )
        if case .gated(let items) = spamGated {
            try expect(items.contains { $0.kind == .missingSpamActorMapping }, "expected missingSpamActorMapping gate")
        } else {
            try expect(false, "expected spam without actorIdMap to gate")
        }

        spamCfg.macBinding?.actorIdMap = [1: "louhi"]
        let spamReady = try FgaYamlCompiler.compileBattleYAML(
            config: spamCfg, prefs: FgaPrefs(), serverPrefs: FgaServerPrefs(), dirRoot: dirRoot, workspaceRoot: workspaceRoot, fgoBinary: fgoBin
        )
        guard case .ready(_, let spamYaml, _) = spamReady else {
            try expect(false, "expected ready spam YAML, got \(spamReady)")
            return
        }
        try expect(spamYaml.contains("spam:\n  \"louhi\":"), "expected top-level Quest.spam output")
        try expect(!spamYaml.contains("auto_casts:"), "must not target turns[].auto_casts")

        // 6. Panel YAML missing binding -> gated; Lottery on_full gate works
        let panelGated = try FgaYamlCompiler.compilePanelYAML(
            mode: .friendGacha, prefs: prefs, dirRoot: dirRoot, panelActionBinary: panelBin
        )
        if case .gated(let items) = panelGated {
            try expect(items.contains { $0.kind == .missingBasePanelYaml }, "expected missingBasePanelYaml gate")
        } else {
            try expect(false, "expected missing panel binding to gate")
        }

        let dummyLottery = tmp.appendingPathComponent("lottery.yaml")
        try Data("job: box\npolicy: {}\n".utf8).write(to: dummyLottery)
        prefs.panelBindings["lottery"] = dummyLottery.path
        prefs.receiveEmbersWhenGiftBoxFull = true
        let lotteryGated = try FgaYamlCompiler.compilePanelYAML(
            mode: .lottery, prefs: prefs, dirRoot: dirRoot, panelActionBinary: panelBin
        )
        if case .gated(let items) = lotteryGated {
            try expect(items.contains { $0.kind == .missingCalibrationBlock }, "expected missing on_full gate")
        } else {
            try expect(false, "expected lottery without on_full to gate")
        }
    }
}

extension FgaYamlCompilerTest {
    static func noisePNG(seed: UInt64) -> Data {
        let context = CGContext(data: nil, width: 320, height: 180, bitsPerComponent: 8, bytesPerRow: 320,
                                space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)!
        let pixels = context.data!.assumingMemoryBound(to: UInt8.self)
        var state = seed
        for index in 0..<(320 * 180) {
            state = state &* 6364136223846793005 &+ 1442695040888963407
            pixels[index] = UInt8(truncatingIfNeeded: state >> 56)
        }
        let png = NSMutableData()
        let destination = CGImageDestinationCreateWithData(png, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(destination, context.makeImage()!, nil)
        precondition(CGImageDestinationFinalize(destination))
        return png as Data
    }

    /// FGA's two gift box inputs reach the base YAML through panel-action,
    /// including a flow-style policy, or the start is gated with the reason.
    static func giftBoxLimits(panelBin: URL) throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("fga-gift-limits-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }
        try noisePNG(seed: 1).write(to: tmp.appendingPathComponent("before"))
        try noisePNG(seed: 2).write(to: tmp.appendingPathComponent("success"))
        let listing = try String(contentsOf: URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().appendingPathComponent("gift-list.yaml"), encoding: .utf8)
        let base = tmp.appendingPathComponent("gift.yaml")
        try Data(listing.utf8).write(to: base)
        let dirRoot = tmp.appendingPathComponent("fga", isDirectory: true)
        var prefs = FgaPrefs()
        prefs.panelBindings["giftBox"] = base.path

        prefs.maxGoldEmberSetSize = 2
        prefs.maxGoldEmberTotalCount = 100
        let minted = try FgaYamlCompiler.compilePanelYAML(mode: .giftBox, prefs: prefs, dirRoot: dirRoot, panelActionBinary: panelBin)
        guard case .ready(let url, true) = minted else {
            try expect(false, "expected a derived gift job from a flow-style policy, got \(minted)")
            return
        }
        let text = try String(contentsOf: url, encoding: .utf8)
        try expect(text.contains("max_stack: 2") && text.contains("max_total: 100") && text.contains("job: \"sorted-"),
                   "FGA gift limits were not applied: \(text)")

        prefs.maxGoldEmberSetSize = 5
        prefs.maxGoldEmberTotalCount = 10
        let same = try FgaYamlCompiler.compilePanelYAML(mode: .giftBox, prefs: prefs, dirRoot: dirRoot, panelActionBinary: panelBin)
        try expect(same == .ready(yamlURL: base, mintedNewJob: false), "unchanged limits must run the base YAML, got \(same)")

        let mixed = listing.replacingOccurrences(
            of: "policy: {mode: gifts, item: ember, max_stack: 5, max_total: 10}",
            with: "policy: {mode: gifts, select_gifts: true, max_gift_rows: 2, max_total: 10, items: [{item: silver_xp, max_stack: 4}, {item: ember, max_stack: 5}]}")
        try expect(mixed != listing, "mixed fixture was not built")
        try Data(mixed.utf8).write(to: base)
        let gated = try FgaYamlCompiler.compilePanelYAML(mode: .giftBox, prefs: prefs, dirRoot: dirRoot, panelActionBinary: panelBin)
        guard case .gated(let items) = gated else {
            try expect(false, "a mixed policy without gold_xp must gate, got \(gated)")
            return
        }
        try expect(items.contains { $0.kind == .missingCalibrationBlock && $0.detail.contains("gold_xp") },
                   "gate must name the missing gold_xp rule: \(items)")
    }
}

extension FgaYamlCompilerTest {
    /// A valid block-style base with ascend_to: changing the redirect while
    /// ascension is off must not mint a job that still ascends (#36 scope).
    static func derivedJobsStayGiftOnly(panelBin: URL) throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("fga-derived-scope-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }
        try noisePNG(seed: 3).write(to: tmp.appendingPathComponent("before"))
        let base = tmp.appendingPathComponent("enhance.yaml")
        try Data("""
        job: enhance
        policy:
          mode: enhance
          target:
            kind: servant
            id: base
          goal: 70
          max_qp: 100
          materials:
            material: 2
          redirect: ascension
          ascend_to: 2
        profile:
          size: [320, 180]
          panels:
            - screen: redirect
              title:
                image: before
                rect: [0, 0, 40, 32]
              button:
                image: before
                rect: [200, 120, 60, 25]
              fields:
                current: !choices
                  - image: before
                    rect: [10, 40, 20, 20]
                    value: 60

        """.utf8).write(to: base)
        let dirRoot = tmp.appendingPathComponent("fga", isDirectory: true)
        var prefs = FgaPrefs()
        prefs.panelBindings["servantEnhancement"] = base.path
        prefs.servantEnhancement.shouldRedirectAscension = false
        prefs.servantEnhancement.shouldRedirectGrail = true
        prefs.servantEnhancement.shouldPerformAscension = false
        let result = try FgaYamlCompiler.compilePanelYAML(mode: .servantEnhancement, prefs: prefs, dirRoot: dirRoot,
                                                          panelActionBinary: panelBin)
        guard case .gated(let items) = result else {
            try expect(false, "only the gift box may mint a derived panel job, got \(result)")
            return
        }
        try expect(items.contains { $0.kind == .panelValidationFailed && $0.title.contains("派生ジョブに反映できません") },
                   "the gate must say the dialog values are not applied: \(items)")
        let jobs = (try? FileManager.default.contentsOfDirectory(atPath: dirRoot.appendingPathComponent("panel_jobs").path)) ?? []
        try expect(jobs.isEmpty, "no derived job may be written: \(jobs)")
    }
}
