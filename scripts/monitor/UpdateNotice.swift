import Combine
import Darwin
import Foundation

struct MonitorBuildRevision {
    let commit: String?
    let upstream: String?
    let dirty: Bool

    init(commit: String?, upstream: String?, dirty: Bool) {
        self.commit = commit
        self.upstream = upstream
        self.dirty = dirty
    }

    init(bundle: Bundle) {
        self.init(commit: bundle.object(forInfoDictionaryKey: "FarmBuildCommit") as? String,
                  upstream: bundle.object(forInfoDictionaryKey: "FarmBuildUpstream") as? String,
                  dirty: bundle.object(forInfoDictionaryKey: "FarmBuildDirty") as? Bool ?? false)
    }
}

enum LocalUpdateStatus: Equatable {
    case current
    case behind(installed: String, upstream: String)
    case ahead
    case unavailable
    case dirty
    case diverged

    var message: String {
        switch self {
        case .current: return "手元の上流参照と同じ版です。"
        case .behind(let installed, let upstream):
            return "ローカルに更新候補があります（\(installed.prefix(8)) → \(upstream.prefix(8))）。"
        case .ahead: return "導入済みの版は手元の上流参照より先です。"
        case .unavailable: return "導入した版と手元の上流参照を比較できません。"
        case .dirty: return "ビルド時または現在の作業ツリーに未確定の変更があります。"
        case .diverged: return "導入済みの版と手元の上流参照は履歴が分かれています。"
        }
    }

    var hasUpdate: Bool {
        if case .behind = self { return true }
        return false
    }

    static func check(root: URL, build: MonitorBuildRevision) -> Self {
        guard let installed = build.commit, isCommit(installed) else { return .unavailable }
        if build.dirty { return .dirty }
        guard let clean = cleanCheckout(root) else { return .unavailable }
        if !clean { return .dirty }

        let upstreamRef = build.upstream.flatMap { $0.isEmpty ? nil : $0 }
            ?? git(["rev-parse", "--symbolic-full-name", "@{upstream}"], root: root)?.value
        guard let upstreamRef, upstreamRef.hasPrefix("refs/remotes/"),
              let upstream = git(["rev-parse", "--verify", "--end-of-options", upstreamRef + "^{commit}"], root: root)?.value,
              isCommit(upstream) else { return .unavailable }
        if installed == upstream { return .current }

        switch git(["merge-base", "--is-ancestor", installed, upstream], root: root)?.exit {
        case 0: return .behind(installed: installed, upstream: upstream)
        case 1: break
        default: return .unavailable
        }
        switch git(["merge-base", "--is-ancestor", upstream, installed], root: root)?.exit {
        case 0: return .ahead
        case 1:
            return git(["rev-parse", "--is-shallow-repository"], root: root)?.value == "false"
                ? .diverged : .unavailable
        default: return .unavailable
        }
    }

    fileprivate static func cleanCheckout(_ root: URL) -> Bool? {
        guard let top = git(["rev-parse", "--show-toplevel"], root: root)?.value,
              URL(fileURLWithPath: top).resolvingSymlinksInPath().path == root.resolvingSymlinksInPath().path,
              let changes = git(["status", "--porcelain", "--untracked-files=normal"], root: root)?.value else { return nil }
        return changes.isEmpty
    }

    fileprivate static func isCommit(_ value: String) -> Bool {
        (value.utf8.count == 40 || value.utf8.count == 64)
            && value.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }

    fileprivate struct GitResult {
        let exit: Int32
        let output: String

        var value: String? { exit == 0 ? output : nil }
    }

    fileprivate static func git(_ arguments: [String], root: URL) -> GitResult? {
        let process = Process()
        let pipe = Pipe()
        var environment = ProcessInfo.processInfo.environment
        for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR"] { environment.removeValue(forKey: key) }
        environment["GIT_OPTIONAL_LOCKS"] = "0"
        environment["GIT_NO_LAZY_FETCH"] = "1"
        environment["GIT_ALLOW_PROTOCOL"] = ""
        environment["GIT_NO_REPLACE_OBJECTS"] = "1"
        process.environment = environment
        process.executableURL = URL(fileURLWithPath: "/usr/bin/git")
        process.currentDirectoryURL = root
        process.arguments = ["-c", "core.fsmonitor=false"] + arguments
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        do { try process.run() } catch { return nil }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let output = data.last == 10 ? data.dropLast() : data[...]
        return GitResult(exit: process.terminationStatus, output: String(decoding: output, as: UTF8.self))
    }
}

enum GitHubUpdateStatus: Equatable {
    case current
    case behind(installed: String, upstream: String)
    case unverifiedHistory
    case unavailable
    case unsupportedCheckout
    case missingCLI
    case dirty

    var message: String {
        switch self {
        case .current: return "GitHub の main と同じ版です。"
        case .behind(let installed, let upstream):
            return "GitHub の main に更新候補があります（\(installed.prefix(8)) → \(upstream.prefix(8))）。"
        case .unverifiedHistory: return "取得した GitHub の履歴では、導入した版からの更新を確認できません。"
        case .unavailable: return "GitHub の更新を確認できません。接続と GitHub CLI のログイン・読み取り権限を確認してください。"
        case .unsupportedCheckout: return "導入時の版または GitHub の比較対象を確認できません。"
        case .missingCLI: return "GitHub CLI（gh）が見つかりません。"
        case .dirty: return "ビルド時または現在の作業ツリーに未確定の変更があります。"
        }
    }

    var hasUpdate: Bool {
        if case .behind = self { return true }
        return false
    }
}

struct GitHubUpdateCheck: Sendable {
    private static let repository = "kyouyap/fgo-farming-automation"
    private static let api = "repos/" + repository
    private static let commitURL = "https://api.github.com/" + api + "/commits/"
    private static let origins = [
        "https://github.com/", "ssh://git@github.com/", "git@github.com:"
    ].flatMap { prefix in [prefix + repository, prefix + repository + ".git"] }

    private enum Endpoint {
        case branch, history

        var path: String {
            switch self {
            case .branch: return GitHubUpdateCheck.api + "/branches/main"
            case .history: return GitHubUpdateCheck.api + "/commits?sha=main&per_page=100"
            }
        }

        // Keep API response bodies, author information, and server error messages out of the monitor.
        var filter: String {
            switch self {
            case .branch: return "{name, commit: (.commit | {sha, url})}"
            case .history: return "map({sha, url, parents: [.parents[].sha]})"
            }
        }
    }

    private struct Commit: Decodable {
        let sha: String
        let url: String
        let parents: [String]?

        var belongsToRepository: Bool {
            sha.utf8.count == 40 && LocalUpdateStatus.isCommit(sha) && url == GitHubUpdateCheck.commitURL + sha
        }
    }

    private struct Branch: Decodable {
        let name: String
        let commit: Commit
    }

    private let executable: URL?
    private let timeout: TimeInterval

    init(executable: URL? = nil, timeout: TimeInterval = 12) {
        self.executable = executable
        self.timeout = timeout
    }

    func check(root: URL, build: MonitorBuildRevision) -> GitHubUpdateStatus {
        guard let installed = build.commit, installed.utf8.count == 40, LocalUpdateStatus.isCommit(installed),
              build.upstream.map({ $0.isEmpty || $0 == "refs/remotes/origin/main" }) ?? true else {
            return .unsupportedCheckout
        }
        if build.dirty { return .dirty }
        guard let clean = LocalUpdateStatus.cleanCheckout(root),
              let origin = LocalUpdateStatus.git(["config", "--local", "--get-all", "remote.origin.url"], root: root)?.value,
              Self.origins.contains(origin.lowercased()) else { return .unsupportedCheckout }
        if !clean { return .dirty }

        let gh = executable ?? ["/opt/homebrew/bin/gh", "/usr/local/bin/gh", "/opt/local/bin/gh"]
            .first(where: FileManager.default.isExecutableFile(atPath:))
            .map { URL(fileURLWithPath: $0) }
        guard let gh else { return .missingCLI }
        let deadline = DispatchTime.now() + timeout
        let decoder = JSONDecoder()
        guard let branchData = run(.branch, gh: gh, deadline: deadline),
              let branch = try? decoder.decode(Branch.self, from: branchData),
              branch.name == "main", branch.commit.belongsToRepository else { return .unavailable }

        // Both queries use fixed public names. The installed identifier stays local.
        let history = run(.history, gh: gh, deadline: deadline)
        let head = branch.commit.sha
        if head == installed { return .current }
        guard let history, let commits = try? decoder.decode([Commit].self, from: history),
              commits.count <= 100 else { return .unavailable }
        return Self.reaches(installed, from: head, in: commits)
            ? .behind(installed: installed, upstream: head) : .unverifiedHistory
    }

    private static func reaches(_ installed: String, from head: String, in history: [Commit]) -> Bool {
        var parents: [String: [String]] = [:]
        for commit in history {
            guard commit.belongsToRepository, let entries = commit.parents,
                  entries.allSatisfy({ $0.utf8.count == 40 && LocalUpdateStatus.isCommit($0) }),
                  parents.updateValue(entries, forKey: commit.sha) == nil else { return false }
        }
        var remaining = [head]
        var visited: Set<String> = []
        while let commit = remaining.popLast() {
            if commit == installed { return true }
            if visited.insert(commit).inserted {
                remaining.append(contentsOf: parents[commit] ?? [])
            }
        }
        return false
    }

    private func run(_ endpoint: Endpoint, gh: URL, deadline: DispatchTime) -> Data? {
        guard DispatchTime.now() < deadline else { return nil }
        let process = Process()
        let pipe = Pipe()
        let exited = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in exited.signal() }
        process.executableURL = gh
        process.currentDirectoryURL = URL(fileURLWithPath: "/")
        process.arguments = ["api", endpoint.path, "--hostname", "github.com", "--method", "GET", "--jq", endpoint.filter]
        process.environment = [
            "HOME": FileManager.default.homeDirectoryForCurrentUser.path,
            "PATH": "/usr/bin:/bin",
            "GH_PROMPT_DISABLED": "1", "GIT_TERMINAL_PROMPT": "0",
            "GH_NO_UPDATE_NOTIFIER": "1", "GH_NO_EXTENSION_UPDATE_NOTIFIER": "1"
        ]
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        do { try process.run() } catch { return nil }
        defer { if process.isRunning { process.terminate() } }

        let reader = pipe.fileHandleForReading
        var descriptor = pollfd(fd: reader.fileDescriptor, events: Int16(POLLIN), revents: 0)
        var output = Data()
        var buffer = [UInt8](repeating: 0, count: 8192)
        while DispatchTime.now() < deadline {
            let now = DispatchTime.now().uptimeNanoseconds
            let end = deadline.uptimeNanoseconds
            guard end > now else { return nil }
            let millis = (end - now + 999_999) / 1_000_000
            guard Darwin.poll(&descriptor, 1, Int32(clamping: millis)) > 0 else { return nil }
            let read = Darwin.read(descriptor.fd, &buffer, buffer.count)
            if read == 0 {
                guard exited.wait(timeout: deadline) == .success, process.terminationStatus == 0 else { return nil }
                return output
            }
            guard read > 0, output.count + read <= 256 * 1024 else { return nil }
            output.append(contentsOf: buffer.prefix(read))
        }
        return nil
    }
}

@MainActor
final class UpdateNotice: ObservableObject {
    @Published private(set) var enabled: Bool
    @Published private(set) var status: LocalUpdateStatus?
    @Published private(set) var checking = false
    @Published private(set) var githubStatus: GitHubUpdateStatus?
    @Published private(set) var checkingGitHub = false

    private let defaults: UserDefaults
    private let root: URL
    private let build: MonitorBuildRevision
    private let githubCheck: GitHubUpdateCheck
    private var checkID: UUID?
    private static let enabledKey = "ShowLocalUpdateNotice"

    init(root: URL, build: MonitorBuildRevision, defaults: UserDefaults = .standard,
         githubCheck: GitHubUpdateCheck = GitHubUpdateCheck()) {
        self.root = root
        self.build = build
        self.defaults = defaults
        self.githubCheck = githubCheck
        enabled = defaults.bool(forKey: Self.enabledKey)
    }

    func setEnabled(_ next: Bool) {
        guard next != enabled else { return }
        enabled = next
        defaults.set(next, forKey: Self.enabledKey)
        if next { refresh() }
        else {
            checkID = nil
            status = nil
            checking = false
        }
    }

    func checkGitHub() {
        guard !checkingGitHub else { return }
        checkingGitHub = true
        githubStatus = nil
        let root = root
        let build = build
        let check = githubCheck
        Task {
            githubStatus = await Task.detached(priority: .utility) {
                check.check(root: root, build: build)
            }.value
            checkingGitHub = false
        }
    }

    func refresh() {
        guard enabled, !checking else { return }
        let id = UUID()
        checkID = id
        checking = true
        status = nil
        let root = root
        let build = build
        Task {
            let status = await Task.detached(priority: .utility) {
                LocalUpdateStatus.check(root: root, build: build)
            }.value
            guard checkID == id else { return }
            self.status = status
            checking = false
        }
    }
}
