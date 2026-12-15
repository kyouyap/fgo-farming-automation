import Darwin
import Foundation

@main
@MainActor
enum UpdateNoticeTest {
    static func main() async throws {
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
        try await verifyGitHub(root: root, temp: temp, build: installed(base), other: other)
        print("模擬 gh で固定の照会先・明示実行・認証環境の分離・履歴・タイムアウトを確認")
    }

    private static func verifyGitHub(root: URL, temp: URL, build: MonitorBuildRevision, other: String) async throws {
        let executable = temp.appendingPathComponent("gh")
        try fixture.write(to: executable, atomically: false, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: executable.path)
        let plan = temp.appendingPathComponent("fixture.json")
        let requests = temp.appendingPathComponent("requests")
        let repo = "repos/kyouyap/fgo-farming-automation"
        let branchPath = repo + "/branches/main"
        let historyPath = repo + "/commits?sha=main&per_page=100"
        let installed = build.commit!
        let head = String(repeating: "a", count: 40)
        let parent = String(repeating: "f", count: 40)
        let check = GitHubUpdateCheck(executable: executable)
        let hostile = ["GH_HOST", "GH_TOKEN", "GITHUB_TOKEN", "GH_CONFIG_DIR", "GH_REPO", "GH_DEBUG",
                       "GH_PATH", "GIT_CONFIG_GLOBAL", "HTTPS_PROXY"]
        for key in hostile { setenv(key, "fixture-denied", 1) }
        defer { for key in hostile { unsetenv(key) } }

        func remote(_ sha: String, parents: [String], repository: String = repo) -> [String: Any] {
            ["sha": sha, "url": "https://api.github.com/\(repository)/commits/\(sha)", "parents": parents]
        }
        func stage(_ branch: [String: Any], _ history: [[String: Any]], failure: String? = nil) throws {
            try? FileManager.default.removeItem(at: requests)
            var reply: [String: Any] = [branchPath: branch, historyPath: history]
            if let failure { reply["failure"] = failure }
            try JSONSerialization.data(withJSONObject: reply).write(to: plan)
        }
        func observed(_ paths: [String]) throws {
            if paths.isEmpty {
                precondition(!FileManager.default.fileExists(atPath: requests.path))
                return
            }
            let log = try String(contentsOf: requests, encoding: .utf8)
            precondition(log.split(separator: "\n").map(String.init) == paths)
            precondition(!log.contains(installed))
        }

        let target = ["name": "main", "commit": remote(head, parents: [parent])] as [String: Any]
        let connected = [remote(head, parents: [parent]), remote(parent, parents: [installed])]
        try stage(target, connected)
        precondition(check.check(root: root, build: build) == .unsupportedCheckout)
        try observed([])
        try git(["config", "remote.origin.url", "https://github.com/kyouyap/fgo-farming-automation.git"], at: root)
        let dirty = MonitorBuildRevision(commit: installed, upstream: build.upstream, dirty: true)
        precondition(check.check(root: root, build: dirty) == .dirty)
        let fork = MonitorBuildRevision(commit: installed, upstream: "refs/remotes/origin/scratch", dirty: false)
        precondition(check.check(root: root, build: fork) == .unsupportedCheckout)
        try observed([])

        // The remote head is absent locally. Proof needs a connected path in the downloaded graph.
        precondition(check.check(root: root, build: build) == .behind(installed: installed, upstream: head))
        try observed([branchPath, historyPath])

        let current = ["name": "main", "commit": remote(installed, parents: [])] as [String: Any]
        try stage(current, [remote(installed, parents: [])])
        precondition(check.check(root: root, build: build) == .current)
        try observed([branchPath, historyPath])

        try stage(target, [remote(head, parents: [other]), remote(installed, parents: [])])
        precondition(check.check(root: root, build: build) == .unverifiedHistory)
        try stage(target, [remote(parent, parents: [installed])])
        precondition(check.check(root: root, build: build) == .unverifiedHistory)
        try stage(target, connected + [remote(head, parents: [installed])])
        precondition(check.check(root: root, build: build) == .unverifiedHistory)
        try stage(["name": "main", "commit": remote(head, parents: [], repository: "repos/other/fork")], connected)
        precondition(check.check(root: root, build: build) == .unavailable)
        try observed([branchPath])

        try stage(target, connected, failure: "inaccessible")
        precondition(check.check(root: root, build: build) == .unavailable)
        try observed([branchPath])
        try stage(target, connected, failure: "malformed")
        precondition(check.check(root: root, build: build) == .unavailable)
        try stage(target, connected, failure: "timeout")
        let short = GitHubUpdateCheck(executable: executable, timeout: 0.5)
        let start = DispatchTime.now()
        precondition(short.check(root: root, build: build) == .unavailable)
        precondition(DispatchTime.now() < start + 3)

        try stage(target, connected)
        let defaults = UserDefaults(suiteName: UUID().uuidString)!
        defaults.register(defaults: ["ShowLocalUpdateNotice": true])
        let notice = UpdateNotice(root: root, build: build, defaults: defaults, githubCheck: check)
        notice.refresh()
        for _ in 0..<50 where notice.checking { try await Task.sleep(nanoseconds: 20_000_000) }
        precondition(!notice.checking && notice.githubStatus == nil)
        try observed([])
        notice.checkGitHub()
        notice.checkGitHub()
        for _ in 0..<100 where notice.checkingGitHub { try await Task.sleep(nanoseconds: 20_000_000) }
        precondition(notice.githubStatus == .behind(installed: installed, upstream: head))
        try observed([branchPath, historyPath])
    }

    private static let fixture = """
    #!/usr/bin/python3
    import json, os, sys
    from pathlib import Path
    endpoint = sys.argv[2]
    expected = ["--hostname", "github.com", "--method", "GET", "--jq"]
    assert sys.argv[1] == "api" and sys.argv[3:8] == expected and len(sys.argv) == 9
    assert sys.stdin.read() == ""
    assert {k for k in os.environ if k.startswith(("GH_", "GITHUB_", "GIT_"))} == {
        "GH_PROMPT_DISABLED", "GIT_TERMINAL_PROMPT", "GH_NO_UPDATE_NOTIFIER", "GH_NO_EXTENSION_UPDATE_NOTIFIER"}
    assert "HTTPS_PROXY" not in os.environ
    assert os.environ["GH_PROMPT_DISABLED"] == "1" and os.environ["GIT_TERMINAL_PROMPT"] == "0"
    assert os.environ["GH_NO_UPDATE_NOTIFIER"] == "1"
    folder = Path(__file__).parent
    response = json.loads((folder / "fixture.json").read_text())
    with (folder / "requests").open("a") as log:
        print(endpoint, file=log)
    if response.get("failure") == "timeout":
        os.execv("/bin/sleep", ["/bin/sleep", "10"])
    if response.get("failure") == "inaccessible":
        print("access denied fixture", file=sys.stderr)
        sys.exit(1)
    if response.get("failure") == "malformed":
        print("not JSON")
        sys.exit(0)
    print(json.dumps(response[endpoint]))
    """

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
