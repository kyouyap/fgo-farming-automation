import AppKit
import SwiftUI

struct FgaMoreOptionsView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @Binding var path: [FgaRoute]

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
                Toggle("周回中の画面を録画 (recordScreen)", isOn: binding(\.recordScreen))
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
                Toggle("認識枠のデバッグ表示 (debugMode)", isOn: binding(\.debugMode))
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

    var body: some View {
        Form {
            Section("画像認識 類似度 (%)") {
                stepperRow("基本類似度 (minSimilarity)", value: ftOverride(\.minSimilarity, unset: 50), range: 50...99, unit: "%")
                stepperRow("凸判定類似度 (mlbSimilarity)", value: ftOverride(\.mlbSimilarity, unset: 50), range: 50...99, unit: "%")
                stepperRow("Wave 表示類似度 (stageCounterSimilarity)", value: ftOverride(\.stageCounterSimilarity, unset: 50), range: 50...99, unit: "%")
                stepperRow("宝具カード色類似度 (npCardTypeSimilarity)", value: ftOverride(\.npCardTypeSimilarity, unset: 50), range: 50...99, unit: "%")
                stepperRow("宝具検出類似度 (npCardDetectionSimilarity)", value: ftOverride(\.npCardDetectionSimilarity, unset: 50), range: 50...99, unit: "%")
                VStack(alignment: .leading, spacing: 2) {
                    Toggle("新 Wave 認識方式 (stageCounterNew)", isOn: ftBinding(\.stageCounterNew))
                    Text("設定保存のみ（Rust エンジンは既定の Wave 認識を使用）")
                        .font(.caption2).foregroundColor(.secondary)
                }
            }

            Section("待機時間・操作速度") {
                stepperRow("全体待機倍率 (waitMultiplier)", value: ftBinding(\.waitMultiplier), range: 50...300, step: 5, unit: "%")
                stepperRow("スキル使用後待機 (skillDelay)", value: ftOverride(\.skillDelay, unset: 0), range: 0...5000, step: 50, unit: "ms")
                stepperRow("ターン開始前待機 (waitBeforeTurn)", value: ftBinding(\.waitBeforeTurn), range: 0...5000, step: 50, unit: "ms")
                stepperRow("カード選択前待機 (waitBeforeCards)", value: ftBinding(\.waitBeforeCards), range: 0...5000, step: 100, unit: "ms")
                stepperRow("オダチェン後待機 (waitAfterOrderChange)", value: ftBinding(\.waitAfterOrderChange), range: 0...5000, step: 50, unit: "ms")
                stepperRow("サーヴァント詳細待機 (servantDetailsWait)", value: ftBinding(\.servantDetailsWait), range: 0...5000, step: 50, unit: "ms")
                stepperRow("タップ後待機 (clickWaitTime)", value: ftBinding(\.clickWaitTime), range: 0...5000, step: 25, unit: "ms")
                stepperRow("スワイプ後待機 (swipeWaitTime)", value: ftBinding(\.swipeWaitTime), range: 0...5000, step: 50, unit: "ms")

                VStack(alignment: .leading, spacing: 6) {
                    stepperRow("タップ長押し時間 (clickDuration)", value: ftBinding(\.clickDuration), range: 10...500, step: 10, unit: "ms")
                    stepperRow("タップ遅延 (clickDelay)", value: ftBinding(\.clickDelay), range: 0...500, step: 5, unit: "ms")
                    stepperRow("スワイプ時間 (swipeDuration)", value: ftBinding(\.swipeDuration), range: 50...2000, step: 25, unit: "ms")
                    stepperRow("スワイプ倍率 (swipeMultiplier)", value: ftBinding(\.swipeMultiplier), range: 50...200, step: 5, unit: "%")
                    Text("上記4項目は Android FGA 設定互換のため保存されます（macOS ミラーリング送信は Rust エンジンの既定制御を使用）。")
                        .font(.caption2).foregroundColor(.secondary)
                }
            }

            Section("ゲーム領域 (Game Area)") {
                Picker("領域モード (gameAreaMode)", selection: ftBinding(\.gameAreaMode)) {
                    ForEach(FgaGameAreaMode.allCases) { mode in
                        Text(mode.label).tag(mode)
                    }
                }
                if coordinator.prefs.fineTune.gameAreaMode == .custom {
                    stepperRow("左オフセット (gameOffsetLeft)", value: ftBinding(\.gameOffsetLeft), range: 0...400, step: 2, unit: "px")
                    stepperRow("上オフセット (gameOffsetTop)", value: ftBinding(\.gameOffsetTop), range: 0...400, step: 2, unit: "px")
                    stepperRow("右オフセット (gameOffsetRight)", value: ftBinding(\.gameOffsetRight), range: 0...400, step: 2, unit: "px")
                    stepperRow("下オフセット (gameOffsetBottom)", value: ftBinding(\.gameOffsetBottom), range: 0...400, step: 2, unit: "px")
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

    /// Shows `unset` while the engine default applies; a step sets an override.
    private func ftOverride(_ keyPath: WritableKeyPath<FgaFineTunePrefs, Int?>, unset: Int) -> Binding<Int> {
        Binding(
            get: { coordinator.prefs.fineTune[keyPath: keyPath] ?? unset },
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
