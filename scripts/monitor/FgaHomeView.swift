import AppKit
import ApplicationServices
import SwiftUI

enum FgaRoute: Hashable {
    case battleConfigs
    case battleConfigDetail(String)
    case moreOptions
    case fineTune
    case troubleshooting
}

struct FgaRootView: View {
    @ObservedObject var coordinator: FgaAppCoordinator

    var body: some View {
        NavigationStack(path: $coordinator.navigationPath) {
            FgaHomeView(coordinator: coordinator, path: $coordinator.navigationPath)
                .navigationDestination(for: FgaRoute.self) { route in
                    switch route {
                    case .battleConfigs:
                        FgaBattleConfigListView(coordinator: coordinator, path: $coordinator.navigationPath)
                    case .battleConfigDetail(let id):
                        FgaBattleConfigDetailView(coordinator: coordinator, configId: id)
                    case .moreOptions:
                        FgaMoreOptionsView(coordinator: coordinator, path: $coordinator.navigationPath)
                    case .fineTune:
                        FgaFineTuneView(coordinator: coordinator)
                    case .troubleshooting:
                        FgaTroubleshootingView(coordinator: coordinator)
                    }
                }
        }
        .frame(minWidth: 640, minHeight: 520)
    }
}

struct FgaHomeView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @Binding var path: [FgaRoute]
    @ObservedObject var overlay: FgaOverlayController

    init(coordinator: FgaAppCoordinator, path: Binding<[FgaRoute]>) {
        self.coordinator = coordinator
        self._path = path
        self.overlay = coordinator.overlay
    }

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            VStack(spacing: 0) {
                // Top FGA Header Bar (macOS native surface)
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Fate/Grand Automata")
                            .font(.title2.bold())
                        Text("macOS / iPhoneミラーリング対応")
                            .font(.caption)
                            .foregroundColor(.secondary)
                    }
                    Spacer()
                    if coordinator.prefs.showGameServer {
                        Picker("サーバー", selection: Binding(
                            get: { coordinator.prefs.gameServer },
                            set: { next in
                                coordinator.prefs.gameServer = next
                                coordinator.persistPrefs()
                            }
                        )) {
                            ForEach(FgaGameServer.allCases) { server in
                                Text(server.label).tag(server)
                            }
                        }
                        .pickerStyle(.menu)
                        .frame(width: 110)
                    }
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 14)

                Divider()

                if !coordinator.statusBanner.isEmpty {
                    HStack {
                        Image(systemName: "info.circle")
                        Text(coordinator.statusBanner)
                            .font(.callout)
                            .lineLimit(2)
                        Spacer()
                        Button("閉じる") { coordinator.statusBanner = "" }
                            .buttonStyle(.borderless)
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .background(Color.accentColor.opacity(0.1))
                }

                if let last = coordinator.lastRunSummary ?? coordinator.pendingUnresolved?.snapshot {
                    VStack(alignment: .leading, spacing: 5) {
                        HStack {
                            Text("最後の周回結果").font(.headline)
                            Spacer()
                            if coordinator.pendingUnresolved != nil {
                                Button("停止理由と再開を開く") { coordinator.reopenStoppedRun() }
                            }
                        }
                        Text("\(last.quest)  ·  \(last.wins)勝 / 出撃\(last.departures)回")
                            .font(.callout)
                        Text("\(last.state)：\(last.detail)")
                            .font(.caption).foregroundColor(.secondary)
                        if let fruit = last.unresolved?.fruitLabel {
                            Text("\(fruit)の消費は確認待ち。入力せずに閉じた場合は再開しません。")
                                .font(.caption).foregroundColor(.orange)
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                }

                ScrollView {
                    VStack(spacing: 12) {
                        let controls = coordinator.runControls
                        if controls.isLive {
                            runControlCard(controls)
                        }
                        setupChecklistCard(FgaSetupChecklist.pending(coordinator.setupFacts))

                        // Exact FGA Home 4 Tiles
                        homeTile(
                            icon: "bolt.shield.fill",
                            tint: .blue,
                            title: "周回設定（Battle Configs）",
                            subtitle: battleConfigSummary
                        ) {
                            path.append(.battleConfigs)
                        }

                        homeTile(
                            icon: "gearshape.2.fill",
                            tint: .secondary,
                            title: "詳細設定（More Options）",
                            subtitle: "ストレージ・共通周回・Fine-Tune・録画・オーバーレイ設定"
                        ) {
                            path.append(.moreOptions)
                        }

                        homeTile(
                            icon: "photo.on.rectangle.angled",
                            tint: .teal,
                            title: "サポート画像管理（Support Images）",
                            subtitle: "サーヴァント・礼装・フレンド画像の切り出し・FGA画像取込"
                        ) {
                            SupportImages.open(root: coordinator.workspaceRoot, profile: coordinator.activeSelection?.profile)
                        }

                        homeTile(
                            icon: "wrench.and.screwdriver.fill",
                            tint: .orange,
                            title: "トラブルシューティング / 権限診断",
                            subtitle: FgaSetupChecklist.serviceLine(coordinator.setupFacts)
                        ) {
                            path.append(.troubleshooting)
                        }
                    }
                    .padding(20)
                    .padding(.bottom, 72)
                }
            }

            // Bottom-Right Service FAB (Exact FGA Home Flow)
            Button(action: { coordinator.toggleService() }) {
                HStack(spacing: 8) {
                    Image(systemName: overlay.state == .stopped ? "play.fill" : "stop.fill")
                        .font(.system(size: 14, weight: .bold))
                    Text(overlay.state == .stopped ? "サービス開始（▶ オーバーレイ表示）" : "サービス停止")
                        .fontWeight(.semibold)
                }
                .foregroundColor(.white)
                .padding(.horizontal, 18)
                .padding(.vertical, 12)
                .background(
                    Capsule()
                        .fill(overlay.state == .stopped ? Color.green : Color.red)
                        .shadow(color: Color.black.opacity(0.25), radius: 6, x: 0, y: 3)
                )
            }
            .buttonStyle(.plain)
            .padding(20)
        }
        .onAppear { coordinator.refreshSetupFacts() }
    }

    private var battleConfigSummary: String {
        let count = coordinator.configs.count
        if let active = coordinator.selectedBattleConfigForCurrentServer() {
            return "\(count)件の設定 — 選択中: \(active.name)"
        }
        return "\(count)件の設定（新規作成・Android FGA JSON / YAML 取込）"
    }

    private func setupChecklistCard(_ pending: [FgaSetupItem]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("準備チェック").font(.headline)
                Spacer()
                Button("再確認") { coordinator.perform(.recheck) }
                Button("準備ガイド") { coordinator.perform(.openGuide(.setup)) }
            }
            if pending.isEmpty {
                Label("準備OK", systemImage: "checkmark.circle.fill")
                    .font(.callout)
                    .foregroundColor(.green)
            } else {
                ForEach(pending) { item in
                    FgaSetupItemRow(item: item, perform: coordinator.perform)
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color(NSColor.controlBackgroundColor)))
    }

    private func runControlCard(_ controls: FgaRunControls) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("実行中の周回").font(.headline)
            if let snap = coordinator.activeSnapshot {
                Text("\(snap.quest)  ·  \(snap.state)  ·  \(snap.wins)勝 / 出撃\(snap.departures)回")
                    .font(.callout)
            }
            HStack(spacing: 8) {
                Button("今すぐ停止", role: .destructive) { coordinator.stopActiveRun() }
                    .disabled(!controls.canStop)
                Button("一時停止") { coordinator.pauseActiveRun() }
                    .disabled(!controls.canPause)
                Button("周回を再開") { coordinator.resumeActiveRun() }
                    .disabled(!controls.canResume)
                if controls.stopAfterRunPending {
                    Text("この周回で停止予定")
                        .font(.callout)
                        .foregroundColor(.orange)
                } else {
                    Button("この周回で停止") { coordinator.sendStopAfterThisRun(true) }
                        .disabled(!controls.canStopAfterRun)
                }
            }
            if coordinator.pendingSafetyPrompt != nil {
                Button("安全確認を開く") { coordinator.reopenSafetyPrompt() }
            }
            if let note = controls.note {
                Text(note)
                    .font(.caption)
                    .foregroundColor(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color(NSColor.controlBackgroundColor)))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.red.opacity(0.35), lineWidth: 1))
    }

    private func homeTile(
        icon: String,
        tint: Color,
        title: String,
        subtitle: String,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 14) {
                Image(systemName: icon)
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(.white)
                    .frame(width: 38, height: 38)
                    .background(RoundedRectangle(cornerRadius: 9).fill(tint))

                VStack(alignment: .leading, spacing: 3) {
                    Text(title)
                        .font(.headline)
                        .foregroundColor(.primary)
                    Text(subtitle)
                        .font(.subheadline)
                        .foregroundColor(.secondary)
                        .lineLimit(2)
                }
                Spacer()
                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundColor(.secondary)
            }
            .padding(14)
            .background(
                RoundedRectangle(cornerRadius: 12)
                    .fill(Color(NSColor.controlBackgroundColor))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 12)
                    .stroke(Color.primary.opacity(0.08), lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
    }
}

/// One setup item with its status color and the button for its next action.
struct FgaSetupItemRow: View {
    let item: FgaSetupItem
    let perform: @MainActor (FgaSetupAction) -> Void

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: symbol)
                .foregroundColor(tint)
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title)
                    .font(.subheadline.bold())
                    .foregroundColor(tint)
                Text(item.detail)
                    .font(.caption)
                    .foregroundColor(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer()
            if let action = item.action {
                Button(action.label) { perform(action) }
                    .font(.caption)
            }
        }
    }

    private var tint: Color {
        switch item.status {
        case .blocked: return .red
        case .warning: return .orange
        case .info, .ready: return .secondary
        }
    }

    private var symbol: String {
        switch item.status {
        case .blocked: return "xmark.octagon.fill"
        case .warning: return "exclamationmark.triangle.fill"
        case .info: return "info.circle.fill"
        case .ready: return "checkmark.circle.fill"
        }
    }
}

struct FgaTroubleshootingView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @State private var screenCaptureOK: Bool = CGPreflightScreenCaptureAccess()
    @State private var accessibilityOK: Bool = AXIsProcessTrusted()
    @State private var mirrorRect: CGRect? = FgaOverlayController.locateIPhoneMirroringFrame()

    var body: some View {
        Form {
            Section("iPhone ミラーリング接続") {
                LabeledContent("状態") {
                    if let r = mirrorRect {
                        Text("検出済み (\(Int(r.width)) × \(Int(r.height)) pt)")
                            .foregroundColor(.green)
                    } else {
                        Text("未検出（iPhoneミラーリングを表示してください）")
                            .foregroundColor(.orange)
                    }
                }
                Button("再検出") {
                    mirrorRect = FgaOverlayController.locateIPhoneMirroringFrame()
                    coordinator.overlay.refreshMirrorWindow()
                }
            }

            Section("macOS 権限") {
                LabeledContent("画面収録権限") {
                    Text(screenCaptureOK ? "許可済み" : "未許可")
                        .foregroundColor(screenCaptureOK ? .green : .red)
                }
                if !screenCaptureOK {
                    Button("画面収録の許可をリクエスト") {
                        _ = CGRequestScreenCaptureAccess()
                        screenCaptureOK = CGPreflightScreenCaptureAccess()
                    }
                }
                LabeledContent("アクセシビリティ権限") {
                    Text(accessibilityOK ? "許可済み" : "未許可")
                        .foregroundColor(accessibilityOK ? .green : .red)
                }
                if let problem = FgaAppCoordinator.startPermissionProblem(
                    screenCapture: screenCaptureOK, accessibility: accessibilityOK
                ) {
                    Text(problem).font(.caption).textSelection(.enabled)
                }
                Button("権限を再確認") {
                    screenCaptureOK = CGPreflightScreenCaptureAccess()
                    accessibilityOK = AXIsProcessTrusted()
                }
                Button("画面収録の設定を開く") {
                    if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
                        NSWorkspace.shared.open(url)
                    }
                }
                Button("アクセシビリティの設定を開く") {
                    if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
                        NSWorkspace.shared.open(url)
                    }
                }
            }

            Section("診断ツール") {
                HStack(spacing: 10) {
                    Button("テンプレート切り出しを開く") {
                        TemplateEditor.open()
                    }
                    #if compiler(>=6.2)
                    if #available(macOS 26.0, *) {
                        Button("録画ビューアを開く") {
                            DiagnosticMovieWindow.open(root: coordinator.workspaceRoot)
                        }
                    }
                    #endif
                }
            }

            Section("ワークスペース・保存先") {
                LabeledContent("リポジトリ") {
                    Text(coordinator.workspaceRoot.path)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                }
                LabeledContent("FGA 設定フォルダ (dirRoot)") {
                    Text(coordinator.store.dirRoot.path)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                }
                LabeledContent("Rust 台帳・画像ルート") {
                    Text(coordinator.workspaceRoot.appendingPathComponent(".local").path)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle("トラブルシューティング / 権限診断")
    }
}
