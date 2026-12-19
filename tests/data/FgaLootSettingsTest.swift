import Foundation

@main
enum FgaLootSettingsTest {
    static func expect(_ condition: Bool, _ message: String) throws {
        if !condition {
            throw NSError(domain: "FgaLootSettingsTest", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
        }
    }

    static func main() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("fga-loot-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: root) }
        let compiled = root.appendingPathComponent("app")
        let base = root.appendingPathComponent("base.yaml")
        let fgo = URL(fileURLWithPath: CommandLine.arguments[1])
        let source = """
            party: example
            loot: { templates: { proof: [1, 2], dust: [1], ghost_lantern: [1] }, five_star_ce: true,
              stop_at: { proof: 1, five_star_ce: 3 }, stop_at_materials: { items: [dust], total: 9 },
              save_png: true, png_format: calibrated }
            """
        try source.write(to: base, atomically: true, encoding: .utf8)
        var config = FgaBattleConfig()
        config.name = "戦利品試験"
        config.skillCommand = "4"
        config.macBinding = .init(baseYamlPath: base.path, partyKey: "example", apCost: nil)
        config.materials = ["Proof", "Dust"]
        var prefs = FgaPrefs()
        var server = prefs.serverPrefs(for: .jp)
        server.refill.shouldLimitMats = true
        server.refill.limitMats = 5
        server.refill.shouldLimitCEs = true
        server.refill.limitCEs = 1
        prefs.screenshotDrops = true

        func compile() throws -> FgaBattleCompileResult {
            try FgaYamlCompiler.compileBattleYAML(config: config, prefs: prefs, serverPrefs: server,
                                               dirRoot: compiled, workspaceRoot: root, fgoBinary: fgo)
        }
        func yaml() throws -> String {
            let result = try compile()
            guard case .ready(_, let yaml, _) = result else {
                throw NSError(domain: "FgaLootSettingsTest", code: 2, userInfo: [NSLocalizedDescriptionKey: "\(result)"])
            }
            return yaml
        }
        config.materials = []
        let guiPrefs = prefs
        let guiServer = server
        prefs.screenshotDrops = false
        server.refill.shouldLimitMats = false
        server.refill.shouldLimitCEs = false
        let inherited = try yaml()
        try expect(inherited.contains("five_star_ce: 3") && inherited.contains("total: 9") && inherited.contains("png_format: calibrated"),
                   "old linked loot must preserve its settings until replaced explicitly")
        config.materials = ["Proof", "Dust"]
        prefs = guiPrefs
        server = guiServer
        guard case .gated(let legacyChoice) = try compile() else { throw NSError(domain: "explicit legacy decision", code: 6) }
        try expect(legacyChoice.contains { $0.detail.contains("戦利品の設定元") }, "active GUI settings cannot silently replace a legacy policy")

        config.lootSource = .legacy
        let explicitlyInherited = try yaml()
        try expect(explicitlyInherited.contains("five_star_ce: 3") && !explicitlyInherited.contains("total: 5"),
                   "explicit inheritance ignores GUI loot values")
        config.lootSource = .gui
        let both = try yaml()
        try expect(both.contains("stop_at_materials:") && both.contains("total: 5"), "material total must follow GUI")
        try expect(both.contains("five_star_ce: 1") && !both.contains("proof: 1"), "CE cap is 1; old per-item stop is not inherited")
        try expect(both.contains("png_format: game_area") && !both.contains("ghost_lantern"), "only selected templates; cropped photo")
        try expect(both.contains("  - dust") && both.contains("  - proof"), "selected names resolve to template keys")

        prefs.screenshotDropsUnmodified = true
        server.refill.shouldLimitMats = false
        server.refill.shouldLimitCEs = false
        config.materials = ["GhostLantern"]
        prefs.setServerPrefs(server, for: .jp)
        let store = FgaStore(dirRoot: compiled)
        try store.savePrefs(prefs)
        try store.saveConfig(config)
        prefs = store.loadPrefs()
        server = prefs.serverPrefs(for: .jp)
        guard let reloaded = store.loadConfig(id: config.id) else {
            throw NSError(domain: "round trip", code: 5)
        }
        config = reloaded
        try expect(config.lootSource == .gui, "explicit source survives reopening the config")
        let tracking = try yaml()
        try expect(tracking.contains("ghost_lantern:") && !tracking.contains("proof:"), "new selection removes prior tracking")
        try expect(tracking.contains("require_complete_grid: true") && tracking.contains("save_png: true"), "track safely without a cap")
        try expect(!tracking.contains("stop_at_materials:") && !tracking.contains("five_star_ce: 1"), "both disabled limits remove inherited thresholds")
        try expect(!tracking.contains("png_format: game_area") && !tracking.contains("png_format: calibrated"), "default is unmodified window PNG")

        config.materials = []
        prefs.screenshotDrops = false
        prefs.screenshotBond = true
        let bondOnly = try yaml()
        try expect(!bondOnly.contains("loot:") && bondOnly.contains("screenshot_bond: true"), "bond photo must not imply drop photos or inherited tracking")

        config.materials = ["Bone"]
        guard case .gated(let items) = try compile() else { throw NSError(domain: "missing template", code: 3) }
        try expect(items.contains { $0.detail.contains("bone") }, "missing material must be named in gate")

        config.materials = []
        server.refill.shouldLimitMats = true
        guard case .gated(let empty) = try compile() else { throw NSError(domain: "empty selection", code: 4) }
        try expect(empty.contains { $0.detail.contains("素材") }, "empty selection with enabled target must gate")
        let after = try String(contentsOf: base, encoding: .utf8)
        try expect(after == source, "base YAML must not be modified")
        print("FgaLootSettingsTest passed")
    }
}
