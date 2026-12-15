import AppKit
import SwiftUI
import UniformTypeIdentifiers

@MainActor
final class PanelWindow: NSObject, NSWindowDelegate {
    private let root: URL
    private let session: PanelSession
    private var window: NSWindow?

    init(root: URL) {
        self.root = root
        session = PanelSession(root: root) { sendsInput in
            if !CGPreflightScreenCaptureAccess() {
                return "システム設定で周回モニターに画面収録を許可し、モニターを開き直してください。"
            }
            if sendsInput && !AXIsProcessTrusted() {
                return "システム設定で周回モニターにアクセシビリティを許可し、モニターを開き直してください。"
            }
            return nil
        }
    }

    func open() {
        if window == nil {
            let view = PanelDashboard(session: session, choose: { [weak self] in self?.choose() })
            let window = NSWindow(contentViewController: NSHostingController(rootView: view))
            window.title = "周回外の操作"
            window.isReleasedWhenClosed = false
            window.delegate = self
            window.setContentSize(NSSize(width: 640, height: 540))
            window.center()
            self.window = window
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    private func choose() {
        guard let window, !session.busy, session.approval == nil else { return }
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.yaml]
        picker.directoryURL = session.file?.deletingLastPathComponent() ?? root.appendingPathComponent("examples")
        picker.beginSheetModal(for: window) { [weak self] result in
            if result == .OK, let url = picker.url { self?.session.choose(url) }
        }
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard !session.busy else {
            session.stop()
            return false
        }
        session.discardPreview()
        return true
    }

    func stopIfRunning() -> Bool {
        guard session.busy else { return false }
        session.stop()
        open()
        return true
    }
}

private struct PanelDashboard: View {
    @ObservedObject var session: PanelSession
    let choose: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                if let file = session.file {
                    Text(file.path).lineLimit(2).truncationMode(.middle).textSelection(.enabled).help(file.path)
                } else {
                    Text("操作用のYAMLを選んでください。").foregroundStyle(.secondary)
                }
                Spacer()
                Button("YAMLを選ぶ…", action: choose).fixedSize().disabled(session.busy)
            }
            HStack {
                Button("操作の条件を確認", action: session.preview).disabled(!session.canPreview)
                Button("未確定の結果を確認", action: session.checkResult).disabled(session.busy || session.file == nil)
            }
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    switch session.phase {
                    case .idle:
                        if session.file != nil {
                            Text("iPhoneに操作の確認画面、または未確定の操作の結果画面を表示してください。")
                                .foregroundStyle(.secondary)
                        }
                    case .running(let request, let stopping):
                        HStack {
                            ProgressView().controlSize(.small)
                            Text(stopping ? "停止を待っています" : request.title)
                            Spacer()
                            Button("処理を停止", action: session.stop).disabled(stopping)
                        }
                        if request.sendsInput {
                            Text("送信後に停止した場合は、同じYAMLで未確定の結果を確認してください。")
                                .foregroundStyle(.secondary)
                        }
                    case .preview(let preview), .authorizing(let preview):
                        PanelOfferDetails(preview: preview)
                        Button("1回の実行を確認…") { session.requestApproval(preview.id) }
                    case .completed(let message, let summary):
                        Label(message, systemImage: "checkmark.circle").foregroundStyle(.teal)
                        PanelBudgetView(summary: summary, projected: nil)
                    case .failed(let message, let requiresResult):
                        Text(message).foregroundStyle(.red).textSelection(.enabled)
                        if requiresResult {
                            Text("送信結果が不明です。同じYAMLで「未確定の結果を確認」を選んでください。")
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(20)
        .frame(minWidth: 580, minHeight: 420)
        .sheet(item: Binding(get: { session.approval }, set: { if $0 == nil { session.dismissApproval() } })) { preview in
            PanelApprovalSheet(preview: preview, cancel: session.dismissApproval, send: session.approve)
        }
    }
}

private struct PanelApprovalSheet: View {
    let preview: PanelSession.Preview
    let cancel: () -> Void
    let send: (UUID, Bool) -> Void
    @State private var reviewed = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("iPhoneの確認操作を1回送信").font(.title2.bold())
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    Text(preview.file.path).font(.caption).textSelection(.enabled)
                    PanelOfferDetails(preview: preview)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider()
            Toggle("対象と操作条件、予算を確認しました", isOn: $reviewed)
            HStack {
                Spacer()
                Button("キャンセル", action: cancel).keyboardShortcut(.cancelAction)
                Button("承認して1回実行") { send(preview.id, reviewed) }
                    .buttonStyle(.borderedProminent).disabled(!reviewed)
            }
        }
        .padding(22)
        .frame(width: 570, height: 500)
    }
}

private struct PanelOfferDetails: View {
    let preview: PanelSession.Preview

    var body: some View {
        let offer = preview.offer
        VStack(alignment: .leading, spacing: 10) {
            Text(offer.confirmation.title).font(.headline)
            PanelFields(fields: offer.confirmation.fields)
            ForEach(Array(offer.confirmation.materials.enumerated()), id: \.offset) { _, material in
                LabeledContent("素材 \(material.item)") {
                    Text("消費 \(material.quantity) / 在庫 \(material.stock)　保護 \(material.protected ? "あり" : "なし")　装備 \(material.equipped ? "あり" : "なし")")
                }
            }
            Divider()
            PanelBudgetView(summary: offer.summary, projected: offer.projected)
        }
        .textSelection(.enabled)
    }
}

private struct PanelBudgetView: View {
    let summary: PanelSummary
    let projected: PanelUsage?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            LabeledContent("予算を共有するジョブ", value: summary.job)
            Text("累計予算").font(.headline)
            ForEach(Array(summary.policy.limits.enumerated()), id: \.offset) { _, limit in
                let used = limit.used(summary.usage)
                LabeledContent(limit.label) {
                    VStack(alignment: .trailing, spacing: 3) {
                        Text("現在 \(used) / 上限 \(limit.maximum)　残り \(remaining(limit.maximum, used))")
                        if let projected {
                            let next = limit.used(projected)
                            Text("実行後の見込み \(next)　残り \(remaining(limit.maximum, next))")
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
            PanelFields(fields: summary.policy.fields)
            if let level = summary.usage.level {
                LabeledContent("台帳に記録したレベル", value: level.formatted())
            }
        }
        .monospacedDigit()
        .textSelection(.enabled)
    }

    private func remaining(_ maximum: UInt32, _ used: UInt32) -> UInt32 {
        used < maximum ? maximum - used : 0
    }
}

private struct PanelFields: View {
    let fields: [PanelField]

    var body: some View {
        ForEach(Array(fields.enumerated()), id: \.offset) { _, field in
            LabeledContent(field.label, value: field.value)
        }
    }
}
