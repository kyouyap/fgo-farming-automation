import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct FgaStartDialogView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @State private var selectedMode: FgaScriptMode = .battle

    private var server: FgaGameServer { coordinator.prefs.gameServer }

    private var serverConfigs: [FgaBattleConfig] {
        coordinator.configs.filter { $0.server == nil || $0.server == server }
    }

    private var visibleApples: [FgaRefillResource] {
        FgaRefillResource.allCases.filter { res in
            !(res == .sq && coordinator.prefs.hideSQInAPResources)
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            // Header with AutoDetect mode badge & manual scriptMode picker
            HStack {
                Text("スクリプト設定")
                    .font(.headline)
                Spacer()
                Picker("モード", selection: $selectedMode) {
                    ForEach(FgaScriptMode.allCases) { mode in
                        Text(mode.label).tag(mode)
                    }
                }
                .pickerStyle(.menu)
                .frame(width: 210)
            }
            .padding(14)

            let summary = self.summary
            VStack(alignment: .leading, spacing: 2) {
                Label(summary.headline, systemImage: summary.isManualChoice ? "hand.tap" : "checkmark.seal")
                    .font(.subheadline.bold())
                    .foregroundColor(summary.isManualChoice ? .orange : .primary)
                if let detail = summary.detail {
                    Text(detail)
                        .font(.caption)
                        .foregroundColor(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 14)
            .padding(.bottom, 10)

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    switch selectedMode {
                    case .battle:
                        battleModeSection
                    case .friendGacha:
                        friendGachaSection
                    case .lottery:
                        lotterySection
                    case .giftBox:
                        giftBoxSection
                    case .servantEnhancement:
                        servantEnhancementSection
                    case .skillUpgrade:
                        skillUpgradeSection
                    case .ceBomb:
                        ceBombSection
                    case .supportImageMaker:
                        supportImageMakerSection
                    }
                }
                .padding(14)
            }

            Divider()

            if !summary.blockers.isEmpty || !summary.warnings.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(summary.blockers) { item in
                        FgaSetupItemRow(item: item, perform: coordinator.perform)
                    }
                    ForEach(summary.warnings) { item in
                        FgaSetupItemRow(item: item, perform: coordinator.perform)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.top, 10)
            }

            HStack {
                Button("キャンセル") {
                    coordinator.overlay.dismissDialog()
                    coordinator.overlay.setState(.idle)
                }
                Spacer()
                Button("OK（開始）") {
                    coordinator.prefs.scriptMode = selectedMode
                    coordinator.persistPrefs()
                    startSelectedMode()
                }
                .buttonStyle(.borderedProminent)
                .disabled(!summary.canStart)
            }
            .padding(14)
        }
        .onAppear {
            selectedMode = coordinator.lastDetectedMode
        }
    }

    /// The config the server has selected; tapping a row saves a new selection.
    private var activeBattleConfig: FgaBattleConfig? {
        coordinator.selectedBattleConfigForCurrentServer()
    }

    private var missingMaterialSelection: Bool {
        FgaStartDialog.missingMaterialSelection(
            config: activeBattleConfig, refill: coordinator.prefs.serverPrefs(for: server).refill)
    }

    private var summary: FgaStartDialogSummary {
        FgaStartDialog.summary(
            detection: coordinator.lastDetection,
            selected: selectedMode,
            facts: coordinator.setupFacts,
            selectedConfigId: activeBattleConfig?.id,
            materialsMissing: missingMaterialSelection)
    }

    @ViewBuilder
    private var battleModeSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("Battle Config（\(server.label)）").font(.subheadline.bold())
                Spacer()
                Button("本体で編集") {
                    if let id = activeBattleConfig?.id {
                        coordinator.openBattleConfigInMain(id)
                    } else {
                        coordinator.perform(.openBattleConfigs)
                    }
                }
                .buttonStyle(.borderless)
                .font(.caption)
            }

            if serverConfigs.isEmpty {
                Text("周回設定がまだありません。本体ウィンドウから新規作成または既存 YAML を取り込んでください。")
                    .font(.caption)
                    .foregroundColor(.secondary)
            } else {
                ForEach(serverConfigs) { cfg in
                    Button {
                        coordinator.selectBattleConfig(cfg.id)
                    } label: {
                        HStack {
                            Image(systemName: cfg.id == activeBattleConfig?.id ? "largecircle.fill.circle" : "circle")
                                .foregroundColor(.accentColor)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(cfg.name).font(.subheadline).foregroundColor(.primary)
                                if !cfg.skillCommand.isEmpty {
                                    Text(cfg.skillCommand).font(.caption2.monospaced()).foregroundColor(.secondary).lineLimit(1)
                                }
                            }
                            Spacer()
                        }
                        .padding(6)
                        .background(RoundedRectangle(cornerRadius: 6).fill(Color(NSColor.controlBackgroundColor)))
                    }
                    .buttonStyle(.plain)
                }
            }
        }

        Divider()

        // AP Refill (PerServerConfigPrefsCore + RefillPrefsCore)
        VStack(alignment: .leading, spacing: 8) {
            Text("AP 回復（Refill）").font(.subheadline.bold())
            ForEach(visibleApples) { res in
                let isEnabled = Binding<Bool>(
                    get: { coordinator.prefs.serverPrefs(for: server).refill.resources.contains(res) },
                    set: { on in
                        var sp = coordinator.prefs.serverPrefs(for: server)
                        if on {
                            if !sp.refill.resources.contains(res) { sp.refill.resources.append(res) }
                            sp.selectedApple = res
                        } else {
                            sp.refill.resources.removeAll { $0 == res }
                        }
                        coordinator.prefs.setServerPrefs(sp, for: server)
                        coordinator.persistPrefs()
                    }
                )
                let countBinding = Binding<Int>(
                    get: { coordinator.prefs.serverPrefs(for: server).count(for: res) },
                    set: { next in
                        var sp = coordinator.prefs.serverPrefs(for: server)
                        sp.setCount(next, for: res)
                        coordinator.prefs.setServerPrefs(sp, for: server)
                        coordinator.persistPrefs()
                    }
                )
                HStack {
                    Toggle(res.label, isOn: isEnabled)
                    Spacer()
                    Stepper(value: countBinding, in: 0...999) {
                        Text("\(countBinding.wrappedValue)個").monospacedDigit()
                    }
                    .frame(width: 130)
                }
            }

            Toggle("自然回復を待つ (waitAPRegen)", isOn: Binding(
                get: { coordinator.prefs.serverPrefs(for: server).waitAPRegen },
                set: { next in
                    var sp = coordinator.prefs.serverPrefs(for: server)
                    sp.waitAPRegen = next
                    coordinator.prefs.setServerPrefs(sp, for: server)
                    coordinator.persistPrefs()
                }
            ))
        }

        Divider()

        // Stop Conditions
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("停止条件").font(.subheadline.bold())
                Spacer()
                Button("すべてリセット") {
                    coordinator.resetStopLimits()
                }
                .buttonStyle(.borderless)
                .font(.caption)
                .disabled(coordinator.prefs.serverPrefs(for: server).refill.limitsAreDefault)
            }
            HStack {
                Toggle("周回数上限", isOn: refillBinding(\.shouldLimitRuns))
                Spacer()
                if coordinator.prefs.serverPrefs(for: server).refill.shouldLimitRuns {
                    Stepper("\(coordinator.prefs.serverPrefs(for: server).refill.limitRuns)周", value: refillBinding(\.limitRuns), in: 1...9999)
                        .frame(width: 140)
                }
            }
            HStack {
                Toggle("追跡素材の合計で停止", isOn: refillBinding(\.shouldLimitMats))
                Spacer()
                if coordinator.prefs.serverPrefs(for: server).refill.shouldLimitMats {
                    Stepper("\(coordinator.prefs.serverPrefs(for: server).refill.limitMats)個", value: refillBinding(\.limitMats), in: 1...999)
                        .frame(width: 140)
                }
            }
            .disabled(activeBattleConfig?.lootSource == .legacy)
            HStack {
                Toggle("星5礼装の枚数で停止", isOn: refillBinding(\.shouldLimitCEs))
                Spacer()
                if coordinator.prefs.serverPrefs(for: server).refill.shouldLimitCEs {
                    Stepper("\(coordinator.prefs.serverPrefs(for: server).refill.limitCEs)枚", value: refillBinding(\.limitCEs), in: 1...99)
                        .frame(width: 140)
                }
            }
            .disabled(activeBattleConfig?.lootSource == .legacy)
            if missingMaterialSelection {
                Text("「本体で編集」から追跡素材を1つ以上選んでください。")
                    .font(.caption)
                    .foregroundColor(.orange)
            }
            let mode = activeBattleConfig?.lootSource ?? .automatic
            Text("戦利品の設定元：\(mode.label)")
                .font(.caption)
            if mode == .legacy {
                Text("選択中の周回はベースYAMLの追跡・上限・撮影で動きます。GUIの戦利品設定は適用されません。")
                    .font(.caption)
                    .foregroundColor(.secondary)
            } else if mode == .automatic && activeBattleConfig?.macBinding?.baseYamlPath != nil {
                Text("既存のYAMLにも戦利品設定がある場合は保護します。両方に設定がある場合は、周回設定で設定元を選ぶまで開始しません。")
                    .font(.caption)
                    .foregroundColor(.secondary)
            } else {
                Text("GUIの素材・上限・撮影を使い、基礎YAMLからは照合用の設定だけ引き継ぎます。")
                    .font(.caption)
                    .foregroundColor(.secondary)
            }
        }
    }

    @ViewBuilder
    private var friendGachaSection: some View {
        Text("フレンドポイント召喚").font(.subheadline.bold())
        Toggle("召喚回数を制限する (shouldLimitFP)", isOn: prefBinding(\.shouldLimitFP))
        if coordinator.prefs.shouldLimitFP {
            Stepper("召喚回数上限: \(coordinator.prefs.limitFP)回", value: prefBinding(\.limitFP), in: 1...9999)
        }
        panelBindingSummary(for: .friendGacha)
    }

    @ViewBuilder
    private var lotterySection: some View {
        Text("ボックス抽選").font(.subheadline.bold())
        Toggle("プレボ満杯時に種火を自動受取 (receiveEmbersWhenGiftBoxFull)", isOn: prefBinding(\.receiveEmbersWhenGiftBoxFull))
        panelBindingSummary(for: .lottery)
    }

    @ViewBuilder
    private var giftBoxSection: some View {
        Text("プレゼントボックス種火受取").font(.subheadline.bold())
        Stepper("金種火まとめ数上限 (maxGoldEmberSetSize): \(coordinator.prefs.maxGoldEmberSetSize)", value: prefBinding(\.maxGoldEmberSetSize), in: 1...20)
        Stepper("合計受取数上限 (maxGoldEmberTotalCount): \(coordinator.prefs.maxGoldEmberTotalCount)", value: prefBinding(\.maxGoldEmberTotalCount), in: 1...999)
        panelBindingSummary(for: .giftBox)
    }

    @ViewBuilder
    private var servantEnhancementSection: some View {
        Text("サーヴァントレベル強化").font(.subheadline.bold())
        Toggle("レベルMAX時に霊基再臨へ移動 (shouldRedirectAscension)", isOn: Binding(
            get: { coordinator.prefs.servantEnhancement.shouldRedirectAscension },
            set: { next in
                coordinator.prefs.servantEnhancement.shouldRedirectAscension = next
                if next { coordinator.prefs.servantEnhancement.shouldRedirectGrail = false }
                coordinator.persistPrefs()
            }
        ))
        Toggle("霊基再臨を自動実行 (shouldPerformAscension)", isOn: Binding(
            get: { coordinator.prefs.servantEnhancement.shouldPerformAscension },
            set: { next in
                coordinator.prefs.servantEnhancement.shouldPerformAscension = next
                coordinator.persistPrefs()
            }
        ))
        Toggle("最終上限時に聖杯転臨へ移動 (shouldRedirectGrail)", isOn: Binding(
            get: { coordinator.prefs.servantEnhancement.shouldRedirectGrail },
            set: { next in
                coordinator.prefs.servantEnhancement.shouldRedirectGrail = next
                if next { coordinator.prefs.servantEnhancement.shouldRedirectAscension = false }
                coordinator.persistPrefs()
            }
        ))
        panelBindingSummary(for: .servantEnhancement)
    }

    @ViewBuilder
    private var skillUpgradeSection: some View {
        Text("スキル強化").font(.subheadline.bold())
        Text("現在のスキルLv読取と目標Lv設定は開始後の確認モーダル（panel-action --read-skills）で実行します。")
            .font(.caption)
            .foregroundColor(.secondary)
        panelBindingSummary(for: .skillUpgrade)
    }

    @ViewBuilder
    private var ceBombSection: some View {
        Text("概念礼装強化（CE Bomb）").font(.subheadline.bold())
        Picker("素材レアリティ上限 (ceBombTargetRarity)", selection: prefBinding(\.ceBombTargetRarity)) {
            Text("★1 のみ").tag(1)
            Text("★1〜★2").tag(2)
        }
        .pickerStyle(.segmented)
        panelBindingSummary(for: .ceBomb)
    }

    @ViewBuilder
    private var supportImageMakerSection: some View {
        Text("サポート画像切り出し（Support Image Maker）").font(.subheadline.bold())
        Text("OK を押すと現在のサポート画面または保存画像からサーヴァント・礼装・フレンド名を切り出す画面を開きます。")
            .font(.caption)
            .foregroundColor(.secondary)
    }

    private func panelBindingSummary(for mode: FgaScriptMode) -> some View {
        let key = mode.panelBindingKey ?? ""
        let bound = coordinator.prefs.panelBindings[key] ?? ""
        return VStack(alignment: .leading, spacing: 4) {
            Divider()
            HStack {
                Text(bound.isEmpty ? "ベースパネル YAML: 未紐付け" : "紐付け済み: \(URL(fileURLWithPath: bound).lastPathComponent)")
                    .font(.caption)
                    .foregroundColor(bound.isEmpty ? .orange : .secondary)
                Spacer()
                Button("YAML を選ぶ…") {
                    choosePanelYAML(for: key)
                }
                .font(.caption)
            }
        }
    }

    private func choosePanelYAML(for key: String) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.directoryURL = coordinator.workspaceRoot.appendingPathComponent(".local")
        panel.allowedContentTypes = [UTType(filenameExtension: "yaml") ?? .plainText, UTType(filenameExtension: "yml") ?? .plainText]
        if panel.runModal() == .OK, let url = panel.url {
            coordinator.prefs.panelBindings[key] = url.path
            coordinator.persistPrefs()
        }
    }

    private func startSelectedMode() {
        if selectedMode == .battle {
            if let cfg = activeBattleConfig {
                coordinator.launchBattle(config: cfg)
            }
        } else {
            coordinator.launchPanelMode(selectedMode)
        }
    }

    private func prefBinding<T>(_ keyPath: WritableKeyPath<FgaPrefs, T>) -> Binding<T> {
        Binding(
            get: { coordinator.prefs[keyPath: keyPath] },
            set: { next in
                coordinator.prefs[keyPath: keyPath] = next
                coordinator.persistPrefs()
            }
        )
    }

    private func refillBinding<T>(_ keyPath: WritableKeyPath<FgaRefillPrefs, T>) -> Binding<T> {
        Binding(
            get: { coordinator.prefs.serverPrefs(for: server).refill[keyPath: keyPath] },
            set: { next in
                var sp = coordinator.prefs.serverPrefs(for: server)
                sp.refill[keyPath: keyPath] = next
                coordinator.prefs.setServerPrefs(sp, for: server)
                coordinator.persistPrefs()
            }
        )
    }
}

// MARK: - On-Demand Modal #1: Pause / Stop Summary

struct FgaPauseSummaryModal: View {
    @ObservedObject var coordinator: FgaAppCoordinator

    var body: some View {
        let controls = coordinator.runControls
        VStack(alignment: .leading, spacing: 14) {
            if let snap = coordinator.activeSnapshot {
                Text(snap.quest.isEmpty ? "周回状況" : snap.quest)
                    .font(.headline)
                HStack(spacing: 16) {
                    statBox(label: "勝利", value: "\(snap.wins)")
                    statBox(label: "出撃", value: "\(snap.departures)")
                    statBox(label: "状態", value: snap.state)
                }
                Text(snap.detail)
                    .font(.callout)
                    .foregroundColor(.secondary)

                if controls.stopAfterRunPending {
                    Text("この周回で停止予定")
                        .font(.callout)
                        .foregroundColor(.orange)
                } else if controls.canStopAfterRun {
                    Button("この周回で停止") { coordinator.sendStopAfterThisRun(true) }
                }
                if let note = controls.note {
                    Text(note)
                        .font(.caption)
                        .foregroundColor(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else if let msg = coordinator.summaryMessage {
                Text(msg).font(.callout)
            }

            Spacer()

            HStack {
                if controls.canPause {
                    Button("一時停止") { coordinator.pauseActiveRun() }
                }
                if controls.canResume {
                    Button("再開する") {
                        coordinator.resumeActiveRun()
                        coordinator.overlay.dismissDialog()
                    }
                    .buttonStyle(.borderedProminent)
                }
                Spacer()
                if controls.canStop {
                    Button("今すぐ停止", role: .destructive) {
                        coordinator.stopActiveRun()
                        coordinator.overlay.dismissDialog()
                    }
                }
                Button("閉じる") {
                    coordinator.overlay.dismissDialog()
                    if coordinator.overlay.state == .summary {
                        coordinator.overlay.setState(.idle)
                    }
                }
            }
        }
        .padding(18)
    }

    private func statBox(label: String, value: String) -> some View {
        VStack(spacing: 2) {
            Text(value).font(.title3.bold().monospacedDigit())
            Text(label).font(.caption).foregroundColor(.secondary)
        }
        .frame(maxWidth: .infinity)
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 8).fill(Color(NSColor.controlBackgroundColor)))
    }
}

// MARK: - On-Demand Modal #2: Safety Confirmation (Quartz / Command Spell / Departure)

struct FgaSafetyConfirmationModal: View {
    @ObservedObject var coordinator: FgaAppCoordinator

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            if let item = coordinator.pendingSafetyPrompt, let prompt = item.snapshot.confirmation {
                let answered = coordinator.answeredSafetyChallenge == prompt.challenge
                Label(prompt.kind.approval.heading, systemImage: "exclamationmark.triangle.fill")
                    .font(.headline)
                    .foregroundColor(.orange)
                Text(prompt.kind.title).font(.subheadline.bold())
                Text(prompt.kind.approval.detail).font(.callout).foregroundColor(.secondary)
                if answered {
                    Text("回答を送信しました。周回エンジンの処理を待っています。")
                        .font(.caption)
                        .foregroundColor(.secondary)
                }
                if !coordinator.safetyPromptError.isEmpty {
                    Text(coordinator.safetyPromptError)
                        .font(.caption)
                        .foregroundColor(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer()
                HStack {
                    Button("却下して停止", role: .destructive) {
                        coordinator.answerSafetyPrompt(approve: false)
                    }
                    .disabled(answered)
                    Spacer()
                    Button(prompt.kind.approval.button) {
                        coordinator.answerSafetyPrompt(approve: true)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(answered)
                }
            } else {
                Text("確認待ちはありません。").foregroundColor(.secondary)
                Button("閉じる") { coordinator.overlay.dismissDialog() }
            }
        }
        .padding(18)
    }
}

// MARK: - On-Demand Modal #4: Unresolved Run Resume / Settle

struct FgaUnresolvedRunModal: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @State private var departed: Bool?
    @State private var victory: Bool?
    @State private var stock: String = ""
    @State private var addedFruit: String = ""
    @State private var addedCount: String = ""
    @State private var approveBudget = false
    @State private var outsideBattle = false
    @State private var chosenPosition: String = ""
    @State private var sameQuestVerified = false

    private var busy: Bool { coordinator.settlingRun || coordinator.checkingResultsResume }

    private var stockNumber: Int? {
        let text = stock.trimmingCharacters(in: .whitespacesAndNewlines)
        return UInt32(text).map(Int.init)
    }

    var body: some View {
        ScrollView {
        VStack(alignment: .leading, spacing: 12) {
            if let item = coordinator.pendingUnresolved {
                let open = item.snapshot.unresolved
                Text(open?.needsInput == true ? "周回が停止しました。実機の表示を確認してください" : "停止した周回を再開")
                    .font(.headline)
                Text("\(item.snapshot.quest) / \(item.snapshot.wins)勝・出撃\(item.snapshot.departures)回")
                    .font(.caption)
                    .foregroundColor(.secondary)
                Text(item.snapshot.detail).font(.callout)
                Text(RecoveryGuidance.next(item.snapshot.stopKind ?? "")).font(.caption)
                if let screen = item.snapshot.stoppedScreen {
                    Text("停止時に記録した画面: \(screen == "refill" ? "連続出撃のAP不足" : "経験値リザルト")").font(.caption)
                }
                ForEach(item.snapshot.budgets ?? []) { budget in
                    Text("\(budget.label)：消費確定 \(budget.confirmed.map { String($0) } ?? "—") / 予約 \(budget.reserved.map { String($0) } ?? "—") / 残り \(budget.left) / 上限 \(budget.limit)")
                        .font(.caption.monospacedDigit())
                }
                if let kinds = item.snapshot.extendableFruits, !kinds.isEmpty {
                    Picker("追加するリンゴの種類", selection: $addedFruit) {
                        Text("選択してください").tag("")
                        ForEach(kinds, id: \.self) { kind in
                            Text(Budget(kind: kind, left: 0, limit: 0).label).tag(kind)
                        }
                    }
                    TextField("追加する個数（1〜999、所持数ではありません）", text: $addedCount)
                        .textFieldStyle(.roundedBorder)
                    Toggle("表示の上限とは別に、この個数までの追加を許可する", isOn: $approveBudget)
                    Button("追加予算を保存（ここでは操作しない）") {
                        if let count = UInt32(addedCount) {
                            coordinator.editStoppedRun(snapshot: item.snapshot, selection: item.selection,
                                                       fruit: addedFruit, count: count)
                        }
                        approveBudget = false
                    }
                    .disabled(busy || !approveBudget || !kinds.contains(addedFruit)
                              || !(1...999).contains(UInt32(addedCount) ?? 0))
                }

                if let fruit = open?.fruitLabel {
                    Text("同じ回復を二度押さないよう、ゲームに表示された残数を入力してください。ここで回復は行いません。")
                        .font(.caption)
                    TextField("\(fruit)の現在の所持数（数字）", text: $stock)
                        .textFieldStyle(.roundedBorder)
                }
                if open?.support == true {
                    Picker("直前のサポート選択", selection: $departed) {
                        Text("確認して選択").tag(nil as Bool?)
                        Text("出撃した").tag(true as Bool?)
                        Text("出撃していない").tag(false as Bool?)
                    }
                }
                if open?.battle == true || (open?.support == true && departed == true) {
                    Picker("戦闘結果", selection: $victory) {
                        Text("確認して選択").tag(nil as Bool?)
                        Text("勝利した").tag(true as Bool?)
                        Text("中断・敗北した").tag(false as Bool?)
                    }
                }
                if open?.battle == true && open?.support == false && open?.loot == false
                    && open?.spell == false && open?.fruit == nil && victory == nil {
                    Toggle("実機で戦闘画面を抜けたことを確認した", isOn: $outsideBattle)
                    Button("勝敗不明のまま終了") {
                        coordinator.editStoppedRun(snapshot: item.snapshot, selection: item.selection, closeUnknown: true)
                    }.disabled(!outsideBattle || busy)
                }
                if !item.snapshot.recoveryOptions.isEmpty && open?.fruit == nil && open?.spell != true {
                    let candidates = item.snapshot.recoveryOptions.filter { mode in
                        open?.needsInput != true || (open?.battle == true && mode == "results")
                            || ((open?.battle == true || open?.support == true) && mode == "battle")
                    }
                    if !candidates.isEmpty {
                        Picker("今表示している、同じクエストの画面", selection: $chosenPosition) {
                            Text("選択してください").tag("")
                            ForEach(candidates, id: \.self) { mode in
                                Text(RecoveryGuidance.modeLabel(mode)).tag(mode)
                            }
                        }
                        if chosenPosition == "refill" {
                            Toggle("同じクエストの連続出撃で出たAP不足画面だと確認した", isOn: $sameQuestVerified)
                            Text("AP不足ダイアログだけではクエスト名を判別できません。").font(.caption)
                        }
                        Text("連続サポートは選ぶと即出撃する場合があります。起動時に現在画面を再確認します。")
                            .font(.caption)
                        Button("選んだ位置から再開") {
                            coordinator.resumePosition(chosenPosition, snapshot: item.snapshot, selection: item.selection)
                        }.disabled(!candidates.contains(chosenPosition) || busy
                                   || (chosenPosition == "refill" && !sameQuestVerified))
                    }
                }
                if let open, !open.closingNote.isEmpty {
                    Text(open.closingNote).font(.caption).foregroundColor(.orange)
                }
                if !coordinator.settlementError.isEmpty {
                    Text(coordinator.settlementError).font(.caption).foregroundColor(.red)
                }
                Spacer()

                HStack {
                    Button("入力せず閉じる（停止のまま）") {
                        coordinator.overlay.dismissDialog()
                        coordinator.overlay.setState(.idle)
                    }
                    .disabled(coordinator.settlingRun || coordinator.checkingResultsResume)
                    Spacer()
                    if let open, open.canSettleStockAndResume {
                        Button(coordinator.settlingRun ? "確認中…" : "照合して再開") {
                            coordinator.settleUnresolvedRun(snapshot: item.snapshot, selection: item.selection,
                                departed: nil, victory: nil, stock: stockNumber, close: false)
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(stockNumber == nil || coordinator.settlingRun)
                    } else if open?.needsInput == true {
                        Button("照合して終了") {
                            coordinator.settleUnresolvedRun(snapshot: item.snapshot, selection: item.selection,
                                departed: departed, victory: victory, stock: stockNumber, close: true)
                        }
                        .disabled(coordinator.settlingRun)
                    } else if open != nil {
                        Button("この実行を終了", role: .destructive) {
                            coordinator.settleUnresolvedRun(snapshot: item.snapshot, selection: item.selection,
                                departed: nil, victory: nil, stock: nil, close: true)
                        }.disabled(busy)

                    }
                }
                if open?.canSettleStockAndResume == true {
                    Text("続ける場合は、入力したら、ゲームを同じクエストのサポート選択に戻してから「照合して再開」を押してください。設定と残りの回復上限を引き継ぎます。")
                        .font(.caption)
                        .foregroundColor(.secondary)
                }
            }
        }
        .padding(18)
        }
    }
}

// MARK: - On-Demand Modal #5: Lightweight macBinding & Missing Template/Panel Picker

struct FgaBindingGateModal: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    @State private var partyKeyInput: String = ""
    @State private var apCostInput: Int = 40
    @State private var baseYamlPathInput: String = ""
    @State private var catalogParties: [String] = []

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("実行前に紐付けが必要です").font(.headline)

            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(coordinator.pendingGates) { item in
                        VStack(alignment: .leading, spacing: 2) {
                            Text("• \(item.title)").font(.subheadline.bold()).foregroundColor(.orange)
                            Text(item.detail).font(.caption).foregroundColor(.secondary)
                        }
                    }
                }
            }
            .frame(maxHeight: 130)

            Divider()

            if coordinator.gatedConfigId != nil {
                if !catalogParties.isEmpty {
                    Picker("catalog.json 登録パーティ", selection: $partyKeyInput) {
                        Text("選択してください").tag("")
                        ForEach(catalogParties, id: \.self) { p in Text(p).tag(p) }
                    }
                } else {
                    TextField("パーティキー (catalog.json)", text: $partyKeyInput)
                        .textFieldStyle(.roundedBorder)
                }

                Stepper("クエスト消費 AP: \(apCostInput)", value: $apCostInput, in: 1...200)

                HStack {
                    Text(baseYamlPathInput.isEmpty ? "継承 YAML: なし" : "継承 YAML: \(URL(fileURLWithPath: baseYamlPathInput).lastPathComponent)")
                        .font(.caption)
                        .foregroundColor(.secondary)
                    Spacer()
                    Button("既存 YAML を継承…") { chooseBaseYaml() }
                }
            } else if let mode = coordinator.gatedPanelMode, let key = mode.panelBindingKey {
                Button("\(mode.label) のベースパネル YAML を選ぶ…") {
                    choosePanelYaml(for: key)
                }
                .buttonStyle(.borderedProminent)
            }

            HStack(spacing: 8) {
                Button("テンプレート切出") { TemplateEditor.open() }
                Button("サポート画像管理") { SupportImages.open(root: coordinator.workspaceRoot) }
            }
            .font(.caption)

            Spacer()

            HStack {
                Button("閉じる") {
                    coordinator.overlay.dismissDialog()
                    coordinator.overlay.setState(.idle)
                }
                Spacer()
                if let cfgId = coordinator.gatedConfigId {
                    Button("紐付けを保存して再試行") {
                        applyBindingAndRetry(configId: cfgId)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(partyKeyInput.isEmpty && baseYamlPathInput.isEmpty)
                }
            }
        }
        .padding(18)
        .onAppear {
            catalogParties = loadCatalogPartyKeys()
            if let cfgId = coordinator.gatedConfigId, let cfg = coordinator.store.loadConfig(id: cfgId) {
                partyKeyInput = cfg.macBinding?.partyKey ?? catalogParties.first ?? ""
                apCostInput = cfg.macBinding?.apCost ?? 40
                baseYamlPathInput = cfg.macBinding?.baseYamlPath ?? ""
            }
        }
    }

    private func loadCatalogPartyKeys() -> [String] {
        let url = coordinator.workspaceRoot.appendingPathComponent(".local/catalog.json")
        guard let data = try? Data(contentsOf: url),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let parties = obj["parties"] as? [String: Any] else { return [] }
        return parties.keys.sorted()
    }

    private func chooseBaseYaml() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.directoryURL = coordinator.workspaceRoot.appendingPathComponent(".local")
        panel.allowedContentTypes = [UTType(filenameExtension: "yaml") ?? .plainText, UTType(filenameExtension: "yml") ?? .plainText]
        if panel.runModal() == .OK, let url = panel.url {
            baseYamlPathInput = url.path
        }
    }

    private func choosePanelYaml(for key: String) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.directoryURL = coordinator.workspaceRoot.appendingPathComponent(".local")
        panel.allowedContentTypes = [UTType(filenameExtension: "yaml") ?? .plainText, UTType(filenameExtension: "yml") ?? .plainText]
        if panel.runModal() == .OK, let url = panel.url {
            coordinator.prefs.panelBindings[key] = url.path
            coordinator.persistPrefs()
            if let mode = coordinator.gatedPanelMode {
                coordinator.launchPanelMode(mode)
            }
        }
    }

    private func applyBindingAndRetry(configId: String) {
        guard var cfg = coordinator.store.loadConfig(id: configId) else { return }
        var binding = cfg.macBinding ?? FgaMacBinding()
        if !partyKeyInput.isEmpty { binding.partyKey = partyKeyInput }
        binding.apCost = apCostInput
        if !baseYamlPathInput.isEmpty { binding.baseYamlPath = baseYamlPathInput }
        cfg.macBinding = binding
        coordinator.saveBattleConfig(cfg)
        coordinator.launchBattle(config: cfg)
    }
}
