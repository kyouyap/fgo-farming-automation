import Foundation

@main
enum UpdateNoticeTest {
    static func main() throws {
        let files = FileManager.default
        let temp = files.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let root = temp.appendingPathComponent("比較用 repo ")
        try files.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? files.removeItem(at: temp) }

        try git(["init", "-b", "main"], at: root)
        try git(["config", "user.name", "Fixture"], at: root)
        try git(["config", "user.email", "fixture@example.invalid"], at: root)
        try git(["config", "remote.origin.url", temp.appendingPathComponent("unused-remote").path], at: root)
        try git(["config", "remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"], at: root)
        let tracked = root.appendingPathComponent("source.txt")
        let upstream = "refs/remotes/origin/main"
        let base = try commit("original", to: tracked, root: root)
        try git(["update-ref", upstream, base], at: root)
        try git(["branch", "--set-upstream-to=origin/main"], at: root)
        func installed(_ commit: String?, ref: String? = upstream, dirty: Bool = false) -> MonitorBuildRevision {
            MonitorBuildRevision(commit: commit, upstream: ref, dirty: dirty)
        }

        let missingBundle = installed(nil)
        precondition(LocalUpdateStatus.check(root: root, build: missingBundle) == .unavailable)
        precondition(LocalUpdateStatus.check(root: root, build: installed(base, ref: nil)) == .current)
        let nested = root.appendingPathComponent("nested")
        try files.createDirectory(at: nested, withIntermediateDirectories: false)
        precondition(LocalUpdateStatus.check(root: nested, build: installed(base)) == .unavailable)
        precondition(LocalUpdateStatus.check(root: root, build: installed(base, dirty: true)) == .dirty)

        let next = try commit("remote update", to: tracked, root: root)
        try git(["update-ref", upstream, next], at: root)
        precondition(LocalUpdateStatus.check(root: root, build: installed(base)) == .behind(installed: base, upstream: next))
        precondition(LocalUpdateStatus.check(root: root, build: installed(next)) == .current)
        precondition(LocalUpdateStatus.check(root: root, build: installed(String(repeating: "0", count: 40))) == .unavailable)

        try Data("local edit".utf8).write(to: tracked)
        precondition(LocalUpdateStatus.check(root: root, build: installed(base)) == .dirty)
        let retained = try String(contentsOf: tracked, encoding: .utf8)
        precondition(retained == "local edit")
        try git(["restore", "source.txt"], at: root)

        try git(["update-ref", upstream, base], at: root)
        precondition(LocalUpdateStatus.check(root: root, build: installed(next)) == .ahead)
        try git(["checkout", "--detach", base], at: root)
        precondition(LocalUpdateStatus.check(root: root, build: installed(next, ref: nil)) == .unavailable)
        let other = try commit("divergent update", to: tracked, root: root)
        try git(["update-ref", upstream, other], at: root)
        precondition(LocalUpdateStatus.check(root: root, build: installed(next)) == .diverged)

        try git(["update-ref", "-d", upstream], at: root)
        precondition(LocalUpdateStatus.check(root: root, build: installed(next)) == .unavailable)
        precondition(!files.fileExists(atPath: temp.appendingPathComponent("unused-remote").path))
        print("導入済みの版と上流参照の一致・更新候補・先行・分岐・未確定の変更・参照なしを確認")
    }

    private static func commit(_ content: String, to file: URL, root: URL) throws -> String {
        try Data(content.utf8).write(to: file)
        try git(["add", "source.txt"], at: root)
        try git(["commit", "--no-gpg-sign", "-m", content], at: root)
        return try git(["rev-parse", "HEAD"], at: root).trimmingCharacters(in: .newlines)
    }

    @discardableResult
    private static func git(_ arguments: [String], at root: URL) throws -> String {
        let process = Process()
        let output = Pipe()
        var environment = ProcessInfo.processInfo.environment
        environment["GIT_CONFIG_NOSYSTEM"] = "1"
        environment["GIT_CONFIG_GLOBAL"] = "/dev/null"
        environment["GIT_ALLOW_PROTOCOL"] = ""
        process.environment = environment
        process.executableURL = URL(fileURLWithPath: "/usr/bin/git")
        process.arguments = arguments
        process.currentDirectoryURL = root
        process.standardOutput = output
        process.standardError = output
        process.standardInput = FileHandle.nullDevice
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let text = String(decoding: data, as: UTF8.self)
        precondition(process.terminationStatus == 0, text)
        return text
    }
}
