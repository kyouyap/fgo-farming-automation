import Foundation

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
