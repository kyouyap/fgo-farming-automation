import Combine
import Foundation

@MainActor
final class PanelSession: ObservableObject {
    struct Preview: Identifiable {
        let id = UUID()
        let file: URL
        let offer: PanelOffer
    }

    enum Request {
        case preview, result, execute(Preview)

        var title: String {
            switch self {
            case .preview: return "確認画面と予算を照合中"
            case .result: return "未確定の結果を照合中"
            case .execute(let preview): return "\(preview.offer.confirmation.title)の送信と結果を確認中"
            }
        }

        var sendsInput: Bool {
            if case .execute = self { return true }
            return false
        }

        var approvalArguments: [String] {
            if case .execute(let preview) = self { return ["--approve-once", preview.offer.token] }
            return []
        }
    }

    enum Phase {
        case idle
        case running(Request, stopping: Bool)
        case preview(Preview)
        case authorizing(Preview)
        case completed(String, PanelSummary)
        case failed(String, requiresResult: Bool)
    }

    @Published private(set) var file: URL?
    @Published private(set) var phase = Phase.idle

    private let root: URL
    private let permissionIssue: (Bool) -> String?
    private var active: Process?

    init(root: URL, permissionIssue: @escaping (Bool) -> String?) {
        self.root = root
        self.permissionIssue = permissionIssue
    }

    var busy: Bool {
        if case .running = phase { return true }
        return false
    }

    var canPreview: Bool {
        guard file != nil, !busy, approval == nil else { return false }
        if case .failed(_, requiresResult: true) = phase { return false }
        return true
    }

    var approval: Preview? {
        if case .authorizing(let preview) = phase { return preview }
        return nil
    }

    func choose(_ url: URL) {
        guard !busy, approval == nil else { return }
        let resolved = url.resolvingSymlinksInPath()
        guard file != resolved else {
            discardPreview()
            return
        }
        file = resolved
        phase = .idle
    }

    func preview() {
        guard canPreview, let file else { return }
        begin(.preview, file: file)
    }

    func checkResult() {
        guard !busy, approval == nil, let file else { return }
        begin(.result, file: file)
    }

    func requestApproval(_ id: UUID) {
        guard case .preview(let preview) = phase, preview.id == id else { return }
        phase = .authorizing(preview)
    }

    func dismissApproval() {
        if case .authorizing = phase { phase = .idle }
    }

    func discardPreview() {
        switch phase {
        case .preview, .authorizing: phase = .idle
        default: break
        }
    }

    func approve(_ id: UUID, reviewed: Bool) {
        guard reviewed, let preview = approval, preview.id == id, file == preview.file else { return }
        begin(.execute(preview), file: preview.file)
    }

    func stop() {
        guard case .running(let request, stopping: false) = phase, let active else { return }
        phase = .running(request, stopping: true)
        if active.isRunning { active.interrupt() }
    }

    private func begin(_ request: Request, file: URL) {
        let requiresResult: Bool
        if case .failed(_, let needsResult) = phase { requiresResult = needsResult }
        else { requiresResult = false }

        if let issue = permissionIssue(request.sendsInput) {
            phase = .failed(issue, requiresResult: requiresResult)
            return
        }

        let process = Process()
        let stdout = Pipe()
        let stderr = Pipe()
        process.executableURL = root.appendingPathComponent("target/debug/panel-action")
        process.currentDirectoryURL = root
        process.arguments = [file.path] + request.approvalArguments
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = stdout
        process.standardError = stderr
        phase = .running(request, stopping: false)

        do { try process.run() }
        catch {
            phase = .failed("操作ツールを起動できません。\(error.localizedDescription)", requiresResult: requiresResult)
            return
        }

        active = process
        Task {
            async let output = Self.read(stdout)
            async let diagnostic = Self.read(stderr)
            async let status = Self.exitStatus(process)
            do {
                let (data, errors, exit) = try await (output, diagnostic, status)
                guard exit == 0 else {
                    let reason = String(decoding: errors, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                    finish(.failure(PanelFailure(message: reason.isEmpty ? "操作ツールは終了しました（終了コード \(exit)）。" : reason)),
                           request: request, file: file, requiresResult: requiresResult)
                    return
                }
                let decoder = JSONDecoder()
                decoder.keyDecodingStrategy = .convertFromSnakeCase
                let response = try decoder.decode(PanelResponse.self, from: data)
                finish(.success(response), request: request, file: file, requiresResult: requiresResult)
            } catch {
                finish(.failure(PanelFailure(message: "操作ツールの応答を確認できませんでした。")),
                       request: request, file: file, requiresResult: requiresResult)
            }
        }
    }

    private struct PanelFailure: Error { let message: String }

    private func finish(_ result: Result<PanelResponse, PanelFailure>, request: Request, file: URL, requiresResult: Bool) {
        guard case .running(_, let stopping) = phase else { return }
        active = nil
        switch (request, result) {
        case (.execute(let preview), .success(.confirmed(let summary, sent: true)))
            where summary.job == preview.offer.summary.job && summary.policy.mode == preview.offer.summary.policy.mode:
            phase = .completed("1回送信し、結果を確認しました。", summary)
        case (.preview, .success(.confirmed(let summary, sent: false))),
             (.result, .success(.confirmed(let summary, sent: false))):
            phase = .completed("未確定だった操作の結果を確認しました。", summary)
        case (.preview, .success(.offer(let offer))) where !stopping:
            phase = .preview(Preview(file: file, offer: offer))
        case (.result, .success(.offer(let offer))) where !stopping:
            phase = .completed("未確定の操作はありません。", offer.summary)
        case (.preview, .success(.offer)), (.result, .success(.offer)):
            phase = .failed("停止しました。", requiresResult: requiresResult)
        default:
            let message: String
            if case .failure(let error) = result { message = error.message }
            else { message = "操作ツールの応答が要求した処理と一致しませんでした。" }
            let needsResult = requiresResult || request.sendsInput
            phase = .failed(stopping ? "停止しました。\n\(message)" : message, requiresResult: needsResult)
        }
    }

    nonisolated private static func read(_ pipe: Pipe) async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                continuation.resume(with: Result { try pipe.fileHandleForReading.readToEnd() ?? Data() })
            }
        }
    }

    nonisolated private static func exitStatus(_ process: Process) async -> Int32 {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                process.waitUntilExit()
                continuation.resume(returning: process.terminationStatus)
            }
        }
    }
}
