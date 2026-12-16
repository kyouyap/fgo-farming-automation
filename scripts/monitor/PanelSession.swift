import Combine
import Darwin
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

    struct ManualReview: Identifiable {
        let id = UUID()
        let file: URL
        let summary: PanelSummary
        let pending: PanelPending
    }

    enum Request {
        case showPending
        case closePending(ManualReview)
        case preview(PanelRun)
        case result
        case acceptRelocation(RelocationReview)
        case execute(Preview)

        var title: String {
            switch self {
            case .showPending: return "未確定の記録を読み取り中"
            case .closePending: return "未確定の記録を閉じています"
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
            case .showPending: return ["--show-pending"]
            case .closePending(let review): return ["--close-pending", review.pending.receipt]
            case .preview(let run): return run.previewArguments
            case .result: return ["--check-result"]
            case .acceptRelocation(let review): return ["--check-result", "--accept-relocation", review.offer.token]
            case .execute(let preview): return preview.offer.run.executionArguments(token: preview.offer.token)
            }
        }
    }

    struct Progress {
        let event: PanelProgress
        let confirmed: PanelUsage
    }

    enum Phase {
        case idle
        case running(Request, stopping: Bool, progress: Progress?)
        case preview(Preview)
        case authorizing(Preview)
        case relocation(RelocationReview)
        case reviewingRelocation(RelocationReview)
        case manual(ManualReview)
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
        case .relocation, .reviewingRelocation, .manual, .failed(_, requiresResult: true): return true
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

    func showPending() {
        guard canCheckResult, let file else { return }
        begin(.showPending, file: file)
    }

    func closePending(_ id: UUID, attested: Bool) {
        guard attested, case .manual(let review) = phase, review.id == id, file == review.file else { return }
        begin(.closePending(review), file: review.file)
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
        case .manual: phase = .failed("未確定の記録を残しました。", requiresResult: true)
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
        guard case .running(let request, stopping: false, let progress) = phase, let active else { return }
        phase = .running(request, stopping: true, progress: progress)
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
        var environment = ProcessInfo.processInfo.environment
        environment["FGO_PANEL_PROGRESS"] = request.sendsInput ? "1" : nil
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = stdout
        process.standardError = stderr
        phase = .running(request, stopping: false, progress: nil)

        do { try process.run() }
        catch {
            phase = .failed("操作ツールを起動できません。\(error.localizedDescription)", requiresResult: requiresResult)
            return
        }

        active = process
        Task {
            async let output = Self.read(stdout)
            async let diagnostic = readDiagnostics(stderr, process: process, streamsProgress: request.sendsInput)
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
        guard case .running(_, let stopping, _) = phase else { return }
        active = nil
        switch (request, result) {
        case (.execute(let preview), .success(.sent(let summary, let completed)))
            where summary.job == preview.offer.summary.job && summary.policy.mode == preview.offer.summary.policy.mode:
            if let count = preview.offer.run.confirmedCount(completed) {
                let prior = preview.offer.summary
                if let choice = preview.offer.confirmation.emberChoice {
                    guard count == 1, summary.policy.emberPlan == prior.policy.emberPlan,
                          let stage = summary.usage.emberStage, choice.matches(stage),
                          summary.usage.matchesEmberStage(stage, from: prior.usage) else {
                        phase = .failed("種火選択の結果が承認内容と一致しませんでした。", requiresResult: true)
                        return
                    }
                    phase = .completed(stage.status, summary)
                    return
                }
                if prior.policy.emberPlan != nil, preview.offer.confirmation.isEnhancement {
                    guard count == 1, summary.policy.emberPlan == prior.policy.emberPlan, summary.usage.emberStage == nil,
                          summary.usage.spent == preview.offer.projected.spent,
                          summary.usage.materials == preview.offer.projected.materials else {
                        phase = .failed("強化の消費記録が承認内容と一致しませんでした。", requiresResult: true)
                        return
                    }
                }
                if let plan = prior.policy.skillPlan {
                    let action = preview.offer.confirmation
                    guard preview.offer.matchesSkillOutcome(summary, rounds: count),
                          let slot = action.skillMenu?.slot ?? action.skillSkip?.slot ?? action.skillStep?.slot else {
                        phase = .failed("スキル強化の結果が承認内容と一致しませんでした。", requiresResult: true)
                        return
                    }
                    let next = plan.nextSlot(summary.usage)
                    let message: String
                    if action.skillSkip != nil {
                        let followUp = next.map { "次はスキル枠 \($0) を確認してください。" } ?? ""
                        message = "素材不足のためスキル枠 \(slot) を見送りました。" + followUp
                    } else if action.skillMenu != nil && count == 1 {
                        message = "スキル枠を選択しました。強化の消費はありません。"
                    } else if next == nil {
                        message = summary.usage.shortages.isEmpty && summary.usage.locked.isEmpty
                            ? "指定したスキル強化の目標に到達しました。"
                            : "指定したスキル枠の処理が完了しました。見送った枠は明細に表示しています。"
                    } else if let next, next != slot, summary.usage.spent < plan.maxQP {
                        message = "スキル枠 \(slot) の目標に到達しました。スキル枠 \(next) を選択して再確認してください。"
                    } else {
                        message = "スキル強化 \(count - (preview.offer.confirmation.skillMenu == nil ? 0 : 1)) 回の結果を確認しました。"
                    }
                    phase = .completed(message, summary)
                    return
                }
                guard summary.policy.ceBaseIDs == prior.policy.ceBaseIDs else {
                    phase = .failed("ベース礼装の許可一覧が承認内容と一致しませんでした。", requiresResult: true)
                    return
                }
                if summary.policy.maxSummons != prior.policy.maxSummons
                    || (prior.policy.maxSummons != nil && !summary.usage.matchesSummons(from: prior.usage, rounds: count)) {
                    phase = .failed("召喚操作の結果が承認した回数と一致しませんでした。", requiresResult: true)
                    return
                }
                if preview.offer.confirmation.checkboxGift != nil {
                    let confirmation = preview.offer.confirmation
                    let plan = confirmation.giftPlan.isEmpty ? confirmation.giftRows : confirmation.giftPlan
                    let alreadySelected = prior.usage.giftRows.count
                    let toSelect = plan.count - alreadySelected
                    let selecting = count <= toSelect
                    let rows = selecting ? Array(plan.prefix(alreadySelected + count)) : plan
                    guard count <= toSelect + 1, summary.policy.matchesGiftPolicy(prior.policy),
                          summary.usage.matchesGift(rows, from: prior.usage, selecting: selecting, mixed: prior.policy.usesMixedGifts, steps: count) else {
                        phase = .failed("プレゼントの操作結果が承認内容と一致しませんでした。", requiresResult: true)
                        return
                    }
                    if selecting {
                        phase = .completed("プレゼント\(count)行を選択しました。受取には別の承認が必要です。", summary)
                        return
                    }
                }
                if preview.offer.confirmation.isGiftScroll {
                    guard summary.policy.maxScrolls == preview.offer.summary.policy.maxScrolls,
                          summary.usage.scrollCount >= preview.offer.projected.scrollCount,
                          count > 1 || summary.usage.matchesScroll(from: preview.offer.summary.usage) else {
                        phase = .failed("スクロールの結果が承認内容と一致しませんでした。", requiresResult: true)
                        return
                    }
                    if count == 1 {
                        phase = .completed("プレゼント一覧を1回スクロールしました。", summary)
                        return
                    }
                }
                if count == 1, (preview.offer.confirmation.ceBase != nil || preview.offer.confirmation.opensCEMaterials) {
                    guard summary.policy.selectsCEBase, let expected = preview.offer.projected.ceBase,
                          summary.usage.matchesCEBase(expected, from: prior.usage) else {
                        phase = .failed("ベース礼装の操作結果と承認内容が一致しませんでした。", requiresResult: true)
                        return
                    }
                    let message = expected.materialsOpen
                        ? "素材一覧を開きました。素材の選択には別の承認が必要です。"
                        : "ベース礼装を選択しました。素材一覧を開くには別の承認が必要です。"
                    phase = .completed(message, summary)
                    return
                }
                if preview.offer.confirmation.movesMaterialPage && count != 1 {
                    phase = .failed("素材のページ移動後に追加操作が行われました。", requiresResult: true)
                    return
                }
                if count == 1, let planned = preview.offer.confirmation.plannedInventory {
                    guard summary.policy.maxPickMaterials == prior.policy.maxPickMaterials,
                          summary.usage.matchesInventory(planned, from: prior.usage) else {
                        phase = .failed("素材一覧の操作結果が承認内容と一致しませんでした。", requiresResult: true)
                        return
                    }
                    let message: String
                    if preview.offer.confirmation.movesMaterialPage {
                        message = "素材一覧のページを移動しました。続けるには画面を再確認してください。"
                    } else if preview.offer.confirmation.selectsMaterial {
                        message = "素材を1件追加しました。続けるには画面を再確認してください。"
                    } else {
                        message = "強化の確認画面へ移動しました。強化には別の承認が必要です。"
                    }
                    phase = .completed(message, summary)
                    return
                }
                if count == 1, let selection = preview.offer.confirmation.materialSelection {
                    guard summary.policy.pickMaterials,
                          summary.usage.matchesSelection(selection, before: preview.offer.summary.usage) else {
                        phase = .failed("素材選択の結果が承認内容と一致しませんでした。", requiresResult: true)
                        return
                    }
                    phase = .completed("素材を1件選択しました。強化の確定には別の承認が必要です。", summary)
                    return
                }
                if count == 1, preview.offer.confirmation.isEnhancement,
                   summary.usage.staged != nil || summary.usage.materialInventory != nil || summary.usage.ceBase != nil {
                    phase = .failed("強化後に素材が選択済みとして記録されています。", requiresResult: true)
                    return
                }
                if summary.ascensionReturnUnverified {
                    guard case .batch(let limit) = preview.offer.run, count < limit,
                          summary.policy.ascendTo == prior.policy.ascendTo,
                          (summary.usage.stage ?? 0) > (prior.usage.stage ?? 0),
                          summary.usage.spent > prior.usage.spent else {
                        phase = .failed("再臨の結果が承認内容と一致しませんでした。", requiresResult: true)
                        return
                    }
                    phase = .completed("再臨の結果を確認しました。レベル強化画面への復帰を確認できなかったため停止しました。自動で再試行しません。", summary)
                    return
                }
                let message: String
                switch preview.offer.run {
                case .once:
                    message = "1回送信し、結果を確認しました。"
                case .batch(let limit):
                    message = summary.ceBaseListUnverified
                        ? "\(count)回の結果を確認しました。次のベース礼装一覧を確認できなかったため停止しました。"
                        : "\(count)回の結果を確認しました（上限 \(limit) 回）。"
                }
                phase = .completed(message, summary)
                return
            }
            phase = .failed("操作ツールの実行回数が承認範囲と一致しませんでした。", requiresResult: true)
        case (.result, .success(.reviewBlocked(let summary))):
            phase = .completed("素材選択を照合しました。強化の予算またはレベル上限を超えるため、消費は承認できません。", summary)
        case (.acceptRelocation(let review), .success(.reviewBlocked(let summary)))
            where review.summary.job == summary.job && review.summary.policy.mode == summary.policy.mode:
            guard summary.usage == review.summary.usage,
                  summary.policy.acceptsRelocation(review.offer.action, usage: summary.usage) else {
                phase = .failed("照合結果が確認した操作の記録と一致しませんでした。", requiresResult: true)
                return
            }
            phase = .completed("ウィンドウ変更後に素材選択を照合しました。強化の予算またはレベル上限を超えるため、消費は承認できません。", summary)
        case (.preview, .success(.reconciled(let summary))), (.result, .success(.reconciled(let summary))):
            phase = .completed("未確定だった操作の結果を確認しました。", summary)
        case (.acceptRelocation(let review), .success(.reconciled(let summary)))
            where review.summary.job == summary.job && review.summary.policy.mode == summary.policy.mode:
            if review.offer.action.hasPendingState || review.summary.policy.skillPlan != nil {
                guard summary.usage == review.summary.usage, summary.policy.skillPlan == review.summary.policy.skillPlan,
                      summary.policy.acceptsRelocation(review.offer.action, usage: summary.usage) else {
                    phase = .failed("照合結果が確認した操作の記録と一致しませんでした。", requiresResult: true)
                    return
                }
            }
            phase = .completed("ウィンドウ変更後に、未確定だった操作の結果を確認しました。", summary)
        case (.result, .success(.relocation(let summary, let offer))) where !stopping:
            phase = .relocation(RelocationReview(file: file, summary: summary, offer: offer))
        case (_, .success(.relocation)):
            let message = stopping ? "停止しました。" : "ウィンドウ変更後の照合条件を取り直してください。"
            phase = .failed(message, requiresResult: true)
        case (.preview(let run), .success(.offer(let offer))) where !stopping && run == offer.run:
            phase = .preview(Preview(file: file, offer: offer))
        case (.showPending, .success(.pending(let summary, let pending))) where !stopping:
            phase = .manual(ManualReview(file: file, summary: summary, pending: pending))
        case (.closePending(let review), .success(.closedByHand(let summary)))
            where summary.job == review.summary.job && summary.policy.mode == review.summary.policy.mode:
            phase = .completed("未確定の記録を閉じました。予約した予算は使用済みのままです。", summary)
        case (.result, .success(.settled(let summary, let count))),
             (.showPending, .success(.settled(let summary, let count))):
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

    private func readDiagnostics(_ pipe: Pipe, process: Process, streamsProgress: Bool) async throws -> Data {
        guard streamsProgress else { return try await Self.read(pipe) }
        let prefix = Data("FGO_PROGRESS ".utf8)
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        var partialLine = Data()
        var diagnostic = Data()
        for try await chunk in Self.chunks(pipe) {
            partialLine.append(chunk)
            while let newline = partialLine.firstIndex(of: 10) {
                let next = partialLine.index(after: newline)
                let line = partialLine[..<next]
                if line.starts(with: prefix),
                   let event = try? decoder.decode(PanelProgress.self, from: Data(line.dropFirst(prefix.count))) {
                    receive(event, from: process)
                } else {
                    diagnostic.append(line)
                }
                partialLine.removeSubrange(..<next)
            }
        }
        diagnostic.append(partialLine)
        return diagnostic
    }

    private func receive(_ event: PanelProgress, from process: Process) {
        guard active === process,
              case .running(let request, let stopping, let previous) = phase,
              case .execute(let preview) = request,
              preview.offer.summary.policy.acceptsUsage(event.usage),
              event.limit == (preview.offer.run.batchLimit ?? 1),
              (1...event.limit).contains(event.round),
              previous.map({ $0.event.round <= event.round }) ?? true else { return }

        if preview.offer.summary.policy.maxSummons != nil {
            let rounds: Int
            switch event.phase {
            case .checking, .opening, .dispatching: rounds = event.round - 1
            case .verifying, .confirmed, .advancing: rounds = event.round
            }
            guard event.usage.matchesSummons(from: preview.offer.summary.usage, rounds: rounds) else { return }
        }

        let confirmed: PanelUsage
        if event.hasReservation {
            confirmed = previous?.confirmed ?? preview.offer.summary.usage
        } else {
            confirmed = event.usage
        }
        phase = .running(request, stopping: stopping, progress: Progress(event: event, confirmed: confirmed))
    }

    nonisolated private static func chunks(_ pipe: Pipe) -> AsyncThrowingStream<Data, Error> {
        AsyncThrowingStream { continuation in
            DispatchQueue.global(qos: .utility).async {
                let file = pipe.fileHandleForReading
                var buffer = [UInt8](repeating: 0, count: 8192)
                while true {
                    let read = Darwin.read(file.fileDescriptor, &buffer, buffer.count)
                    if read > 0 {
                        continuation.yield(Data(buffer.prefix(read)))
                    } else if read == 0 {
                        continuation.finish()
                        return
                    } else if errno != EINTR {
                        continuation.finish(throwing: POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO))
                        return
                    }
                }
            }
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
