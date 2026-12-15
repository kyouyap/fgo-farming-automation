import Foundation

/// Execute the production editor and dashboard adapters without starting the menu app.
@main struct Roundtrip {
    static func main() throws {
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        let profile = root.appendingPathComponent("settings/別の編成.yaml")
        let bytes = try Data(contentsOf: root.appendingPathComponent("source.yaml"))
        let text = String(decoding: bytes, as: UTF8.self)
        try QuestFile.saveCopy(text, to: profile, root: root)
        let reopened = try Data(contentsOf: profile)
        precondition(reopened == bytes)
        _ = try QuestFile.validate(String(decoding: reopened, as: UTF8.self), root: root)
        do {
            try QuestFile.saveCopy(text + "\n# overwritten", to: profile, root: root)
            fatalError("Overwrote a saved quest")
        } catch {}
        let bad = root.appendingPathComponent("settings/bad.yaml")
        do {
            try QuestFile.saveCopy("version: 1\nquest: Missing", to: bad, root: root)
            fatalError("Accepted incomplete settings")
        } catch {}
        precondition(!FileManager.default.fileExists(atPath: bad.path))
        let selection = Selection(profile: profile)
        let snapshot = try JSONDecoder().decode(Snapshot.self, from: Monitor.request(root: root, arguments: selection.arguments))
        precondition(snapshot.runId == "fixture" && snapshot.wins == 3 && snapshot.departures == 3)
        precondition(snapshot.budgets == nil && snapshot.pid == 0 && snapshot.processToken == nil)
        precondition(!snapshot.canStart && snapshot.modes.isEmpty)
        print("Quest editor round-trip and legacy monitor state OK")
    }
}
