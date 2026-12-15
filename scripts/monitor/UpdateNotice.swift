import Combine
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
        guard let top = git(["rev-parse", "--show-toplevel"], root: root)?.value,
              URL(fileURLWithPath: top).resolvingSymlinksInPath().path == root.resolvingSymlinksInPath().path,
              let changes = git(["status", "--porcelain", "--untracked-files=normal"], root: root)?.value else {
            return .unavailable
        }
        if !changes.isEmpty { return .dirty }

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

    private static func isCommit(_ value: String) -> Bool {
        (value.utf8.count == 40 || value.utf8.count == 64)
            && value.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }

    private struct GitResult {
        let exit: Int32
        let output: String

        var value: String? { exit == 0 ? output : nil }
    }

    private static func git(_ arguments: [String], root: URL) -> GitResult? {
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

@MainActor
final class UpdateNotice: ObservableObject {
    @Published private(set) var enabled: Bool
    @Published private(set) var status: LocalUpdateStatus?
    @Published private(set) var checking = false

    private let defaults: UserDefaults
    private let root: URL
    private let build: MonitorBuildRevision
    private var checkID: UUID?
    private static let enabledKey = "ShowLocalUpdateNotice"

    init(root: URL, build: MonitorBuildRevision, defaults: UserDefaults = .standard) {
        self.root = root
        self.build = build
        self.defaults = defaults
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
