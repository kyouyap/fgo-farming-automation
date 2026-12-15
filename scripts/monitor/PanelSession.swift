import Combine
import Foundation

@MainActor
final class PanelSession: ObservableObject {
    struct Preview: Identifiable {
        let id = UUID()
        let file: URL
        let offer: PanelOffer
    }

    struct RelocationReview: Identifiable {
        let id = UUID()
        let file: URL
        let summary: PanelSummary
        let offer: PanelRelocation
    }

    enum Request {
        case preview(PanelRun)
        case result
        case acceptRelocation(RelocationReview)
        case execute(Preview)

        var title: String {
            switch self {
            case .preview: return "確認画面と予算を照合中"
            case .result: return "未確定の結果を照合中"
            case .acceptRelocation: return "変更後のウィンドウで結果を再照合中"
            case .execute(let preview):
                if case .batch(let limit) = preview.offer.run { return "連続実行中（最大 \(limit) 回）" }
                return "\(preview.offer.confirmation.title)の送信と結果を確認中"
            }
        }

        var sendsInput: Bool {
            if case .execute = self { return true }
            return false
        }

        var arguments: [String] {
            switch self {
            case .preview(let run): return run.previewArguments
            case .result: return ["--check-result"]
            case .acceptRelocation(let review): return ["--check-result", "--accept-relocation", review.offer.token]
            case .execute(let preview): return preview.offer.run.executionArguments(token: preview.offer.token)
            }
        }
    }

    enum Phase {
        case idle
        case running(Request, stopping: Bool)
        case preview(Preview)
        case authorizing(Preview)
        case relocation(RelocationReview)
        case reviewingRelocation(RelocationReview)
        case completed(String, PanelSummary)
        case failed(String, requiresResult: Bool)
    }

    @Published private(set) var file: URL?
    @Published private(set) var phase = Phase.idle
    @Published private(set) var run = PanelRun.once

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

    var canChoose: Bool { !busy && approval == nil && relocationReview == nil }
    var canCheckResult: Bool { file != nil && canChoose }
    var canPreview: Bool { canCheckResult && !requiresResult }

    private var requiresResult: Bool {
        switch phase {
        case .relocation, .reviewingRelocation, .failed(_, requiresResult: true): return true
        default: return false
        }
    }

    var approval: Preview? {
        if case .authorizing(let preview) = phase { return preview }
        return nil
    }

    var relocationReview: RelocationReview? {
        if case .reviewingRelocation(let review) = phase { return review }
        return nil
    }

    func choose(_ url: URL) {
        guard canChoose else { return }
        let resolved = url.resolvingSymlinksInPath()
        guard file != resolved else {
            discardPreview()
            return
        }
        file = resolved
        run = .once
        phase = .idle
    }

    func setRun(_ next: PanelRun) {
        guard canPreview, next != run else { return }
        if case .batch(let limit) = next, !PanelRun.batchLimits.contains(limit) { return }
        discardPreview()
        run = next
    }

    func preview() {
        guard canPreview, let file else { return }
        begin(.preview(run), file: file)
    }

    func checkResult() {
        guard canCheckResult, let file else { return }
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
        case .relocation, .reviewingRelocation:
            phase = .failed("ウィンドウ変更後の照合を保留しました。", requiresResult: true)
        default: break
        }
    }

    func approve(_ id: UUID, reviewed: Bool) {
        guard reviewed, let preview = approval, preview.id == id, file == preview.file else { return }
        begin(.execute(preview), file: preview.file)
    }

    func reviewRelocation(_ id: UUID) {
        guard case .relocation(let review) = phase, review.id == id else { return }
        phase = .reviewingRelocation(review)
    }

    func dismissRelocation() {
        if case .reviewingRelocation = phase { discardPreview() }
    }

    func acceptRelocation(_ id: UUID, attested: Bool) {
        guard attested, let review = relocationReview, review.id == id, file == review.file else { return }
        begin(.acceptRelocation(review), file: review.file)
    }

    func stop() {
        guard case .running(let request, stopping: false) = phase, let active else { return }
        phase = .running(request, stopping: true)
        if active.isRunning { active.interrupt() }
    }

    private func begin(_ request: Request, file: URL) {
        let requiresResult = self.requiresResult

        if let issue = permissionIssue(request.sendsInput) {
            phase = .failed(issue, requiresResult: requiresResult)
            return
        }

        let process = Process()
        let stdout = Pipe()
        let stderr = Pipe()
        process.executableURL = root.appendingPathComponent("target/debug/panel-action")
        process.currentDirectoryURL = root
        process.arguments = [file.path] + request.arguments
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
        case (.execute(let preview), .success(.sent(let summary, let completed)))
            where summary.job == preview.offer.summary.job && summary.policy.mode == preview.offer.summary.policy.mode:
            if let count = preview.offer.run.confirmedCount(completed) {
                let message: String
                switch preview.offer.run {
                case .once:
                    message = "1回送信し、結果を確認しました。"
                case .batch(let limit):
                    message = "\(count)回の結果を確認しました（上限 \(limit) 回）。"
                }
                phase = .completed(message, summary)
                return
            }
            phase = .failed("操作ツールの実行回数が承認範囲と一致しませんでした。", requiresResult: true)
        case (.preview, .success(.reconciled(let summary))), (.result, .success(.reconciled(let summary))):
            phase = .completed("未確定だった操作の結果を確認しました。", summary)
        case (.acceptRelocation(let review), .success(.reconciled(let summary)))
            where review.summary.job == summary.job && review.summary.policy.mode == summary.policy.mode:
            phase = .completed("ウィンドウ変更後に、未確定だった操作の結果を確認しました。", summary)
        case (.result, .success(.relocation(let summary, let offer))) where !stopping:
            phase = .relocation(RelocationReview(file: file, summary: summary, offer: offer))
        case (_, .success(.relocation)):
            let message = stopping ? "停止しました。" : "ウィンドウ変更後の照合条件を取り直してください。"
            phase = .failed(message, requiresResult: true)
        case (.preview(let run), .success(.offer(let offer))) where !stopping && run == offer.run:
            phase = .preview(Preview(file: file, offer: offer))
        case (.result, .success(.settled(let summary, let count))):
            phase = .completed("未確定の操作はありません。確定済み累計 " + String(count) + "回。", summary)
        case (.preview, .success(.offer)) where stopping,
             (.result, .success(.offer)) where stopping:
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
