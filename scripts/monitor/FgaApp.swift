import AppKit
import ApplicationServices
import SwiftUI

@MainActor
final class FgaAppCoordinator: ObservableObject {
    let workspaceRoot: URL
    let store: FgaStore
    let overlay = FgaOverlayController()
    let updates: UpdateNotice
    let panelWindow: PanelWindow

    @Published var prefs: FgaPrefs
    @Published var configs: [FgaBattleConfig] = []
    @Published var activeSnapshot: Snapshot? = nil
    @Published private(set) var lastRunSummary: Snapshot? = nil
    @Published var activeSelection: Selection? = nil
    @Published var statusBanner: String = ""
    @Published var pendingGates: [FgaCompileGateItem] = []
    @Published var gatedConfigId: String? = nil
    @Published var gatedPanelMode: FgaScriptMode? = nil
    @Published var pendingSafetyPrompt: (snapshot: Snapshot, selection: Selection)? = nil
    @Published var safetyPromptError: String = ""
    @Published private(set) var answeredSafetyChallenge: String? = nil
    @Published var pendingUnresolved: (snapshot: Snapshot, selection: Selection)? = nil
    @Published var settlementError: String = ""
    @Published var summaryMessage: String? = nil
    @Published var lastDetectedMode: FgaScriptMode = .battle
    @Published private(set) var lastDetection: FgaModeDetection? = nil
    @Published var navigationPath: [FgaRoute] = []
    @Published private(set) var setupFacts = FgaSetupFacts()

    private var statusPollTimer: Timer?
    private var setupPollTimer: Timer?
    private var setupRefreshInFlight = false
    private var setupRefreshAgain = false
    private var mainWindow: NSWindow?
    private var runLifecycle = FgaRunLifecycle()
    private var resumingPreviousPID: Int?
    @Published var checkingResultsResume = false
    @Published var settlingRun = false
    private var discoveredStop = false
    private var pollInFlight = false

    init(workspaceRoot: URL) {
        self.workspaceRoot = workspaceRoot
        let defaultDir = workspaceRoot.appendingPathComponent(".local/fga", isDirectory: true)
        let bootstrapStore = FgaStore(dirRoot: defaultDir)
        let loaded = bootstrapStore.loadPrefs()
        let effectiveDir = loaded.dirRoot.isEmpty ? defaultDir : URL(fileURLWithPath: loaded.dirRoot, isDirectory: true)
        self.store = FgaStore(dirRoot: effectiveDir)
        self.prefs = self.store.loadPrefs()
        self.updates = UpdateNotice(root: workspaceRoot, build: MonitorBuildRevision(bundle: .main))
        self.panelWindow = PanelWindow(root: workspaceRoot)
        self.configs = self.store.listConfigs()

        configureOverlay()
        // Collected once on main so Home does not first show every item as missing.
        setupFacts = FgaSetupProbe.collect(
            workspaceRoot: workspaceRoot, prefs: prefs, config: selectedBattleConfigForCurrentServer(),
            serviceRunning: overlay.state != .stopped, stoppedRunKind: nil)
        setupPollTimer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.refreshSetupFacts()
            }
        }
        if prefs.autoStartService {
            startService()
        }
    }

    func attachMainWindow(_ window: NSWindow) {
        self.mainWindow = window
        discoverStoppedRun()
    }

    func showMainWindow() {
        NSApp.activate(ignoringOtherApps: true)
        mainWindow?.makeKeyAndOrderFront(nil)
    }

    func reloadConfigs() {
        configs = store.listConfigs()
    }

    func persistPrefs() {
        overlay.hidePlayButton = prefs.hidePlayButton
        overlay.debugMode = prefs.debugMode
        if !prefs.debugMode && !overlay.debugBoxes.isEmpty {
            overlay.setDebugBoxes([])
        }
        overlay.relativeOffset = prefs.playBtnLocation
        do {
            try store.savePrefs(prefs)
        } catch {
            statusBanner = "設定の保存に失敗しました: \(error.localizedDescription)"
        }
    }

    func saveBattleConfig(_ config: FgaBattleConfig) {
        do {
            try store.saveConfig(config)
            reloadConfigs()
            prefs = store.loadPrefs()
            refreshSetupFacts()
        } catch {
            statusBanner = "周回設定の保存に失敗しました: \(error.localizedDescription)"
        }
    }

    func deleteBattleConfig(id: String) {
        do {
            try store.deleteConfig(id: id)
            reloadConfigs()
            prefs = store.loadPrefs()
        } catch {
            statusBanner = "削除に失敗しました: \(error.localizedDescription)"
        }
    }

    func startService() {
        overlay.hidePlayButton = prefs.hidePlayButton
        overlay.debugMode = prefs.debugMode
        overlay.relativeOffset = prefs.playBtnLocation
        overlay.startService()
        startStatusPolling()
        refreshSetupFacts()
    }

    func stopService() {
        if overlay.state == .running || overlay.state == .paused {
            stopActiveRun()
        }
        statusPollTimer?.invalidate()
        statusPollTimer = nil
        overlay.stopService()
        overlay.setDebugBoxes([])
    }

    func toggleService() {
        if overlay.state == .stopped {
            startService()
        } else {
            stopService()
        }
    }

    private func configureOverlay() {
        overlay.onOffsetChanged = { [weak self] rel in
            Task { @MainActor in
                guard let self else { return }
                self.prefs.playBtnLocation = rel
                self.persistPrefs()
            }
        }
        overlay.onPlayTapped = { [weak self] in
            Task { @MainActor in
                self?.handleOverlayPlayTapped()
            }
        }
        overlay.onStopTapped = { [weak self] in
            Task { @MainActor in
                self?.stopActiveRun()
            }
        }
        overlay.onPauseTapped = { [weak self] in
            Task { @MainActor in
                self?.presentPauseOrSummaryDialog()
            }
        }
    }

    func handleOverlayPlayTapped() {
        if pendingUnresolved != nil { presentUnresolvedModal(); return }
        overlay.setState(.detecting)
        let activeConfig = selectedBattleConfigForCurrentServer()
        let questURL = activeConfig.flatMap { cfg -> URL? in
            let sp = prefs.serverPrefs(for: prefs.gameServer)
            if case .ready(let url, _, _) = try? FgaYamlCompiler.compileBattleYAML(
                config: cfg,
                prefs: prefs,
                serverPrefs: sp,
                dirRoot: store.dirRoot,
                workspaceRoot: workspaceRoot
            ) {
                return url
            }
            return nil
        }
        let panelPaths = FgaScriptMode.allCases.compactMap { mode -> String? in
            guard let key = mode.panelBindingKey,
                  let path = prefs.panelBindings[key],
                  FileManager.default.fileExists(atPath: path) else { return nil }
            return path
        }

        DispatchQueue.global(qos: .userInitiated).async { [weak self, workspaceRoot] in
            let detection = Self.runDetectModeLive(
                workspaceRoot: workspaceRoot,
                singleQuestURL: questURL,
                panelPaths: panelPaths
            )
            DispatchQueue.main.async {
                guard let self else { return }
                self.lastDetection = detection
                self.lastDetectedMode = detection.initialMode(fallback: self.prefs.scriptMode)
                self.prefs.scriptMode = self.lastDetectedMode
                self.persistPrefs()
                self.presentStartDialog()
            }
        }
    }

    func presentStartDialog() {
        overlay.setState(.showingDialog)
        overlay.presentDialog(title: "FGA スクリプト開始", size: CGSize(width: 440, height: 560)) {
            FgaStartDialogView(coordinator: self)
        }
    }

    func presentPauseOrSummaryDialog() {
        pauseActiveRun()
        overlay.presentDialog(title: "実行状況・停止オプション", size: CGSize(width: 390, height: 340)) {
            FgaPauseSummaryModal(coordinator: self)
        }
    }

    func selectedBattleConfigForCurrentServer() -> FgaBattleConfig? {
        let server = prefs.gameServer
        let sp = prefs.serverPrefs(for: server)
        let serverConfigs = configs.filter { $0.server == nil || $0.server == server }
        if let match = serverConfigs.first(where: { $0.id == sp.selectedAutoSkillConfig }) {
            return match
        }
        return serverConfigs.first
    }

    // MARK: - Setup Checklist & Run Controls

    /// Collects the facts off the main thread; a request during a collection runs once more after it.
    func refreshSetupFacts() {
        guard !setupRefreshInFlight else {
            setupRefreshAgain = true
            return
        }
        setupRefreshInFlight = true
        let prefs = prefs
        let config = selectedBattleConfigForCurrentServer()
        let serviceRunning = overlay.state != .stopped
        let stoppedRunKind = pendingUnresolved?.snapshot.stopKind
        DispatchQueue.global(qos: .utility).async { [weak self, workspaceRoot] in
            let facts = FgaSetupProbe.collect(
                workspaceRoot: workspaceRoot, prefs: prefs, config: config,
                serviceRunning: serviceRunning, stoppedRunKind: stoppedRunKind)
            DispatchQueue.main.async {
                guard let self else { return }
                self.setupRefreshInFlight = false
                if self.setupFacts != facts {
                    self.setupFacts = facts
                }
                if self.setupRefreshAgain {
                    self.setupRefreshAgain = false
                    self.refreshSetupFacts()
                }
            }
        }
    }

    var runControls: FgaRunControls {
        FgaRunControls.evaluate(
            overlayState: overlay.state,
            hasSelection: activeSelection != nil,
            controlTargetMatches: controlSelection != nil,
            snapshotState: activeSnapshot?.state,
            processToken: activeSnapshot?.processToken,
            pauseState: activeSnapshot?.pauseState,
            stopAfterRun: activeSnapshot?.stopAfterRun,
            mirrorFrame: overlay.mirrorFrame,
            hidePlayButton: prefs.hidePlayButton,
            permissionsGranted: setupFacts.screenCapture && setupFacts.accessibility)
    }

    /// The selection pause and continue are sent with. A run started from the dialog
    /// has no run id, so it takes the snapshot's run when FgaRunControls.controlRun allows.
    private var controlSelection: Selection? {
        guard let sel = activeSelection, let snap = activeSnapshot,
              let run = FgaRunControls.controlRun(selectionRun: sel.run, selectionProfile: sel.profile.path,
                                                  snapshotRun: snap.runId, snapshotProfile: snap.profile)
        else { return nil }
        return Selection(profile: sel.profile, run: run)
    }

    func perform(_ action: FgaSetupAction) {
        switch action {
        case .copyCommand(let command):
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(command, forType: .string)
            statusBanner = "コマンドをコピーしました。周回を止めてからターミナルに貼り付けて実行してください。"
        case .openMirroring:
            openMirroring()
        case .openPrivacySettings(let pane):
            // Only opens System Settings; never asks macOS for the permission.
            if let url = URL(string: pane.settingsURL) {
                NSWorkspace.shared.open(url)
            }
        case .openStoppedRun:
            reopenStoppedRun()
        case .startService:
            startService()
        case .openMoreOptions:
            navigationPath = [.moreOptions]
            showMainWindow()
        case .openBattleConfigs:
            navigationPath = [.battleConfigs]
            showMainWindow()
        case .openBattleConfig(let id):
            openBattleConfigInMain(id)
        case .openTemplateEditor:
            TemplateEditor.open()
        case .openGuide(let guide):
            NSWorkspace.shared.open(workspaceRoot.appendingPathComponent(guide.rawValue))
        case .recheck:
            break
        }
        refreshSetupFacts()
    }

    private func openMirroring() {
        guard let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: FgaMirrorStatus.bundleIdentifier) else {
            statusBanner = "この Mac に iPhoneミラーリングが見つかりません。準備ガイドで必要な macOS と iPhone を確認してください。"
            NSWorkspace.shared.open(workspaceRoot.appendingPathComponent(FgaGuide.setup.rawValue))
            return
        }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        NSWorkspace.shared.openApplication(at: app, configuration: configuration)
        // The window needs a moment to come back from the Dock or another Space.
        Task { [weak self] in
            try? await Task.sleep(nanoseconds: 1_000_000_000)
            self?.refreshSetupFacts()
        }
    }

    func pauseActiveRun() {
        guard runControls.canPause, let snap = activeSnapshot, let target = controlSelection else { return }
        sendFarmControl("pause", snapshot: snap, selection: target)
    }

    func resumeActiveRun() {
        guard runControls.canResume, let snap = activeSnapshot, let target = controlSelection else { return }
        // Read again at send time, as Monitor.control does; never a prompting API.
        if let problem = Self.startPermissionProblem(screenCapture: CGPreflightScreenCaptureAccess(),
                                                     accessibility: AXIsProcessTrusted()) {
            statusBanner = problem
            return
        }
        sendFarmControl("continue", snapshot: snap, selection: target)
    }

    /// Sends the answer to the shown safety prompt. The prompt stays pending until
    /// farm-status stops asking, so the dialog can be reopened but not answered twice.
    func answerSafetyPrompt(approve: Bool) {
        guard let item = pendingSafetyPrompt, let prompt = item.snapshot.confirmation,
              answeredSafetyChallenge != prompt.challenge else { return }
        let mode = approve ? prompt.kind.approveMode : prompt.kind.rejectMode
        guard Monitor.controlArguments(mode, item.snapshot, item.selection) != nil else {
            safetyPromptError = "この確認に回答できません。今すぐ停止するか、起動元で確認してください。"
            return
        }
        safetyPromptError = ""
        answeredSafetyChallenge = prompt.challenge
        sendFarmControl(mode, snapshot: item.snapshot, selection: item.selection)
        overlay.dismissDialog()
    }

    func reopenSafetyPrompt() {
        guard pendingSafetyPrompt != nil else { return }
        presentSafetyConfirmationModal()
    }

    /// Saves the tapped config as this server's selection, as launchBattle does,
    /// so the checklist and the start dialog look at the same config.
    func selectBattleConfig(_ id: String) {
        let server = prefs.gameServer
        var sp = prefs.serverPrefs(for: server)
        sp.selectedAutoSkillConfig = id
        prefs.setServerPrefs(sp, for: server)
        persistPrefs()
        refreshSetupFacts()
    }

    func openBattleConfigInMain(_ id: String) {
        navigationPath = [.battleConfigs, .battleConfigDetail(id)]
        showMainWindow()
    }

    func resetStopLimits() {
        let server = prefs.gameServer
        var sp = prefs.serverPrefs(for: server)
        sp.refill.resetLimits()
        prefs.setServerPrefs(sp, for: server)
        persistPrefs()
        refreshSetupFacts()
    }

    // MARK: - Battle & Panel Launches

    func launchBattle(config: FgaBattleConfig) {
        let server = prefs.gameServer
        var sp = prefs.serverPrefs(for: server)
        sp.selectedAutoSkillConfig = config.id
        prefs.setServerPrefs(sp, for: server)
        persistPrefs()

        do {
            let compiled = try FgaYamlCompiler.compileBattleYAML(
                config: config,
                prefs: prefs,
                serverPrefs: sp,
                dirRoot: store.dirRoot,
                workspaceRoot: workspaceRoot
            )
            switch compiled {
            case .gated(let items):
                pendingGates = items
                gatedConfigId = config.id
                gatedPanelMode = nil
                presentBindingGateModal()
                return
            case .ready(let yamlURL, _, _):
                let selection = Selection(profile: yamlURL)
                activeSelection = selection
                startBattleSelection(selection)
            }
        } catch {
            statusBanner = "YAML生成エラー: \(error.localizedDescription)"
        }
    }

    private func startBattleSelection(_ selection: Selection) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self, workspaceRoot] in
            let snap = Self.fetchSnapshot(root: workspaceRoot, selection: selection)
            DispatchQueue.main.async {
                guard let self else { return }
                guard let snap else {
                    self.statusBanner = "farm-status から状態を取得できませんでした。"
                    self.overlay.setState(.idle)
                    return
                }
                self.activeSnapshot = snap
                if snap.unresolved != nil || snap.canCheckResume {
                    self.pendingUnresolved = (snap, selection)
                    self.presentUnresolvedModal()
                    return
                }
                if !snap.canStart && snap.detail.contains("別の設定の未完了実行") {
                    if let blocker = Monitor.findUnfinishedRunInLedger(workspaceRoot: self.workspaceRoot) {
                        let blockSel = Selection(profile: URL(fileURLWithPath: blocker.profilePath), run: blocker.runId)
                        if let blockSnap = Self.fetchSnapshot(root: self.workspaceRoot, selection: blockSel) {
                            self.pendingUnresolved = (blockSnap, blockSel)
                            self.presentUnresolvedModal()
                            return
                        }
                    }
                    self.statusBanner = snap.detail
                    self.overlay.setState(.idle)
                    return
                }
                guard snap.canStart else {
                    self.statusBanner = snap.detail
                    self.overlay.setState(.idle)
                    return
                }
                self.overlay.dismissDialog()
                self.runLifecycle.begin(after: snap.runId, previousPID: snap.pid)
                self.overlay.setState(.running)
                self.sendFarmControl("start", snapshot: snap, selection: selection)
            }
        }
    }

    func launchPanelMode(_ mode: FgaScriptMode) {
        if mode == .supportImageMaker {
            overlay.dismissDialog()
            overlay.setState(.idle)
            let activeYaml = activeSelection?.profile
            SupportImages.open(root: workspaceRoot, profile: activeYaml)
            return
        }
        let panelBin = workspaceRoot.appendingPathComponent("target/debug/panel-action")
        do {
            let result = try FgaYamlCompiler.compilePanelYAML(
                mode: mode,
                prefs: prefs,
                dirRoot: store.dirRoot,
                panelActionBinary: panelBin
            )
            switch result {
            case .gated(let items):
                pendingGates = items
                gatedConfigId = nil
                gatedPanelMode = mode
                presentBindingGateModal()
            case .ready(let yamlURL, let minted):
                if minted && !prefs.activePanelJobs.contains(yamlURL.path) {
                    prefs.activePanelJobs.append(yamlURL.path)
                    persistPrefs()
                }
                overlay.dismissDialog()
                overlay.setState(.idle)
                panelWindow.open()
            }
        } catch {
            statusBanner = "パネル設定エラー: \(error.localizedDescription)"
        }
    }

    func stopActiveRun() {
        guard let snap = activeSnapshot, let sel = activeSelection else {
            // Nothing to send: only a running face returns to idle, never a stopped service.
            if overlay.state == .running || overlay.state == .paused {
                overlay.setState(.idle)
            }
            return
        }
        sendFarmControl("stop", snapshot: snap, selection: sel)
    }

    func sendStopAfterThisRun(_ enabled: Bool) {
        prefs.stopAfterThisRun = enabled
        persistPrefs()
        guard enabled, runControls.canStopAfterRun,
              let snap = activeSnapshot, let sel = activeSelection else { return }
        sendFarmControl("stop-after-run", snapshot: snap, selection: sel)
    }

    static func startPermissionProblem(screenCapture: Bool, accessibility: Bool) -> String? {
        var missing: [String] = []
        if !screenCapture { missing.append("画面収録") }
        if !accessibility { missing.append("アクセシビリティ") }
        guard !missing.isEmpty else { return nil }
        return "macOSの「\(missing.joined(separator: "・"))」が未許可です。システム設定で現在のFGO 周回モニターを許可し、アプリを開き直してください。"
    }

    func sendFarmControl(_ mode: String, snapshot: Snapshot, selection: Selection) {
        if mode == "start", let problem = Self.startPermissionProblem(
            screenCapture: CGPreflightScreenCaptureAccess(),
            accessibility: AXIsProcessTrusted()
        ) {
            statusBanner = problem
            overlay.setState(.idle)
            showMainWindow()
            return
        }
        guard let args = Monitor.controlArguments(mode, snapshot, selection) else {
            if mode == "start" {
                statusBanner = "開始条件を確認できませんでした。状態を再取得してください。"
                overlay.setState(.idle)
                showMainWindow()
            }
            return
        }
        DispatchQueue.global(qos: .userInitiated).async { [weak self, workspaceRoot] in
            let result = Result {
                var checkedArgs = args
                if ["results", "repeat", "refill", "support", "party", "battle"].contains(mode),
                   let revision = snapshot.unresolved?.revision {
                    checkedArgs += ["--revision", String(revision)]
                }
                if mode == "start" {
                    let data = try Monitor.request(root: workspaceRoot, arguments: selection.arguments + ["preflight"])
                    checkedArgs += ["--digest", try Preflight.read(data).digest]
                }
                return try Monitor.request(root: workspaceRoot, arguments: checkedArgs)
            }
            DispatchQueue.main.async {
                guard let self, self.activeSelection == selection else { return }
                switch result {
                case .success(let output):
                    if let updated = try? JSONDecoder().decode(Snapshot.self, from: output) {
                        self.handleUpdatedSnapshot(updated, selection: selection)
                    } else if mode == "start" {
                        // farm-status control has no JSON response on success.
                        self.pollActiveStatus()
                    }
                case .failure(let error):
                    guard mode == "start" || ["results", "repeat", "refill", "support", "party", "battle"].contains(mode) else { return }
                    self.resumingPreviousPID = nil
                    let operation = mode == "start" ? "周回を開始" : "周回を再開"
                    self.statusBanner = "\(operation)できませんでした: \(error.localizedDescription)"
                    self.overlay.setState(.idle)
                    self.showMainWindow()
                    if mode != "start" {
                        self.activeSelection = nil
                        self.discoveredStop = false
                        self.discoverStoppedRun()
                    }
                }
            }
        }
    }

    static func resultResumeAllowed(previousID: String, previousPID: Int,
                                    currentID: String, currentPID: Int, modes: [String]) -> Bool {
        !previousID.isEmpty && previousID == currentID && previousPID == currentPID && modes.contains("results")
    }

    func resumeResults(snapshot: Snapshot, selection: Selection) {
        guard !checkingResultsResume, snapshot.canCheckResume, snapshot.unresolved?.needsInput != true else { return }
        if let problem = Self.startPermissionProblem(screenCapture: CGPreflightScreenCaptureAccess(),
                                                     accessibility: AXIsProcessTrusted()) {
            settlementError = problem
            return
        }
        let target = Selection(profile: selection.profile, run: snapshot.runId)
        checkingResultsResume = true
        settlementError = ""
        DispatchQueue.global(qos: .userInitiated).async { [weak self, workspaceRoot] in
            let result = Result {
                let data = try Monitor.request(root: workspaceRoot, arguments: target.arguments + ["resume-options"])
                return try JSONDecoder().decode(Snapshot.self, from: data)
            }
            DispatchQueue.main.async {
                guard let self else { return }
                self.checkingResultsResume = false
                guard self.pendingUnresolved?.snapshot.runId == snapshot.runId else { return }
                switch result {
                case .success(let checked):
                    guard Self.resultResumeAllowed(previousID: snapshot.runId, previousPID: snapshot.pid,
                        currentID: checked.runId, currentPID: checked.pid, modes: checked.modes) else {
                        self.settlementError = "リザルトから再開できません。次: 同じ周回のリザルトを表示して再確認してください。\(checked.detail)"
                        return
                    }
                    self.activeSelection = target
                    self.pendingUnresolved = nil
                    self.overlay.dismissDialog()
                    self.activeSnapshot = checked
                    self.runLifecycle.begin(after: "", previousPID: checked.pid)
                    self.resumingPreviousPID = checked.pid
                    self.overlay.setState(.running)
                    self.sendFarmControl("results", snapshot: checked, selection: target)
                case .failure(let error):
                    self.settlementError = "再開条件の確認に失敗。何も送信していません。\(error.localizedDescription)"
                }
            }
        }
    }

    func settleUnresolvedRun(
        snapshot: Snapshot,
        selection: Selection,
        departed: Bool?,
        victory: Bool?,
        stock: Int?,
        close: Bool
    ) {
        guard !settlingRun, let unresolved = snapshot.unresolved else { return }
        guard close || unresolved.canSettleStockAndResume else { return }
        let checkedDeparture = unresolved.support ? departed : nil
        let checkedVictory = unresolved.battle || checkedDeparture == true ? victory : nil
        guard let arguments = unresolved.arguments(
            run: snapshot.runId, stock: stock.flatMap(UInt32.init(exactly:)),
            departed: checkedDeparture, victory: checkedVictory, close: close
        ) else {
            settlementError = "未確定の項目をすべて確認してください。何も記録していません。"
            return
        }
        settlementError = ""
        settlingRun = true
        let args = selection.arguments + arguments
        let target = Selection(profile: selection.profile, run: snapshot.runId)
        DispatchQueue.global(qos: .userInitiated).async { [weak self, workspaceRoot] in
            let result: Result<Snapshot?, Error> = Result {
                _ = try Monitor.request(root: workspaceRoot, arguments: args)
                guard !close else { return nil }
                let data = try Monitor.request(root: workspaceRoot, arguments: target.arguments + ["resume-options"])
                return try JSONDecoder().decode(Snapshot.self, from: data)
            }
            DispatchQueue.main.async {
                guard let self else { return }
                self.settlingRun = false
                switch result {
                case .success(let checked):
                    if let checked, checked.runId == snapshot.runId, checked.modes.contains("repeat"),
                       checked.unresolved?.needsInput != true,
                       Self.startPermissionProblem(screenCapture: CGPreflightScreenCaptureAccess(),
                                                   accessibility: AXIsProcessTrusted()) == nil {
                        self.launchRepeatResume(checked, target)
                    } else if let checked {
                        self.pendingUnresolved = (checked, target)
                        self.lastRunSummary = checked
                        self.settlementError = "在庫は記録済みです。サポート選択と操作権限を確認してから再開してください。"
                    } else {
                        self.pendingUnresolved = nil
                        self.overlay.dismissDialog()
                        self.overlay.setState(.idle)
                        self.statusBanner = "前の実行を終了しました。新しい周回を開始できます。"
                        self.activeSelection = nil
                        self.discoveredStop = false
                        self.discoverStoppedRun()
                    }
                case .failure(let error):
                    self.settlementError = "照合または再開条件の読み直しに失敗しました: \(error.localizedDescription)"
                }
            }
        }
    }

    private func launchRepeatResume(_ snapshot: Snapshot, _ target: Selection, mode: String = "repeat") {
        activeSelection = target
        pendingUnresolved = nil
        overlay.dismissDialog()
        activeSnapshot = snapshot
        runLifecycle.begin(after: "", previousPID: snapshot.pid)
        if snapshot.pid > 0 { resumingPreviousPID = snapshot.pid }
        overlay.setState(.running)
        startStatusPolling()
        sendFarmControl(mode, snapshot: snapshot, selection: target)
    }

    func reopenStoppedRun() {
        if pendingUnresolved != nil { presentUnresolvedModal(); return }
        discoveredStop = false
        discoverStoppedRun()
    }

    func resumePosition(_ mode: String, snapshot: Snapshot, selection: Selection) {
        guard !settlingRun, snapshot.canCheckResume, snapshot.recoveryOptions.contains(mode) else { return }
        if let problem = Self.startPermissionProblem(screenCapture: CGPreflightScreenCaptureAccess(),
                                                     accessibility: AXIsProcessTrusted()) {
            settlementError = problem
            return
        }
        settlingRun = true
        settlementError = ""
        let target = Selection(profile: selection.profile, run: snapshot.runId)
        DispatchQueue.global(qos: .userInitiated).async { [weak self, workspaceRoot] in
            let value: Result<Snapshot, Error> = Result {
                let data = try Monitor.request(root: workspaceRoot, arguments: target.arguments + ["resume-options"])
                return try JSONDecoder().decode(Snapshot.self, from: data)
            }
            DispatchQueue.main.async {
                guard let self else { return }
                self.settlingRun = false
                switch value {
                case .success(let checked) where checked.runId == snapshot.runId
                    && checked.unresolved?.revision == snapshot.unresolved?.revision && checked.modes.contains(mode):
                    self.launchRepeatResume(checked, target, mode: mode)
                case .success:
                    self.settlementError = "台帳または許可された再開位置が変わりました。同じクエストの画面と停止理由を読み直してください。"
                case .failure(let error):
                    self.settlementError = error.localizedDescription
                }
            }
        }
    }

    func editStoppedRun(snapshot: Snapshot, selection: Selection,
                        fruit: String? = nil, count: UInt32? = nil, closeUnknown: Bool = false) {
        guard !settlingRun, let item = snapshot.unresolved else { return }
        let command: [String]?
        if closeUnknown {
            command = item.battle && !item.support && !item.loot && !item.spell && item.fruit == nil
                ? ["close-unknown-battle", snapshot.runId, "--revision", String(item.revision),
                   "--confirmed-outside-battle"] : nil
        } else if let fruit, let count {
            command = RecoveryGuidance.extensionArguments(run: snapshot.runId, revision: item.revision,
                offered: snapshot.extendableFruits ?? [], fruit: fruit, count: count)
        } else {
            command = nil
        }
        guard let command else { return }
        let target = Selection(profile: selection.profile, run: snapshot.runId)
        settlingRun = true
        settlementError = ""
        DispatchQueue.global(qos: .userInitiated).async { [weak self, workspaceRoot] in
            let result: Result<Snapshot, Error> = Result {
                _ = try Monitor.request(root: workspaceRoot, arguments: target.arguments + command)
                let data = try Monitor.request(root: workspaceRoot, arguments: target.arguments)
                return try JSONDecoder().decode(Snapshot.self, from: data)
            }
            DispatchQueue.main.async {
                guard let self else { return }
                self.settlingRun = false
                switch result {
                case .success(let updated):
                    self.lastRunSummary = updated
                    if closeUnknown {
                        self.pendingUnresolved = nil
                        self.activeSelection = nil
                        self.overlay.dismissDialog()
                        self.overlay.setState(.idle)
                    } else {
                        self.pendingUnresolved = (updated, target)
                        self.settlementError = "追加予算を保存しました。まだ回復や出撃はしていません。該当する開始位置を選んでください。"
                    }
                case .failure(let error):
                    if let updated = Self.fetchSnapshot(root: workspaceRoot, selection: target) {
                        self.lastRunSummary = updated
                        self.pendingUnresolved = updated.unresolved == nil ? nil : (updated, target)
                    }
                    self.settlementError = "台帳の状態を再確認してください。再送はしていません。\(error.localizedDescription)"
                }
            }
        }
    }

    private func discoverStoppedRun() {
        guard !discoveredStop, !pollInFlight, activeSelection == nil, pendingUnresolved == nil else { return }
        discoveredStop = true
        DispatchQueue.global(qos: .utility).async { [weak self, workspaceRoot] in
            guard let open = Monitor.findRunInLedger(workspaceRoot: workspaceRoot, unfinishedOnly: false) else { return }
            let target = Selection(profile: URL(fileURLWithPath: open.profilePath), run: open.runId)
            guard let snapshot = Self.fetchSnapshot(root: workspaceRoot, selection: target),
                  snapshot.runId == open.runId else { return }
            DispatchQueue.main.async {
                guard let self, self.activeSelection == nil, self.pendingUnresolved == nil else { return }
                self.lastRunSummary = snapshot
                guard snapshot.unresolved != nil || snapshot.canCheckResume else { return }
                self.pendingUnresolved = (snapshot, target)
                self.presentUnresolvedModal()
            }
        }
    }

    // MARK: - Polling & On-Demand Modals

    private func startStatusPolling() {
        statusPollTimer?.invalidate()
        statusPollTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.pollActiveStatus()
            }
        }
    }

    private func pollActiveStatus() {
        guard !pollInFlight, !settlingRun else { return }
        guard let sel = activeSelection else { return }
        pollInFlight = true
        DispatchQueue.global(qos: .utility).async { [weak self, workspaceRoot] in
            let snap = Self.fetchSnapshot(root: workspaceRoot, selection: sel)
            DispatchQueue.main.async {
                guard let self else { return }
                self.pollInFlight = false
                guard let snap else {
                    // An unreadable status leaves no current recognition area.
                    self.showDebugBoxes(nil, selection: sel)
                    return
                }
                self.handleUpdatedSnapshot(snap, selection: sel)
            }
        }
    }

    private func handleUpdatedSnapshot(_ snap: Snapshot, selection: Selection) {
        guard activeSelection == selection else { return }
        showDebugBoxes(snap, selection: selection)
        if let old = resumingPreviousPID {
            guard snap.pid != old else { return }
            resumingPreviousPID = nil
        }
        let wasRunning = (overlay.state == .running || overlay.state == .paused)
        if wasRunning && runLifecycle.startupFailed(runID: snap.runId, pid: snap.pid, canStart: snap.canStart) {
            activeSnapshot = snap
            statusBanner = "周回を開始できませんでした: \(snap.detail)"
            overlay.setState(.idle)
            showMainWindow()
            return
        }
        let lifecycleEvent = runLifecycle.observe(
            runID: snap.runId,
            snapshotState: snap.state,
            overlayState: overlay.state
        )
        if wasRunning && lifecycleEvent == .waiting {
            return
        }
        activeSnapshot = snap

        // Before the safety block, so a modal presented in this call is never closed by this call.
        if lifecycleEvent == .active {
            let next = FgaRunControls.overlayState(snapshotState: snap.state)
            switch FgaRunControls.faceUpdate(current: overlay.state, next: next) {
            case .none:
                break
            case .keepDialog:
                // Changes the button face without FgaOverlayController.setState's dialog dismissal;
                // the overlay's 0.25 s refresh re-syncs the panel, and running/paused share the
                // same size and visibility.
                overlay.state = next
            case .reset:
                overlay.setState(next)
            }
        }

        if let prompt = snap.confirmation {
            if pendingSafetyPrompt?.snapshot.confirmation?.challenge != prompt.challenge {
                // A run started from the start dialog has no run id; answers go to the prompt's run.
                if let run = FgaRunControls.controlRun(selectionRun: selection.run, selectionProfile: selection.profile.path,
                                                       snapshotRun: snap.runId, snapshotProfile: snap.profile) {
                    pendingSafetyPrompt = (snap, Selection(profile: selection.profile, run: run))
                    safetyPromptError = ""
                    presentSafetyConfirmationModal()
                } else {
                    statusBanner = "安全確認の対象の実行を特定できません。起動元で確認するか、停止してください。"
                }
            }
        } else if pendingSafetyPrompt != nil {
            pendingSafetyPrompt = nil
            answeredSafetyChallenge = nil
            safetyPromptError = ""
        }

        switch lifecycleEvent {
        case .active:
            break  // The face was updated before the safety block.
        case .finished where wasRunning:
            lastRunSummary = snap
            if snap.unresolved != nil || snap.canCheckResume {
                pendingUnresolved = (snap, Selection(profile: selection.profile, run: snap.runId))
                presentUnresolvedModal()
                return
            }
            summaryMessage = "\(snap.wins)勝 / 出撃 \(snap.departures)回 — \(snap.detail)"
            overlay.setState(.summary)
            overlay.presentDialog(title: "周回終了サマリー", size: CGSize(width: 390, height: 320)) {
                FgaPauseSummaryModal(coordinator: self)
            }
        case .finished, .waiting:
            break
        }
    }

    /// With debug mode on, draws this run's current recognition area over
    /// the mirroring window. A stale area, another run's, or none clears it.
    private func showDebugBoxes(_ snap: Snapshot?, selection: Selection) {
        guard prefs.debugMode, let snap,
              case .visible(let area, _) = FarmRecognitionDisplay.current(snap, for: selection) else {
            if !overlay.debugBoxes.isEmpty {
                overlay.setDebugBoxes([])
            }
            return
        }
        let regions: [(id: String, label: String, rect: CGRect, matched: Bool?)] = area.regions.map {
            (id: $0.id.rawValue, label: $0.id.title, rect: $0.rect, matched: nil)
        }
        // Check roles share names with regions, such as cards.
        let checks: [(id: String, label: String, rect: CGRect, matched: Bool?)] = area.checks.map {
            (id: "check.\($0.role.rawValue)", label: $0.role.title, rect: $0.rect, matched: $0.matched)
        }
        overlay.setDebugBoxes(FgaDebugBox.boxes(pixelWidth: area.pixels.width, regions: regions + checks))
    }

    private func presentSafetyConfirmationModal() {
        overlay.presentDialog(title: "安全確認", size: CGSize(width: 400, height: 260)) {
            FgaSafetyConfirmationModal(coordinator: self)
        }
    }

    private func presentUnresolvedModal() {
        settlementError = ""
        overlay.presentDialog(title: "周回を再開するには", size: CGSize(width: 480, height: 420)) {
            FgaUnresolvedRunModal(coordinator: self)
        }
    }

    private func presentBindingGateModal() {
        overlay.presentDialog(title: "開始前の紐付け・テンプレート設定", size: CGSize(width: 460, height: 420)) {
            FgaBindingGateModal(coordinator: self)
        }
    }

    nonisolated private static func fetchSnapshot(root: URL, selection: Selection) -> Snapshot? {
        guard let data = try? Monitor.request(root: root, arguments: selection.arguments) else { return nil }
        return try? JSONDecoder().decode(Snapshot.self, from: data)
    }

    nonisolated private static func runDetectModeLive(
        workspaceRoot: URL,
        singleQuestURL: URL?,
        panelPaths: [String]
    ) -> FgaModeDetection {
        var args = ["--live"]
        if let q = singleQuestURL {
            args += ["--quest", q.path]
        }
        for p in panelPaths {
            args += ["--panel", p]
        }
        guard args.count > 1 else {
            return .notRun("判別に使う周回設定・周回外YAMLがありません。モードを選んでください。")
        }
        let proc = Process()
        let out = Pipe()
        let err = Pipe()
        proc.executableURL = workspaceRoot.appendingPathComponent("target/debug/detect-mode")
        proc.currentDirectoryURL = workspaceRoot
        proc.arguments = args
        proc.standardOutput = out
        proc.standardError = err
        do {
            try proc.run()
        } catch {
            return .notRun("判別用プログラム detect-mode を起動できません: \(error.localizedDescription)")
        }
        // detect-mode prints one JSON line, or a short error after which it exits.
        let data = out.fileHandleForReading.readDataToEndOfFile()
        let errorData = err.fileHandleForReading.readDataToEndOfFile()
        proc.waitUntilExit()
        return FgaModeDetection.interpret(status: proc.terminationStatus, stdout: data, stderr: errorData)
    }
}

@MainActor
final class FgaAppDelegate: NSObject, NSApplicationDelegate {
    let coordinator: FgaAppCoordinator
    private var mainWindow: NSWindow?
    private var statusItem: NSStatusItem?

    init(workspaceRoot: URL) {
        self.coordinator = FgaAppCoordinator(workspaceRoot: workspaceRoot)
        super.init()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        setupStatusBar()
        openMainWindow()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag {
            openMainWindow()
        }
        return true
    }

    private func openMainWindow() {
        if let existing = mainWindow {
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 760, height: 620),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Fate/Grand Automata"
        window.minSize = NSSize(width: 620, height: 500)
        window.center()
        window.isReleasedWhenClosed = false
        window.contentView = NSHostingView(rootView: FgaRootView(coordinator: coordinator))
        coordinator.attachMainWindow(window)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        self.mainWindow = window
    }

    private func setupStatusBar() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        item.button?.title = "FGA"
        let menu = NSMenu()
        menu.addItem(withTitle: "FGA 本体ウィンドウを開く", action: #selector(menuOpenMain), keyEquivalent: "o")
        menu.addItem(withTitle: serviceMenuTitle, action: #selector(menuToggleService), keyEquivalent: "s")
        menu.addItem(.separator())
        menu.addItem(withTitle: "一時停止", action: #selector(menuPauseRun), keyEquivalent: "")
        menu.addItem(withTitle: "周回を再開", action: #selector(menuResumeRun), keyEquivalent: "")
        menu.addItem(withTitle: "この周回で停止", action: #selector(menuStopAfterRun), keyEquivalent: "")
        menu.addItem(withTitle: "実行中の自動操作を停止", action: #selector(menuStopRun), keyEquivalent: ".")
        menu.addItem(withTitle: "停止理由と再開を開く", action: #selector(menuReopenStoppedRun), keyEquivalent: "")
        menu.addItem(withTitle: "安全確認を開く", action: #selector(menuReopenSafetyPrompt), keyEquivalent: "")
        menu.addItem(.separator())
        menu.addItem(withTitle: "終了", action: #selector(menuQuit), keyEquivalent: "q")
        for mi in menu.items { mi.target = self }
        item.menu = menu
        self.statusItem = item
    }

    private var serviceMenuTitle: String {
        coordinator.overlay.state == .stopped ? "サービス開始（▶を表示）" : "サービス停止"
    }

    @objc private func menuOpenMain() { openMainWindow() }
    @objc private func menuToggleService() { coordinator.toggleService() }
    @objc private func menuPauseRun() { coordinator.pauseActiveRun() }
    @objc private func menuResumeRun() { coordinator.resumeActiveRun() }
    @objc private func menuStopAfterRun() { coordinator.sendStopAfterThisRun(true) }
    @objc private func menuStopRun() { coordinator.stopActiveRun() }
    @objc private func menuReopenStoppedRun() { coordinator.reopenStoppedRun() }
    @objc private func menuReopenSafetyPrompt() { coordinator.reopenSafetyPrompt() }
    @objc private func menuQuit() {
        coordinator.stopService()
        NSApp.terminate(nil)
    }
}

extension FgaAppDelegate: NSMenuItemValidation {
    /// The menu opens with only the run controls that can build their arguments enabled.
    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        let controls = coordinator.runControls
        switch menuItem.action {
        case #selector(menuToggleService):
            menuItem.title = serviceMenuTitle
            return true
        case #selector(menuPauseRun):
            return controls.canPause
        case #selector(menuResumeRun):
            return controls.canResume
        case #selector(menuStopAfterRun):
            menuItem.state = controls.stopAfterRunPending ? .on : .off
            return controls.canStopAfterRun
        case #selector(menuStopRun):
            return controls.canStop
        case #selector(menuReopenStoppedRun):
            return coordinator.pendingUnresolved != nil
        case #selector(menuReopenSafetyPrompt):
            return coordinator.pendingSafetyPrompt != nil
        default:
            return true
        }
    }
}

#if !FGO_MONITOR_TEST
@main
#endif
enum FarmMonitor {
    @MainActor
    static func main() {
        guard let path = Bundle.main.object(forInfoDictionaryKey: "FarmWorkspace") as? String,
              path.hasPrefix("/") else {
            fputs("周回モニターの作業フォルダが未設定です\n", stderr)
            exit(1)
        }
        let root = URL(fileURLWithPath: path, isDirectory: true)
        if CommandLine.arguments.dropFirst().first == "--check-workspace" {
            guard CommandLine.arguments.count == 2 else { exit(2) }
            for name in ["fgo", "farm-status", "panel-action", "support-crops", "detect-mode"] {
                let helper = Process()
                helper.currentDirectoryURL = root
                helper.executableURL = root.appendingPathComponent("target/debug/" + name)
                helper.arguments = ["--help"]
                let output = Pipe()
                helper.standardOutput = output
                do {
                    try helper.run()
                    _ = output.fileHandleForReading.readDataToEndOfFile()
                    helper.waitUntilExit()
                    guard helper.terminationStatus == 0 else { exit(1) }
                    print("OK " + name)
                } catch {
                    fputs("起動できません " + name + " " + error.localizedDescription + "\n", stderr)
                    exit(1)
                }
            }
            return
        }
        let app = NSApplication.shared
        app.setActivationPolicy(.regular)
        let delegate = FgaAppDelegate(workspaceRoot: root)
        app.delegate = delegate
        app.run()
        withExtendedLifetime(delegate) {}
    }
}
