import Foundation

@main
@MainActor
enum FgaLedgerBlockerTest {
    static func main() throws {
        try checkUnfinishedRunLookup()
        try expect(FgaAppCoordinator.startPermissionProblem(screenCapture: true, accessibility: true) == nil,
                   "authorized runs must not be blocked")
        try expect(FgaAppCoordinator.startPermissionProblem(screenCapture: false, accessibility: true)?.contains("画面収録") == true,
                   "missing capture grants must identify screen recording")
        try expect(FgaAppCoordinator.startPermissionProblem(screenCapture: true, accessibility: false)?.contains("アクセシビリティ") == true,
                   "missing input grants must identify Accessibility")
        let both = FgaAppCoordinator.startPermissionProblem(screenCapture: false, accessibility: false)
        try expect(both?.contains("画面収録") == true && both?.contains("アクセシビリティ") == true,
                   "missing both grants must report both at once")
        try expect(FgaAppCoordinator.resultResumeAllowed(previousID: "one", previousPID: 7,
                   currentID: "one", currentPID: 7, modes: ["results", "repeat"]),
                   "must select only the verified results resume mode")
        try expect(!FgaAppCoordinator.resultResumeAllowed(previousID: "one", previousPID: 7,
                   currentID: "one", currentPID: 8, modes: ["results"]),
                   "reject a different process")
        try expect(!FgaAppCoordinator.resultResumeAllowed(previousID: "one", previousPID: 7,
                   currentID: "two", currentPID: 7, modes: ["results"]),
                   "reject a different run")
        try expect(!FgaAppCoordinator.resultResumeAllowed(previousID: "one", previousPID: 7,
                   currentID: "one", currentPID: 7, modes: ["battle"]),
                   "never fall through to a battle resume")
        print("FgaLedgerBlockerTest passed")
    }

    static func expect(_ cond: Bool, _ msg: String) throws {
        guard cond else { throw NSError(domain: "FgaLedgerBlockerTest", code: 1, userInfo: [NSLocalizedDescriptionKey: msg]) }
    }

    static func checkUnfinishedRunLookup() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let local = root.appendingPathComponent(".local")
        try FileManager.default.createDirectory(at: local, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let sqlite = Process()
        sqlite.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        sqlite.arguments = [
            local.appendingPathComponent("runs.sqlite3").path,
            """
            CREATE TABLE runs (id TEXT PRIMARY KEY, state TEXT NOT NULL, finished INTEGER NOT NULL);
            INSERT INTO runs VALUES ('open-run', '{"path":"/profiles/以前の設定.yaml","profile":{"quest":"test"}}', 0);
            INSERT INTO runs VALUES ('finished-run', '{"path":"/profiles/別の設定.yaml"}', 1);
            """
        ]
        try sqlite.run()
        sqlite.waitUntilExit()
        try expect(sqlite.terminationStatus == 0, "fixture ledger created")
        let blocker = Monitor.findUnfinishedRunInLedger(workspaceRoot: root)
        try expect(blocker?.runId == "open-run", "recover the unfinished run from the ledger")
        try expect(blocker?.profilePath == "/profiles/以前の設定.yaml", "use the Run.path field")
        let last = Monitor.findRunInLedger(workspaceRoot: root, unfinishedOnly: false)
        try expect(last?.runId == "finished-run", "the latest outcome survives reopening the home screen")
    }

}
