import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

// SwiftUI-free decisions for the setup checklist, the start dialog and the stop
// controls. Views only display these results; FgaSetupProbe gathers the facts.

enum FgaMirrorStatus: String, CaseIterable {
    case notInstalled, notRunning, appHidden, noWindow, visible, tooSmall, minimized, otherSpace, offscreen

    /// Same owner names as FgaOverlayController.locateIPhoneMirroringFrame.
    static let ownerNames: Set<String> = ["iPhone Mirroring", "iPhoneミラーリング"]
    static let bundleIdentifier = "com.apple.ScreenContinuity"

    /// `minimized` is the AX answer for an offscreen window, nil when AX could not tell.
    static func classify(installed: Bool, running: Bool, hidden: Bool,
                         windows: [FgaMirrorWindow], minimized: Bool?) -> FgaMirrorStatus {
        guard installed else { return .notInstalled }
        guard running else { return .notRunning }
        guard !hidden else { return .appHidden }
        guard !windows.isEmpty else { return .noWindow }
        let shown = windows.filter(\.onscreen)
        if shown.contains(where: \.isLargeEnough) { return .visible }
        if !shown.isEmpty { return .tooSmall }
        switch minimized {
        case true?: return .minimized
        case false?: return .otherSpace
        case nil: return .offscreen
        }
    }

    var label: String {
        switch self {
        case .notInstalled: return "iPhoneミラーリングが見つかりません"
        case .notRunning: return "iPhoneミラーリングが起動していません"
        case .appHidden: return "iPhoneミラーリングが隠されています"
        case .noWindow: return "iPhoneミラーリングのウィンドウがありません"
        case .visible: return "表示中"
        case .tooSmall: return "ウィンドウが小さすぎます（200×200pt 以上が必要）"
        case .minimized: return "Dock にしまわれています（最小化）"
        case .otherSpace: return "別のデスクトップ（Space）にあります"
        case .offscreen: return "画面に表示されていません"
        }
    }
}

struct FgaMirrorWindow: Equatable {
    var onscreen: Bool
    var size: CGSize

    /// The floating button needs the same 200×200pt window as locateIPhoneMirroringFrame.
    var isLargeEnough: Bool { size.width >= 200 && size.height >= 200 }
}

enum FgaPartyRegistration: Equatable {
    case unbound
    case noCatalog
    case unregistered(String)
    case imageMissing(String)
    case ready(String)
}

struct FgaBattleSetup: Equatable {
    var configId: String
    var configName: String
    var party: FgaPartyRegistration
    var previewExists: Bool

    /// Rust's GameServer::registration: JP uses the root, other servers a subfolder.
    static func registrationDirectory(server: FgaGameServer) -> String {
        server == .jp ? ".local" : ".local/servers/" + server.rawValue.lowercased()
    }

    /// `fileExists` receives paths relative to the registration directory.
    static func evaluate(config: FgaBattleConfig, baseYamlText: String?, catalogData: Data?,
                         fileExists: (String) -> Bool) -> FgaBattleSetup {
        let boundKey = config.macBinding?.partyKey?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let partyName = boundKey.isEmpty ? topLevelParty(baseYamlText) : boundKey
        let catalog = catalogData
            .flatMap { try? JSONSerialization.jsonObject(with: $0) }
            .flatMap { $0 as? [String: Any] }
        let parties = catalog?["parties"] as? [String: String]
        let folders = catalog?["party_templates"] as? [String: String] ?? [:]

        let party: FgaPartyRegistration
        if let partyName, let parties {
            if let image = parties[partyName] {
                party = fileExists(image) ? .ready(partyName) : .imageMissing(partyName)
            } else {
                party = .unregistered(partyName)
            }
        } else {
            party = partyName == nil ? .unbound : .noCatalog
        }

        // Rust's template_dir: a mapped folder must be a direct child name.
        let mapped = partyName.flatMap { folders[$0] }
        let previewExists: Bool
        if let mapped {
            previewExists = !mapped.isEmpty && mapped != "." && mapped != ".." && !mapped.contains("/")
                && fileExists(mapped + "/preview.json")
        } else {
            previewExists = fileExists("templates/preview.json")
        }
        return FgaBattleSetup(configId: config.id, configName: config.name, party: party, previewExists: previewExists)
    }

    /// Same rule as FgaYamlCompiler's top-level scalar lookup for `party:`.
    private static func topLevelParty(_ text: String?) -> String? {
        guard let text else { return nil }
        for line in text.components(separatedBy: .newlines)
        where !line.hasPrefix(" ") && !line.hasPrefix("\t") && line.hasPrefix("party:") {
            let value = String(line.dropFirst("party:".count))
                .trimmingCharacters(in: .whitespaces)
                .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
            return value.isEmpty ? nil : value
        }
        return nil
    }
}

struct FgaSetupFacts: Equatable {
    static let helperNames = ["fgo", "farm-status", "support-crops", "panel-action", "detect-mode"]

    // The defaults describe a machine where nothing is ready yet.
    var workspacePath: String = ""
    var missingHelpers: [String] = FgaSetupFacts.helperNames
    var screenCapture: Bool = false
    var accessibility: Bool = false
    var mirror: FgaMirrorStatus = .notInstalled
    var serviceRunning: Bool = false
    var hidePlayButton: Bool = false
    var battle: FgaBattleSetup? = nil
    var stoppedRunKind: String? = nil
}

enum FgaPrivacyPane: Equatable {
    case screenCapture, accessibility

    var settingsURL: String {
        switch self {
        case .screenCapture: return "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        case .accessibility: return "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
    }
}

enum FgaGuide: String {
    case setup = "docs/macos-fga-setup.md"
    case registration = "README.md"
}

enum FgaSetupAction: Equatable {
    case copyCommand(String)
    case openMirroring
    case openPrivacySettings(FgaPrivacyPane)
    case openStoppedRun
    case startService
    case openMoreOptions
    case openBattleConfigs
    case openBattleConfig(String)
    case openTemplateEditor
    case openGuide(FgaGuide)
    case recheck

    var label: String {
        switch self {
        case .copyCommand: return "更新コマンドをコピー"
        case .openMirroring: return "iPhoneミラーリングを開く"
        case .openPrivacySettings(.screenCapture): return "画面収録の設定を開く"
        case .openPrivacySettings(.accessibility): return "アクセシビリティの設定を開く"
        case .openStoppedRun: return "停止理由と再開を開く"
        case .startService: return "サービスを開始"
        case .openMoreOptions: return "詳細設定を開く"
        case .openBattleConfigs: return "周回設定の一覧を開く"
        case .openBattleConfig: return "周回設定の詳細を開く"
        case .openTemplateEditor: return "テンプレート切り出しを開く"
        case .openGuide(.setup): return "準備ガイドを開く"
        case .openGuide(.registration): return "登録手順（README）を開く"
        case .recheck: return "再確認"
        }
    }
}

struct FgaSetupItem: Equatable, Identifiable {
    enum Topic: String {
        case helpers, screenCapture, accessibility, mirror, reconnect, service, floatingButton
        case battleConfig, materials, party, templates
    }

    /// blocked: every start needs it. warning: a battle start or a later check may stop.
    /// info: a setting worth knowing. Anything but ready carries an action.
    enum Status {
        case ready, blocked, warning, info
    }

    var topic: Topic
    var title: String
    var status: Status
    var detail: String
    var action: FgaSetupAction?

    var id: String { topic.rawValue }
}

enum FgaSetupChecklist {
    static func items(_ facts: FgaSetupFacts) -> [FgaSetupItem] {
        var items = [
            helpers(facts, required: FgaSetupFacts.helperNames),
            screenCapture(facts),
            accessibility(facts),
            mirror(facts),
            reconnect(facts),
            service(facts),
            floatingButton(facts),
            battleConfig(facts),
        ]
        if let battle = facts.battle {
            items += [party(battle), templates(battle)]
        }
        return items
    }

    static func pending(_ facts: FgaSetupFacts) -> [FgaSetupItem] {
        items(facts).filter { $0.status != .ready }
    }

    static func serviceLine(_ facts: FgaSetupFacts) -> String {
        let service = facts.serviceRunning ? "サービス稼働中" : "サービス停止中"
        let line = "\(service) — iPhoneミラーリング: \(facts.mirror.label)"
        let blocked = pending(facts).filter { $0.status == .blocked }.count
        return blocked == 0 ? line : line + "・必須の未対応 \(blocked)件"
    }

    static func updateCommand(workspacePath: String) -> String {
        "cd '" + workspacePath.replacingOccurrences(of: "'", with: #"'\''"#)
            + "' && scripts/monitor/install.sh --runtime-only"
    }

    fileprivate static func helpers(_ facts: FgaSetupFacts, required: [String]) -> FgaSetupItem {
        let missing = required.filter { facts.missingHelpers.contains($0) }
        guard !missing.isEmpty else {
            return FgaSetupItem(topic: .helpers, title: "補助プログラム", status: .ready,
                                detail: "target/debug に揃っています。", action: nil)
        }
        return FgaSetupItem(
            topic: .helpers, title: "補助プログラム", status: .blocked,
            detail: "target/debug に \(missing.joined(separator: "、")) がありません。コピーしたコマンドをターミナルで実行してください。",
            action: .copyCommand(updateCommand(workspacePath: facts.workspacePath)))
    }

    fileprivate static func screenCapture(_ facts: FgaSetupFacts) -> FgaSetupItem {
        facts.screenCapture
            ? FgaSetupItem(topic: .screenCapture, title: "画面収録", status: .ready, detail: "許可済みです。", action: nil)
            : FgaSetupItem(topic: .screenCapture, title: "画面収録", status: .blocked,
                           detail: "システム設定で FGO 周回モニターを許可し、アプリを開き直してください。",
                           action: .openPrivacySettings(.screenCapture))
    }

    fileprivate static func accessibility(_ facts: FgaSetupFacts) -> FgaSetupItem {
        facts.accessibility
            ? FgaSetupItem(topic: .accessibility, title: "アクセシビリティ", status: .ready, detail: "許可済みです。", action: nil)
            : FgaSetupItem(topic: .accessibility, title: "アクセシビリティ", status: .blocked,
                           detail: "システム設定で FGO 周回モニターを許可してください。",
                           action: .openPrivacySettings(.accessibility))
    }

    fileprivate static func mirror(_ facts: FgaSetupFacts) -> FgaSetupItem {
        let next: (detail: String, action: FgaSetupAction)
        switch facts.mirror {
        case .visible:
            return FgaSetupItem(topic: .mirror, title: "iPhoneミラーリング", status: .ready,
                                detail: FgaMirrorStatus.visible.label, action: nil)
        case .notInstalled:
            next = ("準備ガイドで必要な macOS と iPhone を確認してください。", .openGuide(.setup))
        case .notRunning, .noWindow:
            next = ("iPhoneミラーリングを開き、iPhone の画面を表示してください。", .openMirroring)
        case .appHidden:
            next = ("iPhoneミラーリングを開いて表示してください。", .openMirroring)
        case .tooSmall:
            next = ("ウィンドウを大きくしてから再確認してください。", .recheck)
        case .minimized:
            next = ("iPhoneミラーリングを開くと Dock から戻ります。", .openMirroring)
        case .otherSpace:
            next = ("iPhoneミラーリングを開くと、そのデスクトップへ移動します。", .openMirroring)
        case .offscreen:
            next = ("iPhoneミラーリングを開いて、画面内に表示してください。", .openMirroring)
        }
        return FgaSetupItem(topic: .mirror, title: "iPhoneミラーリング", status: .blocked,
                            detail: facts.mirror.label + "。" + next.detail, action: next.action)
    }

    fileprivate static func reconnect(_ facts: FgaSetupFacts) -> FgaSetupItem {
        facts.stoppedRunKind == "mirror_disconnected"
            ? FgaSetupItem(topic: .reconnect, title: "再接続", status: .warning,
                           detail: RecoveryGuidance.next("mirror_disconnected"), action: .openStoppedRun)
            : FgaSetupItem(topic: .reconnect, title: "再接続", status: .ready,
                           detail: "ミラーリング切断で停止した実行はありません。", action: nil)
    }

    fileprivate static func service(_ facts: FgaSetupFacts) -> FgaSetupItem {
        facts.serviceRunning
            ? FgaSetupItem(topic: .service, title: "サービス（▶）", status: .ready,
                           detail: "iPhoneミラーリングが表示されていると ▶ が出ます。", action: nil)
            : FgaSetupItem(topic: .service, title: "サービス（▶）", status: .info,
                           detail: "サービスを開始すると、iPhoneミラーリングの上に ▶ が出ます。", action: .startService)
    }

    fileprivate static func floatingButton(_ facts: FgaSetupFacts) -> FgaSetupItem {
        facts.hidePlayButton
            ? FgaSetupItem(topic: .floatingButton, title: "浮動ボタン", status: .info,
                           detail: "実行中は浮動ボタンを隠す設定です。停止・一時停止は Home の実行中カードとメニューバー「FGA」から行えます。",
                           action: .openMoreOptions)
            : FgaSetupItem(topic: .floatingButton, title: "浮動ボタン", status: .ready,
                           detail: "実行中は浮動ボタンから停止・一時停止できます。", action: nil)
    }

    fileprivate static func battleConfig(_ facts: FgaSetupFacts) -> FgaSetupItem {
        guard let battle = facts.battle else {
            return FgaSetupItem(topic: .battleConfig, title: "周回設定", status: .warning,
                                detail: "周回設定がありません。周回するには作成するか取り込んでください。",
                                action: .openBattleConfigs)
        }
        return FgaSetupItem(topic: .battleConfig, title: "周回設定", status: .ready,
                            detail: "選択中: \(battle.configName)", action: nil)
    }

    fileprivate static func party(_ battle: FgaBattleSetup) -> FgaSetupItem {
        let title = "パーティ（編成画像）"
        switch battle.party {
        case .ready(let name):
            return FgaSetupItem(topic: .party, title: title, status: .ready,
                                detail: "「\(name)」の編成画像があります。", action: nil)
        case .unbound:
            return FgaSetupItem(topic: .party, title: title, status: .warning,
                                detail: "「\(battle.configName)」にパーティが紐付いていません。",
                                action: .openBattleConfig(battle.configId))
        case .noCatalog:
            return FgaSetupItem(topic: .party, title: title, status: .warning,
                                detail: "登録情報（catalog.json）がないか、読み取れません。",
                                action: .openGuide(.registration))
        case .unregistered(let name):
            return FgaSetupItem(topic: .party, title: title, status: .warning,
                                detail: "「\(name)」が catalog.json の parties に登録されていません。",
                                action: .openGuide(.registration))
        case .imageMissing(let name):
            return FgaSetupItem(topic: .party, title: title, status: .warning,
                                detail: "「\(name)」の編成画像がありません。",
                                action: .openTemplateEditor)
        }
    }

    fileprivate static func templates(_ battle: FgaBattleSetup) -> FgaSetupItem {
        battle.previewExists
            ? FgaSetupItem(topic: .templates, title: "手本", status: .ready, detail: "preview.json があります。", action: nil)
            : FgaSetupItem(topic: .templates, title: "手本", status: .warning,
                           detail: "手本（preview.json）がありません。", action: .openTemplateEditor)
    }
}

struct FgaModeDetection: Equatable {
    enum Outcome: Equatable {
        case detected(FgaScriptMode, screen: String, recognitionOnly: Bool)
        case unknownScreen(String)
        case notRun(String)
    }

    var outcome: Outcome

    /// The snake_case names detect-mode prints (src/native_vision/mode_detect.rs). No aliases.
    static func engineMode(_ name: String) -> FgaScriptMode? {
        switch name {
        case "battle": return .battle
        case "support_image_maker": return .supportImageMaker
        case "friend_points": return .friendGacha
        case "lottery": return .lottery
        case "gifts": return .giftBox
        case "servant_enhance": return .servantEnhancement
        case "skill_enhance": return .skillUpgrade
        case "craft_essence_enhance": return .ceBomb
        default: return nil
        }
    }

    static func interpret(status: Int32, stdout: Data, stderr: Data) -> FgaModeDetection {
        guard status == 0 else {
            // anyhow prints "Error: <reason>", then a blank line, "Caused by:" and the causes,
            // numbered "N: " when there are several. The last one is the deepest cause.
            let lines = String(decoding: stderr, as: UTF8.self)
                .components(separatedBy: .newlines)
                .map { $0.trimmingCharacters(in: .whitespaces) }
            let causedBy = lines.firstIndex(of: "Caused by:")
            let reason = lines[..<(causedBy ?? lines.endIndex)]
                .lazy
                .map { line -> String in
                    line.hasPrefix("Error:") ? line.dropFirst("Error:".count).trimmingCharacters(in: .whitespaces) : line
                }
                .first { !$0.isEmpty }
            let cause = causedBy
                .flatMap { index in lines[(index + 1)...].last { !$0.isEmpty } }
                .map { $0.replacingOccurrences(of: #"^\d+:\s*"#, with: "", options: .regularExpression) }
            var text = reason ?? "画面判別が終了コード \(status) で終了しました"
            if let cause, !cause.isEmpty {
                text += "（原因: \(cause)）"
            }
            return FgaModeDetection(outcome: .unknownScreen(text))
        }
        guard let object = (try? JSONSerialization.jsonObject(with: stdout)) as? [String: Any] else {
            return FgaModeDetection(outcome: .unknownScreen("画面判別の結果を読み取れません"))
        }
        guard let name = object["mode"] as? String, let mode = engineMode(name) else {
            let reason = object["mode"].map { "判別結果のモード「\($0)」に対応していません" } ?? "判別結果にモードがありません"
            return FgaModeDetection(outcome: .unknownScreen(reason))
        }
        return FgaModeDetection(outcome: .detected(
            mode,
            screen: object["screen"] as? String ?? "",
            recognitionOnly: object["recognition_only"] as? Bool ?? false))
    }

    static func notRun(_ reason: String) -> FgaModeDetection {
        FgaModeDetection(outcome: .notRun(reason))
    }

    var detectedMode: FgaScriptMode? {
        if case .detected(let mode, _, _) = outcome { return mode }
        return nil
    }

    func initialMode(fallback: FgaScriptMode) -> FgaScriptMode {
        detectedMode ?? fallback
    }

    var headline: String {
        switch outcome {
        case .detected(let mode, _, _): return "判別結果: \(mode.label)"
        case .unknownScreen: return "画面を判別できませんでした"
        case .notRun: return "画面を判別していません"
        }
    }

    var detail: String? {
        switch outcome {
        case .detected(_, let screen, let recognitionOnly):
            let matched = screen.isEmpty ? "" : "一致した画面: \(screen)"
            let note = recognitionOnly ? "この設定は画面判別用のため、開始できない場合があります。" : ""
            let text = [matched, note].filter { !$0.isEmpty }.joined(separator: "\n")
            return text.isEmpty ? nil : text
        case .unknownScreen(let reason), .notRun(let reason):
            return reason
        }
    }
}

struct FgaStartDialogSummary: Equatable {
    var headline: String
    var detail: String?
    var isManualChoice: Bool
    var blockers: [FgaSetupItem]
    var warnings: [FgaSetupItem]

    var canStart: Bool { blockers.isEmpty }
}

enum FgaStartDialog {
    static func requiredHelpers(_ mode: FgaScriptMode) -> [String] {
        switch mode {
        case .battle: return ["fgo", "farm-status"]
        case .supportImageMaker: return ["support-crops"]
        case .friendGacha, .lottery, .giftBox, .ceBomb, .skillUpgrade, .servantEnhancement: return ["panel-action"]
        }
    }

    /// The start dialog's existing rule: a material limit needs tracked materials unless legacy loot is kept.
    static func missingMaterialSelection(config: FgaBattleConfig?, refill: FgaRefillPrefs) -> Bool {
        config?.lootSource != .legacy
            && refill.shouldLimitMats
            && (config?.materials.isEmpty ?? true)
    }

    /// Blockers depend only on the selected mode and the facts, never on the detection,
    /// so a manual choice is held to the same conditions.
    static func summary(detection: FgaModeDetection?, selected: FgaScriptMode, facts: FgaSetupFacts,
                        selectedConfigId: String?, materialsMissing: Bool) -> FgaStartDialogSummary {
        let helpers = FgaSetupChecklist.helpers(facts, required: requiredHelpers(selected))
        let capture = FgaSetupChecklist.screenCapture(facts)
        let access = FgaSetupChecklist.accessibility(facts)
        let mirror = FgaSetupChecklist.mirror(facts)

        var blockers: [FgaSetupItem]
        var warnings: [FgaSetupItem]
        switch selected {
        case .battle:
            blockers = [helpers, capture, access, mirror]
            if selectedConfigId == nil {
                blockers.append(FgaSetupItem(
                    topic: .battleConfig, title: "周回設定", status: .blocked,
                    detail: "周回設定を選んでください。", action: .openBattleConfigs))
            }
            if materialsMissing {
                blockers.append(FgaSetupItem(
                    topic: .materials, title: "追跡する素材", status: .blocked,
                    detail: "素材の上限が有効ですが、追跡する素材が選ばれていません。",
                    action: selectedConfigId.map(FgaSetupAction.openBattleConfig) ?? .openBattleConfigs))
            }
            warnings = []
            if let battle = facts.battle, battle.configId == selectedConfigId {
                warnings += [FgaSetupChecklist.party(battle), FgaSetupChecklist.templates(battle)]
            }
            warnings.append(FgaSetupChecklist.reconnect(facts))
        case .supportImageMaker:
            blockers = [helpers]
            warnings = [
                downgraded(capture, "保存PNGから切り出す場合は不要です。"),
                downgraded(mirror, "保存PNGから切り出す場合は不要です。"),
            ]
        case .friendGacha, .lottery, .giftBox, .ceBomb, .skillUpgrade, .servantEnhancement:
            blockers = [helpers, capture, mirror]
            warnings = [downgraded(access, "操作を承認する前に必要です。")]
        }

        let detected = detection?.detectedMode
        let isManualChoice = detected != selected
        let headline: String
        let detail: String?
        if let detection, !isManualChoice {
            headline = detection.headline
            detail = detection.detail
        } else {
            headline = "手動選択: \(selected.label)"
            if let detected {
                detail = "判別結果は「\(detected.label)」でした。"
            } else if let detection {
                detail = [detection.headline, detection.detail].compactMap { $0 }.joined(separator: "：")
            } else {
                detail = "画面を判別していません。"
            }
        }
        return FgaStartDialogSummary(
            headline: headline, detail: detail, isManualChoice: isManualChoice,
            blockers: blockers.filter { $0.status != .ready },
            warnings: warnings.filter { $0.status != .ready })
    }

    private static func downgraded(_ item: FgaSetupItem, _ note: String) -> FgaSetupItem {
        guard item.status == .blocked else { return item }
        var item = item
        item.status = .warning
        item.detail += note
        return item
    }
}

extension FgaRefillPrefs {
    /// Upstream BattleLauncher's RESET ALL: every stop limit off, every count back to 1.
    var limitsAreDefault: Bool {
        !shouldLimitRuns && limitRuns == 1 && !shouldLimitMats && limitMats == 1 && !shouldLimitCEs && limitCEs == 1
    }

    mutating func resetLimits() {
        shouldLimitRuns = false
        limitRuns = 1
        shouldLimitMats = false
        limitMats = 1
        shouldLimitCEs = false
        limitCEs = 1
    }
}

struct FgaRunControls: Equatable {
    enum Entry: String {
        case floatingButton, homeWindow, menuBar
    }

    var isLive = false
    var canStop = false
    var canPause = false
    var canResume = false
    var canStopAfterRun = false
    var stopAfterRunPending = false
    var floatingVisible = false
    var stopEntries: [Entry] = []
    var note: String?

    /// Same conditions as Monitor.controlArguments and the run dashboard, so an
    /// enabled control can always build its arguments. `controlTargetMatches` is
    /// whether controlRun found the snapshot's run for the selection; pause and
    /// continue are addressed to that run.
    static func evaluate(overlayState: FgaOverlayState, hasSelection: Bool, controlTargetMatches: Bool,
                         snapshotState: String?, processToken: String?, pauseState: String?, stopAfterRun: String?,
                         mirrorFrame: CGRect?, hidePlayButton: Bool, permissionsGranted: Bool) -> FgaRunControls {
        var controls = FgaRunControls()
        controls.floatingVisible = FgaOverlayGeometry.shouldShowFloatingButton(
            state: overlayState, mirrorFrame: mirrorFrame, hidePlayButton: hidePlayButton)
        controls.isLive = hasSelection
            && ["実行中", "応答確認", "一時停止"].contains(snapshotState ?? "")
            && (overlayState == .running || overlayState == .paused)
        guard controls.isLive else { return controls }

        let pausedState = pauseState == "paused" || pauseState == "display_sleep"
        controls.canStop = processToken != nil
        controls.canPause = controls.canStop && controlTargetMatches && pauseState == "available"
        controls.canResume = controls.canStop && controlTargetMatches && pausedState && permissionsGranted
        controls.canStopAfterRun = controls.canStop && stopAfterRun == "available"
        controls.stopAfterRunPending = stopAfterRun == "pending"

        var notes: [String] = []
        if controls.canStop {
            controls.stopEntries = (controls.floatingVisible ? [.floatingButton] : []) + [.homeWindow, .menuBar]
            if !controls.floatingVisible {
                notes.append(hidePlayButton
                    ? "浮動ボタンを隠す設定です。Home の実行中カードかメニューバー「FGA」から停止できます。"
                    : "iPhoneミラーリングが見えないため浮動ボタンを出していません。Home の実行中カードかメニューバー「FGA」から停止できます。")
            }
        } else {
            notes.append("この周回は起動元で停止してください。")
        }
        if controls.canStop && pausedState && !permissionsGranted {
            notes.append("再開には画面収録とアクセシビリティの許可が必要です。")
        }
        controls.note = notes.isEmpty ? nil : notes.joined(separator: "\n")
        return controls
    }

    /// The run that pause and continue address, as the run dashboard's Monitor.control
    /// picks it: a selection started without a run id adopts the snapshot's run, but
    /// only for the same profile and never another run.
    static func controlRun(selectionRun: String?, selectionProfile: String,
                           snapshotRun: String, snapshotProfile: String) -> String? {
        guard !snapshotRun.isEmpty, selectionRun == nil || selectionRun == snapshotRun,
              URL(fileURLWithPath: selectionProfile).resolvingSymlinksInPath().path
                == URL(fileURLWithPath: snapshotProfile).resolvingSymlinksInPath().path else { return nil }
        return snapshotRun
    }

    /// The floating button shows the paused face only for a paused snapshot.
    static func overlayState(snapshotState: String) -> FgaOverlayState {
        snapshotState == "一時停止" ? .paused : .running
    }

    /// How a polled snapshot changes the floating button. Running and paused share
    /// the button's size and visibility, so switching between them only changes the
    /// face and must not close an open dialog such as the status or safety modal.
    static func faceUpdate(current: FgaOverlayState, next: FgaOverlayState) -> FgaOverlayFaceUpdate {
        let live: [FgaOverlayState] = [.running, .paused]
        if current == next { return .none }
        return live.contains(current) && live.contains(next) ? .keepDialog : .reset
    }
}

enum FgaOverlayFaceUpdate: Equatable {
    case none, keepDialog, reset
}

/// Reads the environment. Safe to call off the main thread: no NSScreen, no
/// permission prompts, and AX only for an offscreen window with a short timeout.
enum FgaSetupProbe {
    static func collect(workspaceRoot: URL, prefs: FgaPrefs, config: FgaBattleConfig?,
                        serviceRunning: Bool, stoppedRunKind: String?) -> FgaSetupFacts {
        let files = FileManager.default
        let missing = FgaSetupFacts.helperNames.filter {
            !files.isExecutableFile(atPath: workspaceRoot.appendingPathComponent("target/debug/" + $0).path)
        }
        let battle = config.map { selected -> FgaBattleSetup in
            // The compiled YAML uses the same server (FgaYamlCompiler).
            let directory = workspaceRoot.appendingPathComponent(
                FgaBattleSetup.registrationDirectory(server: selected.server ?? prefs.gameServer), isDirectory: true)
            return FgaBattleSetup.evaluate(
                config: selected,
                baseYamlText: selected.macBinding?.baseYamlPath.flatMap { try? String(contentsOfFile: $0, encoding: .utf8) },
                catalogData: try? Data(contentsOf: directory.appendingPathComponent("catalog.json")),
                fileExists: { path in
                    // Like Rust's Path::join, an absolute catalog entry replaces the directory.
                    let url = path.hasPrefix("/") ? URL(fileURLWithPath: path) : directory.appendingPathComponent(path)
                    var isDirectory: ObjCBool = false
                    return files.fileExists(atPath: url.path, isDirectory: &isDirectory) && !isDirectory.boolValue
                })
        }
        return FgaSetupFacts(
            workspacePath: workspaceRoot.path,
            missingHelpers: missing,
            screenCapture: CGPreflightScreenCaptureAccess(),
            accessibility: AXIsProcessTrusted(),
            mirror: mirrorStatus(),
            serviceRunning: serviceRunning,
            hidePlayButton: prefs.hidePlayButton,
            battle: battle,
            stoppedRunKind: stoppedRunKind)
    }

    static func mirrorStatus() -> FgaMirrorStatus {
        let apps = NSRunningApplication.runningApplications(withBundleIdentifier: FgaMirrorStatus.bundleIdentifier)
        let running = !apps.isEmpty
        let installed = running
            || NSWorkspace.shared.urlForApplication(withBundleIdentifier: FgaMirrorStatus.bundleIdentifier) != nil
        let list = CGWindowListCopyWindowInfo([.optionAll, .excludeDesktopElements], kCGNullWindowID)
            as? [[String: Any]] ?? []
        let windows = list.compactMap { info -> FgaMirrorWindow? in
            guard let owner = info[kCGWindowOwnerName as String] as? String,
                  FgaMirrorStatus.ownerNames.contains(owner),
                  (info[kCGWindowLayer as String] as? Int ?? 0) == 0,
                  let bounds = info[kCGWindowBounds as String] as? [String: Any],
                  let rect = CGRect(dictionaryRepresentation: bounds as CFDictionary) else { return nil }
            return FgaMirrorWindow(onscreen: info[kCGWindowIsOnscreen as String] as? Bool ?? false, size: rect.size)
        }
        let hidden = apps.contains(where: \.isHidden)
        var minimized: Bool?
        if let app = apps.first, !hidden, !windows.isEmpty, !windows.contains(where: \.onscreen), AXIsProcessTrusted() {
            minimized = minimizedWindow(pid: app.processIdentifier)
        }
        return FgaMirrorStatus.classify(installed: installed, running: running, hidden: hidden,
                                        windows: windows, minimized: minimized)
    }

    /// True if AX reports a minimized window, false if it reports only unminimized ones.
    private static func minimizedWindow(pid: pid_t) -> Bool? {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 0.5)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &value) == .success,
              let windows = value as? [AXUIElement] else { return nil }
        var answer: Bool?
        for window in windows {
            // The timeout is per element; a window element starts with the default (about 6 s).
            AXUIElementSetMessagingTimeout(window, 0.5)
            var flag: CFTypeRef?
            guard AXUIElementCopyAttributeValue(window, kAXMinimizedAttribute as CFString, &flag) == .success,
                  let minimized = flag as? Bool else { continue }
            if minimized { return true }
            answer = false
        }
        return answer
    }
}
