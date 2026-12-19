import AppKit
import SwiftUI

struct FgaMoreOptionsView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @Binding var path: [FgaRoute]
    @StateObject private var preview = FgaFineTunePreviewModel()

    var body: some View {
        Form {
            Section("ストレージ・キャプチャ") {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("データ保存先フォルダ (dirRoot)")
                        Text(coordinator.prefs.dirRoot)
                            .font(.caption.monospaced())
                            .foregroundColor(.secondary)
                    }
                    Spacer()
                    Button("変更…") { chooseDirRoot() }
                }

                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("サポート画像管理・ガイド付き FGA 画像取込")
                        Text("抽出バージョン記録: \(coordinator.prefs.supportImagesExtractedVersion)")
                            .font(.caption)
                            .foregroundColor(.secondary)
                    }
                    Spacer()
                    Button("サポート画像を開く") {
                        SupportImages.open(root: coordinator.workspaceRoot, profile: coordinator.activeSelection?.profile)
                    }
                }

                Toggle("ドロップ画面をスクリーンショット保存 (screenshotDrops)", isOn: binding(\.screenshotDrops))
                Toggle("ウインドウ全体を未加工で保存 (screenshotDropsUnmodified)", isOn: binding(\.screenshotDropsUnmodified))
                    .disabled(!coordinator.prefs.screenshotDrops)
                Text("未加工を選ばない場合は照合に使ったゲーム領域だけを保存します。戦利品撮影と絆の撮影は別設定です。")
                    .font(.caption)
                    .foregroundColor(.secondary)
                Toggle("絆レベルアップ演出を保存 (screenshotBond)", isOn: binding(\.screenshotBond))
                VStack(alignment: .leading, spacing: 2) {
                    Toggle("周回中の画面を録画 (recordScreen)", isOn: binding(\.recordScreen))
                    FgaFineTuneCaptionText(caption: preview.caption { $0.recordingCaption })
                }
            }

            Section("周回・サポート共通設定") {
                Toggle("ストーリースキップ (storySkip)", isOn: binding(\.storySkip))
                Toggle("敗北時に自動撤退 (withdrawEnabled)", isOn: binding(\.withdrawEnabled))
                Toggle("礼装ドロップ時に停止 (stopOnCEGet)", isOn: binding(\.stopOnCEGet))
                Toggle("初回クリア報酬時に停止 (stopOnFirstClearRewards)", isOn: binding(\.stopOnFirstClearRewards))
                Toggle("AP 回復候補から聖晶石を隠す (hideSQInAPResources)", isOn: binding(\.hideSQInAPResources))
                Toggle("顔カード照合を省略 (skipServantFaceCardCheck)", isOn: binding(\.skipServantFaceCardCheck))
                Toggle("フレンド鯖を自前サーヴァント扱い (treatSupportLikeOwnServant)", isOn: binding(\.treatSupportLikeOwnServant))

                Stepper(
                    "サポート更新あたりのスワイプ数: \(coordinator.prefs.supportSwipesPerUpdate)",
                    value: binding(\.supportSwipesPerUpdate),
                    in: 1...30
                )
                Stepper(
                    "サポート最大更新回数: \(coordinator.prefs.supportMaxUpdates)",
                    value: binding(\.supportMaxUpdates),
                    in: 0...50
                )
            }

            Section("Fine-Tune（類似度・待機速度・ゲーム領域）") {
                Button {
                    path.append(.fineTune)
                } label: {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Fine-Tune 詳細パラメータ")
                            Text("類似度 \(coordinator.prefs.fineTune.minSimilarity.map { "\($0)%" } ?? "既定") / 全体待機倍率 \(coordinator.prefs.fineTune.waitMultiplier)% / 領域: \(coordinator.prefs.fineTune.gameAreaMode.label)")
                                .font(.caption)
                                .foregroundColor(.secondary)
                        }
                        Spacer()
                        Image(systemName: "chevron.right").foregroundColor(.secondary)
                    }
                }
                .buttonStyle(.plain)
            }

            Section("高度な設定・オーバーレイ") {
                VStack(alignment: .leading, spacing: 2) {
                    Toggle("認識枠のデバッグ表示 (debugMode)", isOn: binding(\.debugMode))
                    FgaFineTuneCaptionText(fixed: "debugMode")
                }
                Toggle("実行中にフローティングボタンを隠す (hidePlayButton)", isOn: binding(\.hidePlayButton))
                Toggle("アプリ起動時に自動でサービス開始 (autoStartService)", isOn: binding(\.autoStartService))
                Toggle("Home 画面にサーバー切替を表示 (showGameServer)", isOn: binding(\.showGameServer))
                Toggle("更新を確認する (checkForUpdates)", isOn: binding(\.checkForUpdates))

                Button("iPhoneミラーリング・画面収録権限の診断を開く") {
                    path.append(.troubleshooting)
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle("詳細設定（More Options）")
        .onAppear { refreshPreview() }
        .onChange(of: coordinator.prefs.recordScreen) { refreshPreview() }
    }

    private func refreshPreview() {
        preview.refresh(
            request: FgaFineTuneRequest(prefs: coordinator.prefs, config: coordinator.selectedBattleConfigForCurrentServer()),
            fgoBinary: coordinator.workspaceRoot.appendingPathComponent("target/debug/fgo"),
            workspaceRoot: coordinator.workspaceRoot
        )
    }

    private func binding<T>(_ keyPath: WritableKeyPath<FgaPrefs, T>) -> Binding<T> {
        Binding(
            get: { coordinator.prefs[keyPath: keyPath] },
            set: { next in
                coordinator.prefs[keyPath: keyPath] = next
                coordinator.persistPrefs()
            }
        )
    }

    private func chooseDirRoot() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.prompt = "保存先に設定"
        if panel.runModal() == .OK, let url = panel.url {
            coordinator.prefs.dirRoot = url.path
            coordinator.persistPrefs()
        }
    }
}

struct FgaFineTuneView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    /// The effective values of the current prefs.
    @StateObject private var preview = FgaFineTunePreviewModel()
    /// The selected battle config's calibration alone, for the custom margins.
    @StateObject private var calibration = FgaFineTunePreviewModel()

    var body: some View {
        Form {
            Section("画像認識 類似度 (%)") {
                ForEach(FgaFineTuneOverride.similarity, id: \.field) { row in
                    overrideRow(row)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Toggle("新 Wave 認識方式 (stageCounterNew)", isOn: ftBinding(\.stageCounterNew))
                        .disabled(true)
                    FgaFineTuneCaptionText(fixed: "stageCounterNew")
                }
            }

            Section("待機時間・操作速度") {
                waitRow("timing.wait_percent", value: ftBinding(\.waitMultiplier), range: 50...300, step: 5, unit: "%")
                overrideRow(FgaFineTuneOverride.skillDelay)
                waitRow("timing.before_turn_ms", value: ftBinding(\.waitBeforeTurn), range: 0...5000, step: 50, unit: "ms")
                waitRow("timing.before_cards_ms", value: ftBinding(\.waitBeforeCards), range: 0...5000, step: 100, unit: "ms")
                waitRow("timing.after_swap_ms", value: ftBinding(\.waitAfterOrderChange), range: 0...5000, step: 50, unit: "ms")
                waitRow("timing.servant_details_wait_ms", value: ftBinding(\.servantDetailsWait), range: 0...5000, step: 50, unit: "ms")
                waitRow("timing.gestures.tap_ms", value: ftBinding(\.clickWaitTime), range: 0...5000, step: 25, unit: "ms")
                waitRow("timing.gestures.swipe_ms", value: ftBinding(\.swipeWaitTime), range: 0...5000, step: 50, unit: "ms")

                fixedRow("タップ長押し時間 (clickDuration)", key: "clickDuration", value: ftBinding(\.clickDuration), range: 10...500, step: 10, unit: "ms")
                fixedRow("タップ遅延 (clickDelay)", key: "clickDelay", value: ftBinding(\.clickDelay), range: 0...500, step: 5, unit: "ms")
                fixedRow("スワイプ時間 (swipeDuration)", key: "swipeDuration", value: ftBinding(\.swipeDuration), range: 50...2000, step: 25, unit: "ms")
                fixedRow("スワイプ倍率 (swipeMultiplier)", key: "swipeMultiplier", value: ftBinding(\.swipeMultiplier), range: 50...200, step: 5, unit: "%")
            }

            Section("ゲーム領域 (Game Area)") {
                VStack(alignment: .leading, spacing: 2) {
                    Picker("領域モード (gameAreaMode)", selection: ftBinding(\.gameAreaMode)) {
                        ForEach(FgaGameAreaMode.allCases) { mode in
                            Text(mode.label).tag(mode)
                        }
                    }
                    FgaFineTuneCaptionText(caption: preview.caption { $0.gameAreaCaption() })
                }
                if coordinator.prefs.fineTune.gameAreaMode == .custom {
                    Group {
                        stepperRow("左オフセット (gameOffsetLeft)", value: ftBinding(\.gameOffsetLeft), range: 0...400, step: 2, unit: "px")
                        stepperRow("上オフセット (gameOffsetTop)", value: ftBinding(\.gameOffsetTop), range: 0...400, step: 2, unit: "px")
                        stepperRow("右オフセット (gameOffsetRight)", value: ftBinding(\.gameOffsetRight), range: 0...400, step: 2, unit: "px")
                        stepperRow("下オフセット (gameOffsetBottom)", value: ftBinding(\.gameOffsetBottom), range: 0...400, step: 2, unit: "px")
                    }
                    .disabled(calibratedMargins == nil)
                    Button("現在のキャリブレーションから読み込む") {
                        guard let margins = calibratedMargins else { return }
                        coordinator.prefs.fineTune.gameOffsetLeft = margins[0]
                        coordinator.prefs.fineTune.gameOffsetTop = margins[1]
                        coordinator.prefs.fineTune.gameOffsetRight = margins[2]
                        coordinator.prefs.fineTune.gameOffsetBottom = margins[3]
                        coordinator.persistPrefs()
                    }
                    .disabled(calibratedMargins == nil)
                }
            }

            Section {
                Button("Fine-Tune をすべてデフォルトに戻す", role: .destructive) {
                    coordinator.prefs.fineTune = .defaults
                    coordinator.persistPrefs()
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle("Fine-Tune")
        .onAppear { refreshPreview() }
        .onChange(of: coordinator.prefs.fineTune) { refreshPreview() }
    }

    /// The margins of the selected config's base calibration, when it has one.
    private var calibratedMargins: [Int]? {
        guard !calibration.failed, let area = calibration.report?.gameArea,
              area.source == "base", let margins = area.margins, margins.count == 4 else { return nil }
        return margins
    }

    private func refreshPreview() {
        let request = FgaFineTuneRequest(prefs: coordinator.prefs, config: coordinator.selectedBattleConfigForCurrentServer())
        var base = request
        base.gameArea = nil
        let fgo = coordinator.workspaceRoot.appendingPathComponent("target/debug/fgo")
        preview.refresh(request: request, fgoBinary: fgo, workspaceRoot: coordinator.workspaceRoot)
        calibration.refresh(request: base, fgoBinary: fgo, workspaceRoot: coordinator.workspaceRoot)
    }

    /// Off leaves the engine default; on writes the value to the YAML.
    private func overrideRow(_ row: FgaFineTuneOverride) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(row.title)
                Spacer()
                Toggle("上書き", isOn: Binding(
                    get: { coordinator.prefs.fineTune[keyPath: row.keyPath] != nil },
                    set: { on in
                        row.set(on, in: &coordinator.prefs.fineTune)
                        coordinator.persistPrefs()
                    }
                ))
                .toggleStyle(.checkbox)
            }
            if let value = coordinator.prefs.fineTune[keyPath: row.keyPath] {
                stepperRow("上書きする値", value: Binding(
                    get: { value },
                    set: { next in
                        coordinator.prefs.fineTune[keyPath: row.keyPath] = next
                        coordinator.persistPrefs()
                    }
                ), range: row.range, step: row.step, unit: row.unit)
            }
            FgaFineTuneCaptionText(caption: preview.caption { row.caption(in: $0) })
        }
    }

    /// `field` is the adapter field; its last part is the timing key.
    private func waitRow(_ field: String, value: Binding<Int>, range: ClosedRange<Int>, step: Int, unit: String) -> some View {
        let key = String(field.split(separator: ".").last ?? "")
        return VStack(alignment: .leading, spacing: 2) {
            stepperRow(FgaFineTuneSettings.title(for: field), value: value, range: range, step: step, unit: unit)
            FgaFineTuneCaptionText(caption: preview.caption { $0.timingCaption(key) })
        }
    }

    /// A saved-only or OS-replaced value: kept in prefs.json, not editable.
    private func fixedRow(_ title: String, key: String, value: Binding<Int>, range: ClosedRange<Int>, step: Int, unit: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            stepperRow(title, value: value, range: range, step: step, unit: unit)
                .disabled(true)
            FgaFineTuneCaptionText(fixed: key)
        }
    }

    private func ftBinding<T>(_ keyPath: WritableKeyPath<FgaFineTunePrefs, T>) -> Binding<T> {
        Binding(
            get: { coordinator.prefs.fineTune[keyPath: keyPath] },
            set: { next in
                coordinator.prefs.fineTune[keyPath: keyPath] = next
                coordinator.persistPrefs()
            }
        )
    }

    private func stepperRow(
        _ title: String,
        value: Binding<Int>,
        range: ClosedRange<Int>,
        step: Int = 1,
        unit: String
    ) -> some View {
        Stepper(value: value, in: range, step: step) {
            HStack {
                Text(title)
                Spacer()
                Text("\(value.wrappedValue) \(unit)")
                    .monospacedDigit()
                    .foregroundColor(.secondary)
            }
        }
    }
}

/// A setting's category label and what the engine does with it. A value that
/// cannot be applied or checked is red.
private struct FgaFineTuneCaptionText: View {
    let caption: FgaFineTuneCaption

    init(caption: FgaFineTuneCaption) {
        self.caption = caption
    }

    init(fixed key: String) {
        caption = FgaFineTuneSettings.fixed[key] ?? FgaFineTuneSettings.unavailableCaption
    }

    var body: some View {
        Text("［\(caption.category.label)］\(caption.text)")
            .font(.caption2)
            .foregroundColor(caption.category == .unsupported ? .red : .secondary)
            .fixedSize(horizontal: false, vertical: true)
    }
}

private extension FgaFineTunePreviewModel {
    /// Nothing is shown as effective until the adapter has answered.
    func caption(_ make: (FgaFineTuneReport) -> FgaFineTuneCaption) -> FgaFineTuneCaption {
        guard !failed, let report else { return FgaFineTuneSettings.unavailableCaption }
        return make(report)
    }
}
