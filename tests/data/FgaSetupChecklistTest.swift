import CoreGraphics
import Foundation

@main
enum FgaSetupChecklistTest {
    static let mirrorRect = CGRect(x: 400, y: 200, width: 868, height: 440)

    static let ready = FgaSetupFacts(
        workspacePath: "/Users/x/repo",
        missingHelpers: [],
        screenCapture: true,
        accessibility: true,
        mirror: .visible,
        serviceRunning: true,
        hidePlayButton: false,
        battle: FgaBattleSetup(configId: "c1", configName: "周回A", party: .ready("a"), previewExists: true),
        stoppedRunKind: nil
    )

    static func main() {
        mirrorClassification()
        sixStates()
        runControlRules()
        controlRun()
        detection()
        manualChoiceKeepsBlockers()
        refillReset()
        battleSetup()
        copyCommand()
        print("FgaSetupChecklistTest passed")
    }

    static func facts(_ change: (inout FgaSetupFacts) -> Void) -> FgaSetupFacts {
        var facts = ready
        change(&facts)
        return facts
    }

    static func item(_ topic: FgaSetupItem.Topic, _ facts: FgaSetupFacts) -> FgaSetupItem? {
        FgaSetupChecklist.items(facts).first { $0.topic == topic }
    }

    static func mirrorClassification() {
        let large = FgaMirrorWindow(onscreen: true, size: CGSize(width: 868, height: 440))
        let small = FgaMirrorWindow(onscreen: true, size: CGSize(width: 150, height: 150))
        let away = FgaMirrorWindow(onscreen: false, size: CGSize(width: 868, height: 440))
        func classify(installed: Bool = true, running: Bool = true, hidden: Bool = false,
                      windows: [FgaMirrorWindow], minimized: Bool? = nil) -> FgaMirrorStatus {
            FgaMirrorStatus.classify(installed: installed, running: running, hidden: hidden,
                                     windows: windows, minimized: minimized)
        }
        let cases: [(FgaMirrorStatus, FgaMirrorStatus)] = [
            (classify(installed: false, running: false, windows: []), .notInstalled),
            (classify(running: false, windows: []), .notRunning),
            (classify(hidden: true, windows: [large]), .appHidden),
            (classify(windows: []), .noWindow),
            (classify(windows: [large]), .visible),
            (classify(windows: [small]), .tooSmall),
            (classify(windows: [away], minimized: true), .minimized),
            (classify(windows: [away], minimized: false), .otherSpace),
            (classify(windows: [away], minimized: nil), .offscreen),
        ]
        for (actual, expected) in cases {
            precondition(actual == expected, "mirror: expected \(expected), got \(actual)")
        }
        precondition(Set(cases.map(\.1)) == Set(FgaMirrorStatus.allCases), "every mirror status must be classified")
        precondition(classify(windows: [small, large]) == .visible, "a large onscreen window wins over a small one")
        precondition(classify(windows: [away, small], minimized: true) == .tooSmall,
                     "an onscreen window is not reported as minimized")
        precondition(FgaMirrorStatus.ownerNames == ["iPhone Mirroring", "iPhoneミラーリング"])
        precondition(FgaMirrorStatus.bundleIdentifier == "com.apple.ScreenContinuity")
        for status in FgaMirrorStatus.allCases {
            precondition(!status.label.isEmpty, "mirror label for \(status)")
        }
    }

    static func running(_ facts: FgaSetupFacts) -> FgaRunControls {
        FgaRunControls.evaluate(
            overlayState: .running, hasSelection: true, controlTargetMatches: true,
            snapshotState: "実行中", processToken: "t",
            pauseState: "available", stopAfterRun: "available",
            mirrorFrame: facts.mirror == .visible ? mirrorRect : nil,
            hidePlayButton: facts.hidePlayButton,
            permissionsGranted: facts.screenCapture && facts.accessibility
        )
    }

    static func sixStates() {
        precondition(FgaSetupChecklist.pending(ready).isEmpty,
                     "all-ready facts must have nothing pending: \(FgaSetupChecklist.pending(ready))")
        precondition(FgaSetupChecklist.items(ready).allSatisfy { $0.status == .ready })
        let order = FgaSetupChecklist.items(ready).map(\.topic)
        precondition(order == [.helpers, .screenCapture, .accessibility, .mirror, .reconnect, .service,
                               .floatingButton, .battleConfig, .party, .templates], "checklist order: \(order)")

        let notInstalled = facts { $0.missingHelpers = ["fgo", "farm-status"] }
        let oneGrant = facts { $0.accessibility = false }
        let minimized = facts { $0.mirror = .minimized }
        let otherSpace = facts { $0.mirror = .otherSpace }
        let reconnect = facts { $0.stoppedRunKind = "mirror_disconnected" }
        let hiddenButton = facts { $0.hidePlayButton = true }
        let states = [("未導入", notInstalled), ("許可片方なし", oneGrant), ("最小化", minimized),
                      ("別Space", otherSpace), ("再接続", reconnect), ("非表示設定", hiddenButton)]

        for (name, state) in states {
            let pending = FgaSetupChecklist.pending(state)
            precondition(!pending.isEmpty, "\(name): something must be pending")
            precondition(pending.allSatisfy { $0.action != nil }, "\(name): every pending item needs an action")
            precondition(pending.allSatisfy { !$0.detail.isEmpty }, "\(name): every pending item needs a detail")

            let controls = running(state)
            precondition(controls.isLive && controls.canStop, "\(name): a live run must be stoppable")
            precondition(controls.stopEntries.contains(.homeWindow) && controls.stopEntries.contains(.menuBar),
                         "\(name): Home and the menu bar must stop the run: \(controls.stopEntries)")
            if !controls.floatingVisible {
                precondition(!(controls.note ?? "").isEmpty, "\(name): explain why the floating button is gone")
                precondition(!controls.stopEntries.contains(.floatingButton), "\(name): hidden button is no stop entry")
            } else {
                precondition(controls.stopEntries.contains(.floatingButton), "\(name): visible button stops the run")
            }
        }

        let helpers = item(.helpers, notInstalled)
        precondition(helpers?.status == .blocked)
        precondition(helpers?.action == .copyCommand(FgaSetupChecklist.updateCommand(workspacePath: "/Users/x/repo")))
        precondition(helpers?.detail.contains("fgo") == true && helpers?.detail.contains("farm-status") == true)

        let blocked = FgaSetupChecklist.pending(oneGrant).filter { $0.status == .blocked }
        precondition(blocked.map(\.topic) == [.accessibility], "one grant missing: \(blocked.map(\.topic))")
        precondition(blocked.first?.action == .openPrivacySettings(.accessibility))
        precondition(item(.screenCapture, facts { $0.screenCapture = false })?.action == .openPrivacySettings(.screenCapture))

        for state in [minimized, otherSpace] {
            let mirror = item(.mirror, state)
            precondition(mirror?.status == .blocked && mirror?.action == .openMirroring, "mirror: \(String(describing: mirror))")
        }
        precondition(item(.mirror, facts { $0.mirror = .notInstalled })?.action == .openGuide(.setup))
        precondition(item(.mirror, facts { $0.mirror = .tooSmall })?.action == .recheck)
        for status in [FgaMirrorStatus.notRunning, .appHidden, .noWindow, .offscreen] {
            precondition(item(.mirror, facts { $0.mirror = status })?.action == .openMirroring, "mirror \(status)")
        }

        let again = item(.reconnect, reconnect)
        precondition(again?.status == .warning && again?.action == .openStoppedRun)
        precondition(again?.detail == RecoveryGuidance.next("mirror_disconnected"))
        precondition(item(.reconnect, facts { $0.stoppedRunKind = "budget_exhausted" })?.status == .ready,
                     "only a mirror disconnect is a reconnect item")

        let button = item(.floatingButton, hiddenButton)
        precondition(button?.status == .info && button?.detail.contains("メニューバー") == true)
        precondition(button?.action == .openMoreOptions)

        let stopped = item(.service, facts { $0.serviceRunning = false })
        precondition(stopped?.status == .info && stopped?.action == .startService)

        let noConfig = facts { $0.battle = nil }
        precondition(FgaSetupChecklist.pending(noConfig).map(\.topic) == [.battleConfig])
        precondition(item(.battleConfig, noConfig)?.status == .warning && item(.battleConfig, noConfig)?.action == .openBattleConfigs)

        func party(_ registration: FgaPartyRegistration, preview: Bool = true) -> FgaSetupFacts {
            facts { $0.battle = FgaBattleSetup(configId: "c1", configName: "周回A", party: registration, previewExists: preview) }
        }
        precondition(item(.party, party(.unbound))?.action == .openBattleConfig("c1"))
        precondition(item(.party, party(.noCatalog))?.action == .openGuide(.registration))
        precondition(item(.party, party(.unregistered("b")))?.action == .openGuide(.registration))
        precondition(item(.party, party(.imageMissing("a")))?.action == .openTemplateEditor)
        precondition(item(.party, party(.imageMissing("a")))?.status == .warning)
        let template = item(.templates, party(.ready("a"), preview: false))
        precondition(template?.status == .warning && template?.action == .openTemplateEditor)

        let line = FgaSetupChecklist.serviceLine(facts { $0.serviceRunning = false; $0.mirror = .minimized })
        precondition(line.contains("停止") && line.contains(FgaMirrorStatus.minimized.label), "service line: \(line)")

        precondition(FgaPrivacyPane.screenCapture.settingsURL
                     == "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        precondition(FgaPrivacyPane.accessibility.settingsURL
                     == "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        precondition(FgaGuide.setup.rawValue == "docs/macos-fga-setup.md" && FgaGuide.registration.rawValue == "README.md")
        let actions: [FgaSetupAction] = [.copyCommand("x"), .openMirroring, .openPrivacySettings(.screenCapture),
                                         .openPrivacySettings(.accessibility), .openStoppedRun, .startService,
                                         .openMoreOptions, .openBattleConfigs, .openBattleConfig("c1"),
                                         .openTemplateEditor, .openGuide(.setup), .openGuide(.registration), .recheck]
        precondition(actions.allSatisfy { !$0.label.isEmpty })
        precondition(Set(actions.map(\.label)).count == actions.count, "action labels must be distinguishable")
    }

    static func controls(overlay: FgaOverlayState = .running, selection: Bool = true, target: Bool = true,
                         state: String = "実行中",
                         token: String? = "t", pause: String? = "available", afterRun: String? = "available",
                         frame: CGRect? = mirrorRect, hide: Bool = false, granted: Bool = true) -> FgaRunControls {
        FgaRunControls.evaluate(overlayState: overlay, hasSelection: selection, controlTargetMatches: target,
                                snapshotState: state,
                                processToken: token, pauseState: pause, stopAfterRun: afterRun,
                                mirrorFrame: frame, hidePlayButton: hide, permissionsGranted: granted)
    }

    static func runControlRules() {
        let available = controls()
        precondition(available.canPause && !available.canResume, "available: pause only")
        precondition(available.floatingVisible && available.note == nil)
        precondition(available.stopEntries == [.floatingButton, .homeWindow, .menuBar])

        for paused in ["paused", "display_sleep"] {
            let resumable = controls(state: "一時停止", pause: paused)
            precondition(!resumable.canPause && resumable.canResume, "\(paused): resume only")
            let denied = controls(state: "一時停止", pause: paused, granted: false)
            precondition(!denied.canResume && !(denied.note ?? "").isEmpty, "\(paused) without permission")
            precondition(denied.canStop, "a missing permission never blocks stopping")
        }
        let unknown = controls(pause: nil)
        precondition(!unknown.canPause && !unknown.canResume, "nil pause state: neither")
        precondition(!controls(pause: "unavailable").canPause)

        let afterRun = controls(afterRun: "available")
        precondition(afterRun.canStopAfterRun && !afterRun.stopAfterRunPending)
        let pending = controls(afterRun: "pending")
        precondition(!pending.canStopAfterRun && pending.stopAfterRunPending)
        precondition(!controls(afterRun: nil).canStopAfterRun)

        let tokenless = controls(token: nil)
        precondition(tokenless.isLive && !tokenless.canStop && !tokenless.canPause && !tokenless.canStopAfterRun)
        precondition(tokenless.stopEntries.isEmpty)
        precondition(tokenless.note?.contains("起動元") == true, "tokenless note: \(String(describing: tokenless.note))")

        precondition(controls(state: "応答確認").canStop)
        precondition(controls(overlay: .paused, state: "一時停止", pause: "paused").canResume)

        let hidden = controls(hide: true)
        precondition(!hidden.floatingVisible && hidden.stopEntries == [.homeWindow, .menuBar])
        precondition(hidden.note?.contains("メニューバー") == true)
        let noMirror = controls(frame: nil)
        precondition(!noMirror.floatingVisible && !(noMirror.note ?? "").isEmpty)

        // Review Focus 5: a finished snapshot left behind while the button is idle.
        let stale = controls(overlay: .idle, state: "停止")
        precondition(!stale.isLive && stale.stopEntries.isEmpty && !stale.canStop && !stale.canPause)
        precondition(!controls(overlay: .idle, state: "実行中").isLive, "an idle overlay never makes a live run")
        precondition(!controls(overlay: .running, state: "終了").isLive, "a finished snapshot is not live")
        precondition(!controls(selection: false).isLive, "no selected run is not live")

        // A run started from the dialog has no run id until controlRun adopts the snapshot's.
        let untargeted = controls(target: false)
        precondition(!untargeted.canPause && untargeted.canStop && untargeted.canStopAfterRun,
                     "without a control target: no pause, stop stays")
        let untargetedPaused = controls(target: false, state: "一時停止", pause: "paused")
        precondition(!untargetedPaused.canResume && untargetedPaused.canStop, "without a control target: no resume")

        precondition(FgaRunControls.overlayState(snapshotState: "一時停止") == .paused)
        precondition(FgaRunControls.overlayState(snapshotState: "実行中") == .running)
        precondition(FgaRunControls.overlayState(snapshotState: "応答確認") == .running)

        // A pause or resume only changes the face; the open status or safety modal stays.
        let faces: [(FgaOverlayState, FgaOverlayState, FgaOverlayFaceUpdate)] = [
            (.running, .paused, .keepDialog), (.paused, .running, .keepDialog),
            (.running, .running, .none), (.paused, .paused, .none),
            (.idle, .running, .reset), (.showingDialog, .running, .reset),
            (.summary, .running, .reset), (.detecting, .paused, .reset),
        ]
        for (current, next, expected) in faces {
            let actual = FgaRunControls.faceUpdate(current: current, next: next)
            precondition(actual == expected, "face \(current)→\(next): expected \(expected), got \(actual)")
        }
    }

    static func controlRun() {
        let profile = "/Users/x/repo/.local/fga/battle/c1.yaml"
        func run(_ selectionRun: String?, _ snapshotRun: String, profile other: String = profile) -> String? {
            FgaRunControls.controlRun(selectionRun: selectionRun, selectionProfile: profile,
                                      snapshotRun: snapshotRun, snapshotProfile: other)
        }
        precondition(run(nil, "r1") == "r1", "a selection without a run adopts the snapshot's run")
        precondition(run("r1", "r1") == "r1", "the same run")
        precondition(run("r0", "r1") == nil, "never another run")
        precondition(run(nil, "") == nil && run("r1", "") == nil, "a snapshot without a run")
        precondition(run(nil, "r1", profile: "/Users/x/repo/.local/fga/battle/c2.yaml") == nil, "another profile")
        precondition(run(nil, "r1", profile: "/Users/x/repo/.local/fga/battle/./c1.yaml") == "r1",
                     "the same file written another way")
    }

    static func interpret(_ status: Int32, _ stdout: String, _ stderr: String = "") -> FgaModeDetection {
        FgaModeDetection.interpret(status: status, stdout: Data(stdout.utf8), stderr: Data(stderr.utf8))
    }

    static func isUnknown(_ detection: FgaModeDetection) -> Bool {
        if case .unknownScreen(let reason) = detection.outcome { return !reason.isEmpty }
        return false
    }

    static func detection() {
        let friend = interpret(0, #"{"mode":"friend_points","screen":"friend_points_result","profile":"p.yaml"}"#)
        precondition(friend.outcome == .detected(.friendGacha, screen: "friend_points_result", recognitionOnly: false),
                     "friend points: \(friend.outcome)")
        precondition(friend.detectedMode == .friendGacha)

        let names: [(String, FgaScriptMode)] = [
            ("battle", .battle), ("support_image_maker", .supportImageMaker), ("friend_points", .friendGacha),
            ("lottery", .lottery), ("gifts", .giftBox), ("servant_enhance", .servantEnhancement),
            ("skill_enhance", .skillUpgrade), ("craft_essence_enhance", .ceBomb),
        ]
        for (name, mode) in names {
            precondition(FgaModeDetection.engineMode(name) == mode, "engine mode \(name)")
        }
        precondition(Set(names.map(\.1)) == Set(FgaScriptMode.allCases), "every script mode has an engine name")
        for alias in ["friend_gacha", "gift_box", "fp", "Battle", ""] {
            precondition(FgaModeDetection.engineMode(alias) == nil, "alias \(alias) must not be accepted")
        }

        let recognition = interpret(0, #"{"mode":"lottery","screen":"lottery","profile":"p.yaml","recognition_only":true}"#)
        precondition(recognition.outcome == .detected(.lottery, screen: "lottery", recognitionOnly: true))
        precondition(recognition.detail?.contains("画面判別用") == true)
        precondition(friend.detail?.contains("画面判別用") != true)

        // Review Focus 1: anyhow's multi-line failure keeps the first reason and adds the deepest cause.
        let failed = interpret(1, "", "Error: 登録済みの画面に一致しません\n\nCaused by:\n    x")
        precondition(failed.outcome == .unknownScreen("登録済みの画面に一致しません（原因: x）"), "failure: \(failed.outcome)")
        precondition(failed.detail == "登録済みの画面に一致しません（原因: x）")
        let chained = interpret(1, "", "Error: 画面を読み取れません\n\nCaused by:\n    0: 画像を保存できません\n    1: 権限がありません\n")
        precondition(chained.outcome == .unknownScreen("画面を読み取れません（原因: 権限がありません）"),
                     "several causes: \(chained.outcome)")
        precondition(interpret(1, "", "Error: 一致しません\n").outcome == .unknownScreen("一致しません"),
                     "no cause section adds nothing")
        precondition(isUnknown(interpret(2, "", "")), "a silent failure is still an unknown screen")
        precondition(isUnknown(interpret(1, #"{"mode":"battle"}"#, "Error: x")), "a failure never trusts stdout")

        // Review Focus 2: success without a usable mode never falls back silently.
        for stdout in ["", "not json", #"{"mode":"unknown_mode"}"#, #"{"screen":"x"}"#, "[]", #"{"mode":3}"#] {
            precondition(isUnknown(interpret(0, stdout)), "stdout \(stdout) must be an unknown screen")
        }

        let notRun = FgaModeDetection.notRun("照合する設定がありません")
        precondition(notRun.outcome == .notRun("照合する設定がありません") && notRun.detectedMode == nil)
        precondition(friend.initialMode(fallback: .lottery) == .friendGacha)
        precondition(failed.initialMode(fallback: .lottery) == .lottery)
        precondition(notRun.initialMode(fallback: .lottery) == .lottery)
        precondition(friend.headline.contains(FgaScriptMode.friendGacha.label))
        precondition(failed.headline != notRun.headline && !failed.headline.isEmpty && !notRun.headline.isEmpty)
        precondition(notRun.detail == "照合する設定がありません")
    }

    static func manualChoiceKeepsBlockers() {
        let none = facts {
            $0.screenCapture = false
            $0.accessibility = false
            $0.missingHelpers = FgaSetupFacts.helperNames
            $0.mirror = .minimized
        }
        let battle = interpret(0, #"{"mode":"battle","screen":"support","profile":"q.yaml"}"#)
        let detections: [FgaModeDetection?] = [battle, interpret(1, "", "Error: 登録済みの画面に一致しません"),
                                               .notRun("detect-mode を起動できません"), nil]
        let summaries = detections.map {
            FgaStartDialog.summary(detection: $0, selected: .battle, facts: none, selectedConfigId: nil, materialsMissing: true)
        }
        let reference = summaries[0].blockers
        precondition(!reference.isEmpty, "missing permissions must block a battle start")
        for summary in summaries {
            precondition(summary.blockers == reference, "blockers must not depend on the detection result")
            precondition(!summary.canStart)
        }
        precondition(reference.map(\.topic) == [.helpers, .screenCapture, .accessibility, .mirror, .battleConfig, .materials],
                     "battle blockers: \(reference.map(\.topic))")
        precondition(reference.allSatisfy { $0.status == .blocked && $0.action != nil })
        precondition(reference[0].detail.contains("fgo") && reference[0].detail.contains("farm-status"))
        precondition(!reference[0].detail.contains("panel-action"), "only the battle helpers are named")

        precondition(!summaries[0].isManualChoice, "a confirmed detection is not a manual choice")
        precondition(summaries[0].headline.contains(FgaScriptMode.battle.label))
        for summary in summaries.dropFirst() {
            precondition(summary.isManualChoice && summary.headline.contains("手動"), "manual headline: \(summary.headline)")
        }
        precondition(summaries[1].detail?.contains("登録済みの画面に一致しません") == true)
        let changed = FgaStartDialog.summary(detection: battle, selected: .lottery, facts: none,
                                             selectedConfigId: nil, materialsMissing: false)
        precondition(changed.isManualChoice && changed.headline.contains("手動"))

        let readyBattle = FgaStartDialog.summary(detection: battle, selected: .battle, facts: ready,
                                                 selectedConfigId: "c1", materialsMissing: false)
        precondition(readyBattle.canStart && readyBattle.blockers.isEmpty && readyBattle.warnings.isEmpty)
        let warned = FgaStartDialog.summary(
            detection: battle, selected: .battle,
            facts: facts {
                $0.battle = FgaBattleSetup(configId: "c1", configName: "周回A", party: .imageMissing("a"), previewExists: false)
                $0.stoppedRunKind = "mirror_disconnected"
            },
            selectedConfigId: "c1", materialsMissing: false)
        precondition(warned.canStart && warned.warnings.map(\.topic) == [.party, .templates, .reconnect],
                     "battle warnings: \(warned.warnings.map(\.topic))")
        let otherConfig = FgaStartDialog.summary(
            detection: battle, selected: .battle,
            facts: facts { $0.battle = FgaBattleSetup(configId: "c1", configName: "周回A", party: .unbound, previewExists: false) },
            selectedConfigId: "c2", materialsMissing: false)
        precondition(otherConfig.warnings.isEmpty, "facts about another config must not warn")
        let materials = FgaStartDialog.summary(detection: battle, selected: .battle, facts: ready,
                                               selectedConfigId: "c1", materialsMissing: true)
        precondition(materials.blockers.map(\.topic) == [.materials] && materials.blockers[0].action == .openBattleConfig("c1"))

        let friend = FgaStartDialog.summary(detection: nil, selected: .friendGacha,
                                            facts: facts { $0.accessibility = false },
                                            selectedConfigId: nil, materialsMissing: true)
        precondition(friend.canStart, "accessibility alone must not block a non-battle start: \(friend.blockers.map(\.topic))")
        precondition(friend.warnings.map(\.topic) == [.accessibility] && friend.warnings[0].status == .warning)
        let noCapture = FgaStartDialog.summary(detection: nil, selected: .friendGacha,
                                               facts: facts { $0.screenCapture = false },
                                               selectedConfigId: nil, materialsMissing: false)
        precondition(!noCapture.canStart && noCapture.blockers.map(\.topic) == [.screenCapture])
        let panelBlockers = FgaStartDialog.summary(detection: nil, selected: .giftBox, facts: none,
                                                   selectedConfigId: nil, materialsMissing: true).blockers
        precondition(panelBlockers.map(\.topic) == [.helpers, .screenCapture, .mirror], "panel: \(panelBlockers.map(\.topic))")
        precondition(panelBlockers[0].detail.contains("panel-action") && !panelBlockers[0].detail.contains("fgo"))

        let crops = FgaStartDialog.summary(detection: nil, selected: .supportImageMaker, facts: none,
                                           selectedConfigId: nil, materialsMissing: true)
        precondition(crops.blockers.map(\.topic) == [.helpers], "support images: \(crops.blockers.map(\.topic))")
        precondition(crops.blockers[0].detail.contains("support-crops") && !crops.blockers[0].detail.contains("fgo"))
        precondition(crops.warnings.map(\.topic) == [.screenCapture, .mirror] && crops.warnings.allSatisfy { $0.status == .warning })
        precondition(FgaStartDialog.summary(detection: nil, selected: .supportImageMaker,
                                            facts: facts { $0.missingHelpers = ["fgo", "farm-status", "panel-action"] },
                                            selectedConfigId: nil, materialsMissing: false).canStart)

        precondition(FgaStartDialog.requiredHelpers(.battle) == ["fgo", "farm-status"])
        precondition(FgaStartDialog.requiredHelpers(.supportImageMaker) == ["support-crops"])
        for mode in FgaScriptMode.allCases where mode != .battle && mode != .supportImageMaker {
            precondition(FgaStartDialog.requiredHelpers(mode) == ["panel-action"], "helpers for \(mode)")
        }

        var limited = FgaRefillPrefs()
        limited.shouldLimitMats = true
        var config = FgaBattleConfig()
        precondition(FgaStartDialog.missingMaterialSelection(config: config, refill: limited))
        precondition(FgaStartDialog.missingMaterialSelection(config: nil, refill: limited))
        precondition(!FgaStartDialog.missingMaterialSelection(config: config, refill: FgaRefillPrefs()))
        config.materials = ["m"]
        precondition(!FgaStartDialog.missingMaterialSelection(config: config, refill: limited))
        config.materials = []
        config.lootSource = .legacy
        precondition(!FgaStartDialog.missingMaterialSelection(config: config, refill: limited))
    }

    static func refillReset() {
        precondition(FgaRefillPrefs().limitsAreDefault)
        var refill = FgaRefillPrefs()
        refill.resources = [.gold, .silver]
        refill.shouldLimitRuns = true
        refill.limitRuns = 5
        refill.shouldLimitMats = true
        refill.limitMats = 3
        refill.shouldLimitCEs = true
        refill.limitCEs = 2
        precondition(!refill.limitsAreDefault)
        refill.resetLimits()
        precondition(!refill.shouldLimitRuns && !refill.shouldLimitMats && !refill.shouldLimitCEs)
        precondition(refill.limitRuns == 1 && refill.limitMats == 1 && refill.limitCEs == 1)
        precondition(refill.resources == [.gold, .silver], "reset must keep the refill resources")
        precondition(refill.limitsAreDefault)
        var countOnly = FgaRefillPrefs()
        countOnly.limitCEs = 4
        precondition(!countOnly.limitsAreDefault, "a changed count is not the default even when its limit is off")
    }

    static func battleSetup() {
        precondition(FgaBattleSetup.registrationDirectory(server: .jp) == ".local")
        precondition(FgaBattleSetup.registrationDirectory(server: .en) == ".local/servers/en")
        precondition(FgaBattleSetup.registrationDirectory(server: .kr) == ".local/servers/kr")

        let catalog = Data(#"{"parties":{"a":"a.png"}}"#.utf8)
        func config(_ partyKey: String?) -> FgaBattleConfig {
            var config = FgaBattleConfig()
            config.id = "c1"
            config.name = "周回A"
            config.macBinding = partyKey.map { FgaMacBinding(partyKey: $0) }
            return config
        }
        func evaluate(_ config: FgaBattleConfig, yaml: String? = nil, catalog: Data?,
                      files: Set<String> = []) -> FgaBattleSetup {
            FgaBattleSetup.evaluate(config: config, baseYamlText: yaml, catalogData: catalog,
                                    fileExists: { files.contains($0) })
        }

        let unbound = evaluate(config(nil), catalog: catalog, files: ["a.png"])
        precondition(unbound.party == .unbound && unbound.configId == "c1" && unbound.configName == "周回A")
        precondition(evaluate(config("  "), catalog: catalog).party == .unbound, "a blank party key is unbound")
        precondition(evaluate(config("a"), catalog: nil).party == .noCatalog)
        // Review Focus 4: a broken catalog is "no registration", never a crash.
        for broken in ["not json", #"{"parties":[]}"#, #"{"parties":{"a":1}}"#, "[]"] {
            precondition(evaluate(config("a"), catalog: Data(broken.utf8)).party == .noCatalog, "catalog \(broken)")
        }
        precondition(evaluate(config("b"), catalog: catalog, files: ["a.png"]).party == .unregistered("b"))
        precondition(evaluate(config("a"), catalog: catalog).party == .imageMissing("a"))
        precondition(evaluate(config("a"), catalog: catalog, files: ["a.png"]).party == .ready("a"))
        precondition(evaluate(config(nil), yaml: "quest: x\nparty: a\n", catalog: catalog, files: ["a.png"]).party == .ready("a"))
        precondition(evaluate(config(nil), yaml: "party: \"a\"\n", catalog: catalog, files: ["a.png"]).party == .ready("a"))
        precondition(evaluate(config(nil), yaml: "turns:\n  party: a\n", catalog: catalog).party == .unbound,
                     "only a top-level party key binds a party")
        precondition(evaluate(config("a"), yaml: "party: b\n", catalog: catalog, files: ["a.png"]).party == .ready("a"),
                     "the bound party key wins over the base YAML")

        precondition(evaluate(config("a"), catalog: catalog, files: ["a.png", "templates/preview.json"]).previewExists)
        precondition(!evaluate(config("a"), catalog: catalog, files: ["a.png"]).previewExists)
        let mapped = Data(#"{"parties":{"a":"a.png"},"party_templates":{"a":"t2"}}"#.utf8)
        precondition(evaluate(config("a"), catalog: mapped, files: ["a.png", "t2/preview.json"]).previewExists)
        precondition(!evaluate(config("a"), catalog: mapped, files: ["a.png", "templates/preview.json"]).previewExists,
                     "a party with its own templates must not use the shared folder")
        precondition(evaluate(config("b"), catalog: mapped, files: ["templates/preview.json"]).previewExists)
        precondition(evaluate(config(nil), catalog: nil, files: ["templates/preview.json"]).previewExists)
    }

    static func copyCommand() {
        // Review Focus 3: the copied command survives spaces and quotes in the path.
        precondition(FgaSetupChecklist.updateCommand(workspacePath: "/Users/x/it's dir")
                     == "cd '/Users/x/it'\\''s dir' && scripts/monitor/install.sh --runtime-only")
        precondition(FgaSetupChecklist.updateCommand(workspacePath: "/Users/x/repo")
                     == "cd '/Users/x/repo' && scripts/monitor/install.sh --runtime-only")
    }
}
