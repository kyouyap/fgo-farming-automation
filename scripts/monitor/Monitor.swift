import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct Snapshot: Decodable {
    let state, detail, victory, updated, quest: String
    let runId: String
    let processToken: String?
    let confirmation: DeparturePrompt?
    let recognition_area: FarmRecognitionPayload?
    let stopAfterRun: String?
    let pauseState: String?
    let pauseEpoch: UInt64?
    let modes: [String]
    let wins, departures, refresh, pid: Int
    let profile: String
    let runs: [RunChoice]
    let budgets: [Budget]?
    let canStart, canCheckResume: Bool
    let unresolved: UnresolvedRun?
    let stopKind, stoppedScreen: String?
    let resumeCandidates, extendableFruits: [String]?
    var recoveryOptions: [String] { resumeCandidates ?? modes }
    let events: [String]
    var tone: Color {
        switch state {
        case "実行中": return .mint
        case "停止": return .red
        case "終了": return .secondary
        default: return .orange
        }
    }
}

struct DeparturePrompt: Decodable {
    enum Kind: String, Decodable {
        case questMenu = "quest_menu"
        case questOpen = "quest_open"
        case support, start, repeatQuest = "repeat", repeatSupport = "repeat_support"
        case commandSpell1 = "command_spell1", commandSpell2 = "command_spell2", commandSpell3 = "command_spell3"
        case quartz

        var commandSpellSlot: Int? {
            switch self {
            case .commandSpell1: return 1
            case .commandSpell2: return 2
            case .commandSpell3: return 3
            default: return nil
            }
        }

        var command: String {
            if self == .quartz { return "quartz" }
            return commandSpellSlot == nil ? "departure" : "command-spell"
        }

        var approveMode: String { "approve-" + command }
        var rejectMode: String { "reject-" + command }

        var approval: (heading: String, detail: String, button: String) {
            if self == .quartz {
                return ("聖晶石確認", "実機のAP回復画面を確認してください。この回復で聖晶石を1個消費します。", "聖晶石を1個使う")
            }
            if commandSpellSlot != nil {
                return ("令呪確認", "実機の対象を確認してください。令呪を1画消費します。", "令呪を1画使う")
            }
            return ("出撃確認", "実機の画面を確認してください。", "承認する")
        }

        var title: String {
            switch self {
            case .questMenu: return "一覧のクエストを選択します"
            case .questOpen: return "選択したクエストを開始します"
            case .support: return "このサポートを選択します。選択後すぐ出撃する場合があります"
            case .start: return "この編成で出撃します"
            case .repeatQuest: return "連続出撃を選択します"
            case .repeatSupport: return "このサポートを選択します。選択後すぐ出撃する場合があります"
            case .commandSpell1: return "前衛 1 のNPをチャージします"
            case .commandSpell2: return "前衛 2 のNPをチャージします"
            case .commandSpell3: return "前衛 3 のNPをチャージします"
            case .quartz: return "聖晶石でAPを回復します"
            }
        }
    }

    let runId, challenge: String
    let kind: Kind
}

struct RunChoice: Decodable, Identifiable {
    let id: String
    let wins: Int
    let finished: Bool

    var label: String {
        "\(String(id.prefix(8))) · \(wins)勝 · \(finished ? "終了" : "未終了")"
    }
}

struct Selection: Equatable {
    let profile: URL
    var run: String?

    private static func lastProfile(in root: URL) -> URL {
        root.appendingPathComponent(".local/monitor/last-profile.json")
    }

    // Persist only the chosen file. A run ID and its approval are never restored here.
    func remember(in root: URL) throws {
        let file = Self.lastProfile(in: root)
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(profile.resolvingSymlinksInPath().path).write(to: file, options: .atomic)
    }

    static func restored(in root: URL) -> Selection? {
        guard let data = try? Data(contentsOf: lastProfile(in: root)),
              let path = try? JSONDecoder().decode(String.self, from: data), path.hasPrefix("/") else { return nil }
        let url = URL(fileURLWithPath: path)
        guard ["yaml", "yml"].contains(url.pathExtension.lowercased()),
              url.resolvingSymlinksInPath().path == path,
              (try? url.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true,
              FileManager.default.isReadableFile(atPath: path) else { return nil }
        return Selection(profile: url)
    }

    var arguments: [String] {
        ["--profile", profile.path] + (run.map { ["--run", $0] } ?? [])
    }
}

struct Dashboard: View {
    @ObservedObject var updates: UpdateNotice
    @AppStorage(VisibleQuestServers.key) private var visibleServers = VisibleQuestServers.initial
    let s: Snapshot?
    let control: (String) -> Void
    let message: String
    let working: Bool
    let profile: URL?
    let chooseProfile: () -> Void
    let chooseRun: (String) -> Void
    let close: () -> Void
    let images: () -> Void
    let classTab: () -> Void
    let edit: () -> Void
    let createQuest: (QuestServer) -> Void
    let importTurns: () -> Void
    let detectMode: () -> Void
    let panelRegions: () -> Void
    let farmRegions: () -> Void
    let panelMaterials: () -> Void
    let diagnosticMovie: () -> Void
    let panelActions: () -> Void
    let quit: () -> Void
    static let labels = [
        "support":"通常のサポート選択",
        "party":"初回の手動選択後・編成確認（出撃承認は毎回必要）",
        "repeat":"連続出撃のサポート選択（選択後すぐ出撃）",
        "results":"勝利後・連続出撃の確認",
        "battle":"戦闘中（1ターン目の開始時・全強化後）",
        "refill":"連続出撃のAP不足"
    ]
    func metric(_ title: String, _ number: Int) -> some View {
        VStack(spacing:4) {
            Text("\(number)").font(.system(size:26, weight:.semibold, design:.rounded))
            Text(title).font(.caption).foregroundStyle(.secondary)
        }.frame(maxWidth:.infinity)
    }
    func permission(_ title: String, _ key: String) -> some View {
        Button(title + "を許可…") {
            if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_" + key) {
                NSWorkspace.shared.open(url)
            }
        }.controlSize(.small)
    }

    var body: some View {
        let capture = CGPreflightScreenCaptureAccess()
        let input = AXIsProcessTrusted()
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Image(systemName: "waveform.path.ecg").foregroundStyle(.teal)
                Text(s?.quest ?? "FGO 周回モニター").font(.headline)
                Spacer()
                Button(action: close) { Image(systemName:"xmark.circle.fill") }
                    .buttonStyle(.plain).foregroundStyle(.secondary).help("メニューバーにしまう")
            }
            HStack {
                Text(profile?.lastPathComponent ?? "周回設定は未選択").lineLimit(1).truncationMode(.middle).help(profile?.path ?? "使用する周回YAMLを選んでください")
                Spacer()
                Button("YAMLを選ぶ…", action: chooseProfile).disabled(working).fixedSize()
            }
            if let s, let run = s.runs.first(where: { $0.id == s.runId }) {
                Menu(run.label) {
                    ForEach(s.runs) { choice in
                        Button(choice.label) { chooseRun(choice.id) }
                    }
                }.help(run.id).disabled(working || s.runs.count < 2)
            }
            if let s {
                VStack(alignment: .leading, spacing: 6) {
                    Label(s.state, systemImage: s.state == "実行中" ? "play.circle.fill" : "exclamationmark.circle.fill")
                        .font(.system(size: 18, weight: .bold)).foregroundStyle(s.tone)
                    Text(s.detail).lineLimit(3).fixedSize(horizontal:false,vertical:true).textSelection(.enabled)
                }.padding(14).frame(maxWidth:.infinity,alignment:.leading)
                    .background(s.tone.opacity(0.10), in: RoundedRectangle(cornerRadius: 12))
                if !capture || !input {
                    Text("GUIからの開始・再開にはMacの許可が必要です。許可後にモニターを開き直してください。").font(.caption).fixedSize(horizontal:false, vertical:true)
                    HStack {
                        if !capture { permission("画面収録", "ScreenCapture") }
                        if !input { permission("アクセシビリティ", "Accessibility") }
                    }
                }
                if working {
                    ProgressView().controlSize(.small)
                } else if s.state == "実行中" || s.state == "応答確認" || s.state == "一時停止" {
                    if let prompt = s.confirmation {
                        VStack(alignment: .leading, spacing: 6) {
                            Text(prompt.kind.title).font(.subheadline)
                            Text(prompt.kind.approval.detail).font(.caption)
                            HStack {
                                Button(prompt.kind.approval.button) { control(prompt.kind.approveMode) }
                                    .disabled(!capture || !input)
                                Button("中止する") { control(prompt.kind.rejectMode) }
                            }
                        }
                    }
                    Button { control("stop") } label: {
                        Label("周回を停止", systemImage: "stop.fill").frame(maxWidth:.infinity)
                    }.controlSize(.large).accessibilityLabel("周回を停止").disabled(s.processToken == nil)
                    if s.pauseState == "available" {
                        Button("一時停止") { control("pause") }
                    } else if s.pauseState == "paused" || s.pauseState == "display_sleep" {
                        Button("周回を再開") { control("continue") }.disabled(!capture || !input)
                    }
                    if s.stopAfterRun == "available" {
                        Button("この周回で停止") { control("stop-after-run") }
                    }
                    if s.processToken == nil {
                        Text("この周回は起動元で停止してください。").font(.caption)
                    }
                } else if s.canStart {
                    Button { control("start") } label: {
                        Label("新しい周回を開始…", systemImage: "play.fill")
                    }.disabled(!capture || !input)
                } else if s.canCheckResume {
                    Button { control("resume-options") } label: {
                        Label("再開条件を確認…", systemImage: "play.fill")
                    }.disabled(!capture || !input)
                }
                if s.unresolved != nil {
                    Button { control("settle") } label: {
                        Label("停止した実行を照合・終了…", systemImage: "checklist")
                    }
                }
                HStack(spacing: 0) {
                    metric("勝利", s.wins)
                    metric("出撃", s.departures)
                    metric("一覧更新", s.refresh)
                }
                HStack {
                    Text("最終勝利").foregroundStyle(.secondary)
                    Spacer()
                    Text(s.victory)
                }
                Divider()
                Text("AP回復の残り予算").font(.headline)
                if s.budgets == nil {
                    Text("回復予算は不明です").foregroundStyle(.secondary)
                } else if s.budgets?.isEmpty == true {
                    Text("回復予算の設定なし").foregroundStyle(.secondary)
                }
                ForEach(s.budgets?.filter { !$0.isQuartz } ?? []) { budget in
                    HStack {
                        Text(budget.label)
                        ProgressView(value: Double(budget.left), total: Double(max(budget.limit, 1)))
                        Text("\(budget.left) / \(budget.limit)").frame(width:78, alignment:.trailing)
                    }
                }
                if let quartz = s.budgets?.first(where: \.isQuartz) {
                    Text("聖晶石の残り予算  \(quartz.left) / \(quartz.limit)")
                        .monospacedDigit().foregroundStyle(.secondary)
                }
                Divider()
                Text("直近の記録").font(.headline)
                VStack(alignment:.leading, spacing:6) {
                    ForEach(Array(s.events.enumerated()), id: \.offset) { _, event in
                        Text(event)
                    }
                }
            } else if profile == nil {
                Text("周回するには「YAMLを選ぶ…」から設定を開きます。新しい設定は「設定」から編集できます。")
                    .fixedSize(horizontal: false, vertical: true)
            } else if working {
                ProgressView().controlSize(.small)
            }
            if !message.isEmpty {
                Text(message).font(.caption).foregroundStyle(.orange)
                    .lineLimit(5).fixedSize(horizontal:false, vertical:true).textSelection(.enabled).help(message)
            }
            if let update = updates.status {
                Text(update.message)
                    .font(.caption)
                    .foregroundStyle(update.hasUpdate ? Color.orange : Color.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if updates.checkingGitHub {
                Text("GitHub の更新状況を確認中…").font(.caption).foregroundStyle(.secondary)
            } else if let update = updates.githubStatus {
                Text(update.message)
                    .font(.caption)
                    .foregroundStyle(update.hasUpdate ? Color.orange : Color.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Divider()
            Button("周回外の操作…", action: panelActions).fixedSize()
            HStack {
                Text(s.map { "確認 " + $0.updated } ?? (profile == nil ? "待機中" : "状態不明")).foregroundStyle(.secondary)
                Spacer()
                Menu("設定") {
                    Button("周回YAMLを編集…", action: edit)
                    Menu("周回YAMLを新規作成") {
                        ForEach(visibleServers.servers) { server in
                            Button(server.title) { createQuest(server) }
                        }
                    }
                    Menu("表示するゲームサーバー") {
                        ForEach(QuestServer.allCases) { server in
                            let visible = visibleServers.servers.contains(server)
                            Toggle(server.title, isOn: Binding(get: { visibleServers.servers.contains(server) },
                                                               set: { visibleServers.set(server, visible: $0) }))
                                .disabled(visible && visibleServers.servers.count == 1)
                        }
                    }
                    Button("FGAコマンドをYAMLに変換…", action: importTurns)
                    Button("モードを判別…", action: detectMode)
                    Button("操作パネルの認識範囲…", action: panelRegions)
                    Button("周回中の認識範囲…", action: farmRegions)
                    Button("戦利品の素材アイコンを登録…", action: panelMaterials)
                    #if compiler(>=6.2)
                    if #available(macOS 26.0, *) {
                        Button("診断画像から動画を作成…", action: diagnosticMovie)
                    }
                    #endif
                    Button("サポート画像を登録…", action: images).disabled(working || profile == nil)
                    Button("テンプレート画像を切り出す…") { TemplateEditor.open() }
                    Button("クラスの選択状態を登録…", action: classTab).disabled(working || profile == nil)
                    Divider()
                    Toggle("ローカルの更新通知", isOn: Binding(get: { updates.enabled }, set: updates.setEnabled))
                    Button(updates.checking ? "確認中…" : "ローカルの更新状況を確認", action: updates.refresh)
                        .disabled(!updates.enabled || updates.checking)
                    Button("GitHubで更新を確認", action: updates.checkGitHub)
                        .help("GitHub CLI のログインを使って kyouyap/fgo-farming-automation の main を確認します。")
                        .disabled(updates.checkingGitHub)
                }.fixedSize().controlSize(.small)
                Button("モニターを終了", action: quit).controlSize(.small)
                    .help("周回は停止しません")
            }
        }.padding(20).frame(width: 350).monospacedDigit()
    }
}

@MainActor
final class Monitor: NSObject, NSApplicationDelegate {
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    let panel = NSPanel(contentRect:.zero, styleMask:[.titled,.nonactivatingPanel,.fullSizeContentView],
                        backing:.buffered, defer:false)
    var host: NSHostingView<Dashboard>?
    let root: URL
    init(root: URL) {
        self.root = root
        super.init()
    }
    private lazy var panelActions = PanelWindow(root: root)
    private let farmRegions = FarmRegionsWindow()
    private lazy var updates = UpdateNotice(root: root, build: MonitorBuildRevision(bundle: .main))
    lazy var selection = Selection.restored(in: root)
    var busy = false
    var working = false
    var message = ""
    var pollError = ""

    nonisolated static func request(root: URL, arguments: [String]) throws -> Data {
        let p = Process(), pipe = Pipe()
        p.executableURL = root.appendingPathComponent("target/debug/farm-status")
        p.arguments = ["--root", root.path] + arguments
        p.standardError = pipe
        p.standardOutput = pipe
        try p.run()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        guard p.terminationStatus == 0 else {
            throw NSError(domain: "FarmStatus", code: Int(p.terminationStatus), userInfo: [
                NSLocalizedDescriptionKey: String(decoding: data, as: UTF8.self)
                    .trimmingCharacters(in: .whitespacesAndNewlines)
            ])
        }
        return data
    }

    func chooseProfile() {
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.yaml]
        picker.directoryURL = selection?.profile.deletingLastPathComponent() ?? root
        NSApp.activate(ignoringOtherApps: true)
        guard picker.runModal() == .OK, let url = picker.url else { return }
        let chosen = Selection(profile: url.resolvingSymlinksInPath())
        choose(chosen)
        if selection == chosen {
            do { try chosen.remember(in: root) }
            catch { message = "次回起動用の設定パスを保存できませんでした" }
        }
    }

    func choose(_ next: Selection) {
        guard !working else { return }
        selection = next
        farmRegions.reset()
        message = ""
        pollError = ""
        render(nil)
        poll()
    }

    func control(_ mode: String, _ snapshot: Snapshot) {
        guard !working else { return }
        guard Self.isStop(mode) || mode == "pause" || mode == "settle" || (Self.isConfirmation(mode) && mode.hasPrefix("reject-"))
            || (CGPreflightScreenCaptureAccess() && AXIsProcessTrusted()) else {
            message = "画面収録とアクセシビリティの許可を確認してください"
            render(snapshot)
            return
        }
        let target = Selection(profile: URL(fileURLWithPath: snapshot.profile),
                               run: snapshot.runId.isEmpty ? nil : snapshot.runId)
        if Self.isConfirmation(mode) || mode == "pause" || mode == "continue" {
            guard let current = selection,
                  current.profile.resolvingSymlinksInPath() == target.profile.resolvingSymlinksInPath(),
                  current.run == nil || current.run == target.run else {
                message = "操作確認の対象が変わりました"
                poll()
                return
            }
        }
        working = true
        farmRegions.reset()
        message = ""
        render(snapshot)
        if mode == "resume-options" {
            checkResume(snapshot, target)
            return
        }
        if mode == "settle" {
            settle(snapshot, target)
            return
        }
        guard mode == "start" else {
            sendControl(mode, snapshot, target)
            return
        }
        let base = root
        DispatchQueue.global(qos:.userInitiated).async {
            let result = Result {
                let data = try Self.request(root: base, arguments: target.arguments + ["preflight"])
                return try Preflight.read(data)
            }
            DispatchQueue.main.async {
                switch result {
                case .success(let checked):
                    let alert = NSAlert()
                    alert.messageText = "\(checked.quest)を開始しますか？"
                    let budgets = checked.budgets.filter { !$0.isQuartz }.map { "\($0.label) \($0.limit)個" }.joined(separator: "、")
                    let quartz = checked.budgets.first(where: { $0.isQuartz && $0.limit > 0 })
                        .map { "\n聖晶石  上限\($0.limit)個。1個ごとに承認します。" } ?? ""
                    let goal = checked.targetWins.map { "\($0)勝" } ?? "上限なし"
                    let spell = checked.spellTarget.map { "\n令呪  前衛\($0)に上限1画。使用前に個別確認します。" } ?? ""
                    alert.informativeText = target.profile.path + "\n勝利目標  " + goal + "\nりんごの回復予算  "
                        + (budgets.isEmpty ? "なし" : budgets) + quartz + spell
                        + (checked.historyNote.isEmpty ? "" : "\n" + checked.historyNote)
                        + "\n" + checked.startDirections
                    alert.addButton(withTitle: "キャンセル")
                    alert.addButton(withTitle: "開始")
                    NSApp.activate(ignoringOtherApps: true)
                    if alert.runModal() == .alertSecondButtonReturn {
                        // Follow the new run, not a finished one picked from the history.
                        if self.selection?.profile == target.profile { self.selection?.run = nil }
                        self.sendControl(mode, snapshot, target, digest: checked.digest)
                    } else {
                        self.controlFinished("")
                    }
                case .failure(let error):
                    self.controlFinished(error.localizedDescription)
                }
            }
        }
    }

    func settle(_ snapshot: Snapshot, _ target: Selection) {
        guard let open = snapshot.unresolved else {
            controlFinished("台帳または実行プロセスが変わりました")
            return
        }
        func menu(_ titles: [String]) -> NSPopUpButton {
            let menu = NSPopUpButton()
            menu.addItems(withTitles: ["選んでください"] + titles)
            return menu
        }
        func answer(_ menu: NSPopUpButton?) -> Bool? {
            menu.flatMap { $0.indexOfSelectedItem > 0 ? $0.indexOfSelectedItem == 1 : nil }
        }
        let stock = open.fruit.map { _ in NSTextField(string: "") }
        let support = open.support ? menu(["出撃した", "出撃していない"]) : nil
        let battle = open.battle || open.support ? menu(["勝利した", "中断・敗北した"]) : nil
        let close = NSButton(checkboxWithTitle: "この実行を終了する（残りの予算は引き継ぎません）", target: nil, action: nil)
        close.state = .on
        var rows: [NSView] = []
        if let stock, let label = open.fruitLabel {
            stock.placeholderString = "個数"
            rows += [NSTextField(labelWithString: "\(label)の現在の所持数"), stock]
        }
        if let support { rows += [NSTextField(labelWithString: "サポートを選んだ後の状態"), support] }
        if let battle {
            rows += [NSTextField(labelWithString: open.support ? "出撃した場合の結果" : "第\(snapshot.departures)戦の結果"), battle]
        }
        rows.append(close)
        let stack = NSStackView(views: rows)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.frame = NSRect(origin: .zero, size: stack.fittingSize)
        let alert = NSAlert()
        alert.messageText = "停止した実行を照合しますか？"
        alert.informativeText = "対象　\(snapshot.quest)\n実行　\(snapshot.runId.prefix(8))\n\(snapshot.detail)\n\nゲーム内で確認した結果を選んでください。端末は操作しません。" + open.closingNote
        alert.accessoryView = stack
        alert.addButton(withTitle: "キャンセル")
        alert.addButton(withTitle: "記録")
        NSApp.activate(ignoringOtherApps: true)
        guard alert.runModal() == .alertSecondButtonReturn else {
            controlFinished("")
            return
        }
        let departed = answer(support)
        guard let arguments = open.arguments(
            run: snapshot.runId,
            stock: stock.flatMap { UInt32($0.stringValue.trimmingCharacters(in: .whitespaces)) },
            departed: departed, victory: open.battle || departed == true ? answer(battle) : nil,
            close: close.state == .on) else {
            controlFinished("確認した結果と終了の有無を選び直してください。何も記録していません。")
            return
        }
        let base = root
        DispatchQueue.global(qos: .userInitiated).async {
            var notice = ""
            do { _ = try Self.request(root: base, arguments: target.arguments + arguments) }
            catch { notice = error.localizedDescription }
            let result = notice
            DispatchQueue.main.async { self.controlFinished(result) }
        }
    }

    func checkResume(_ snapshot: Snapshot, _ target: Selection) {
        let base = root
        DispatchQueue.global(qos:.userInitiated).async {
            let result = Result {
                let data = try Self.request(root: base, arguments: target.arguments + ["resume-options"])
                return try JSONDecoder().decode(Snapshot.self, from: data)
            }
            DispatchQueue.main.async {
                switch result {
                case .success(let checked):
                    guard checked.runId == snapshot.runId, checked.pid == snapshot.pid else {
                        self.controlFinished("台帳または実行プロセスが変わりました")
                        return
                    }
                    guard !checked.modes.isEmpty else {
                        self.controlFinished(checked.detail)
                        return
                    }
                    let choices = NSPopUpButton()
                    choices.addItems(withTitles: checked.modes.map { Dashboard.labels[$0] ?? $0 })
                    choices.sizeToFit()
                    let alert = NSAlert()
                    alert.messageText = "再開する画面を選ぶ"
                    alert.informativeText = "iPhoneで表示中の画面を選択してください。"
                    alert.accessoryView = choices
                    alert.addButton(withTitle: "キャンセル")
                    alert.addButton(withTitle: "再開")
                    NSApp.activate(ignoringOtherApps: true)
                    if alert.runModal() == .alertSecondButtonReturn,
                       checked.modes.indices.contains(choices.indexOfSelectedItem) {
                        let mode = checked.modes[choices.indexOfSelectedItem]
                        if mode == "battle" {
                            let verify = NSAlert()
                            verify.messageText = "停止した戦闘と同じことを確認してください"
                            verify.informativeText = """
                            対象　\(checked.quest)
                            実行　\(checked.runId.prefix(8))
                            \(checked.detail)

                            同じアカウント・クエスト・編成の1ターン目であることを確認してください。別の戦闘でも手札やスキルが一致する場合があります。未確定の出撃は確認後に1回記録し、戦闘操作を再開します。
                            """
                            verify.addButton(withTitle: "キャンセル")
                            verify.addButton(withTitle: "同じ戦闘と確認して再開")
                            guard verify.runModal() == .alertSecondButtonReturn else {
                                self.controlFinished("")
                                return
                            }
                        }
                        self.sendControl(mode, checked, target)
                    } else {
                        self.controlFinished("")
                    }
                case .failure(let error):
                    self.controlFinished(error.localizedDescription)
                }
            }
        }
    }

    private static func isStop(_ mode: String) -> Bool {
        mode == "stop" || mode == "stop-after-run"
    }

    private static func isConfirmation(_ mode: String) -> Bool {
        ["approve-departure", "reject-departure", "approve-command-spell", "reject-command-spell",
         "approve-quartz", "reject-quartz"].contains(mode)
    }

    static func controlArguments(_ mode: String, _ snapshot: Snapshot, _ target: Selection,
                                 digest: String? = nil) -> [String]? {
        if isConfirmation(mode) {
            guard let prompt = snapshot.confirmation, prompt.runId == snapshot.runId,
                  target.run == snapshot.runId, !snapshot.runId.isEmpty, snapshot.pid > 0,
                  target.profile.resolvingSymlinksInPath()
                    == URL(fileURLWithPath: snapshot.profile).resolvingSymlinksInPath(),
                  let token = snapshot.processToken, !token.isEmpty, !prompt.challenge.isEmpty,
                  mode == prompt.kind.approveMode || mode == prompt.kind.rejectMode else { return nil }
            let slot = prompt.kind.commandSpellSlot.map { ["--slot", String($0)] } ?? []
            return target.arguments + [prompt.kind.command, snapshot.runId, String(snapshot.pid),
                "--process-token", token, "--challenge", prompt.challenge]
                + slot + [mode == prompt.kind.approveMode ? "approve" : "reject"]
        }
        if mode == "pause" || mode == "continue" {
            guard !snapshot.runId.isEmpty, target.run == snapshot.runId,
                  let token = snapshot.processToken, let epoch = snapshot.pauseEpoch,
                  mode == "pause" ? snapshot.pauseState == "available" :
                    (snapshot.pauseState == "paused" || snapshot.pauseState == "display_sleep") else { return nil }
            return target.arguments + ["control", snapshot.runId, String(snapshot.pid), mode,
                                       "--process-token", token, "--pause-epoch", String(epoch)]
        }
        return target.arguments + ["control", snapshot.runId, String(snapshot.pid), mode]
            + (digest.map { ["--digest", $0] } ?? [])
            + (Self.isStop(mode) ? snapshot.processToken.map { ["--process-token", $0] } ?? [] : [])
    }

    func sendControl(_ mode: String, _ snapshot: Snapshot, _ target: Selection, digest: String? = nil) {
        guard let arguments = Self.controlArguments(mode, snapshot, target, digest: digest) else {
            controlFinished("操作確認の状態を読み直してください")
            return
        }
        let base = root
        DispatchQueue.global(qos:.userInitiated).async {
            var notice = ""
            do { _ = try Self.request(root: base, arguments: arguments) }
            catch { notice = error.localizedDescription }
            let result = notice
            DispatchQueue.main.asyncAfter(deadline:.now() + 0.5) {
                self.controlFinished(result)
            }
        }
    }

    func controlFinished(_ notice: String) {
        message = notice
        working = false
        poll()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        item.button?.target = self
        item.button?.action = #selector(toggle)
        item.button?.title = "FGO …"
        panel.title = "FGO 周回モニター"
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isMovableByWindowBackground = true
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces,.fullScreenAuxiliary]
        updates.refresh()
        render(nil)
        poll()
        let timer = Timer(timeInterval: 1, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.poll() }
        }
        RunLoop.main.add(timer, forMode: .common)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        panel.orderFrontRegardless()
        return true
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        panelActions.stopIfRunning() ? .terminateCancel : .terminateNow
    }

    @objc func toggle() {
        if panel.isVisible { panel.orderOut(nil) } else { panel.orderFrontRegardless(); poll() }
    }

    func poll() {
        guard !busy, !working, let target = selection else { return }
        busy = true
        let base = root
        let farmRegionsToken = farmRegions.pollToken
        DispatchQueue.global(qos:.utility).async {
            let result = Result {
                let data = try Self.request(root: base, arguments: target.arguments)
                return try JSONDecoder().decode(Snapshot.self, from:data)
            }
            DispatchQueue.main.async {
                self.busy = false
                guard !self.working else { return }
                guard self.selection == target else { self.poll(); return }
                switch result {
                case .success(let snapshot):
                    self.pollError = ""
                    self.farmRegions.receive(snapshot, for: target, token: farmRegionsToken)
                    self.render(snapshot)
                case .failure(let error):
                    self.pollError = error.localizedDescription
                    self.farmRegions.receive(nil, for: target, token: farmRegionsToken)
                    self.render(nil)
                }
            }
        }
    }

    func render(_ value: Snapshot?) {
        let title = value.map {
            if let prompt = $0.confirmation {
                return "FGO  " + prompt.kind.approval.heading
            }
            return "FGO  \($0.wins)勝  \($0.state)"
        } ?? (selection == nil ? "FGO  待機中" : "FGO  不明")
        item.button?.title = title
        item.button?.toolTip = value?.detail
        let view = Dashboard(updates: updates, s:value, control:{ [weak self] mode in
            if let value { self?.control(mode, value) }
        }, message:message.isEmpty ? pollError : message, working:working, profile:selection?.profile,
                             chooseProfile:{ [weak self] in self?.chooseProfile() },
                             chooseRun:{ [weak self] id in
                                 guard let self, let profile = self.selection?.profile else { return }
                                 self.choose(Selection(profile:profile, run:id))
                             }, close:{ [weak self] in self?.panel.orderOut(nil) },
                             images:{ [root, profile = selection?.profile] in if let profile { SupportImages.open(root: root, profile: profile) } },
                             classTab:{ [root, profile = selection?.profile] in if let profile { SupportImages.registerTab(root: root, profile: profile) } },
                             edit:{ [root] in QuestEditor.open(root: root) },
                             createQuest:{ [root] server in QuestEditor.create(root: root, server: server) },
                             importTurns:{ [root] in TurnImporter.open(root: root) },
                             detectMode:{ [root] in
                                 ModeDetector.open(root: root) { profile in
                                     SupportImages.open(root: root, profile: profile)
                                 }
                             },
                             panelRegions:{ [root] in PanelRegions.open(root: root) },
                             farmRegions:{ [weak self] in
                                 guard let self else { return }
                                 self.farmRegions.open(hasProfile: self.selection != nil)
                             },
                             panelMaterials:{ [root] in PanelMaterials.open(root: root) },
                             diagnosticMovie:{ [root] in
                                 #if compiler(>=6.2)
                                 if #available(macOS 26.0, *) { DiagnosticMovieWindow.open(root: root) }
                                 #endif
                             },
                             panelActions:{ [weak self] in self?.panelActions.open() },
                             quit:{ NSApp.terminate(nil) })
        let first = host == nil
        if let host { host.rootView = view }
        else { host = NSHostingView(rootView:view); panel.contentView = host }
        let size = host!.fittingSize
        let screen = panel.screen?.visibleFrame ?? NSScreen.main!.visibleFrame
        let x = first ? screen.minX + 16 : panel.frame.minX
        let top = first ? screen.maxY - 16 : panel.frame.maxY
        panel.setFrame(NSRect(x:x,y:max(screen.minY,top-size.height),width:size.width,height:size.height),display:true)
        if first { panel.orderFrontRegardless() }
    }

    nonisolated static func findUnfinishedRunInLedger(workspaceRoot: URL) -> (runId: String, profilePath: String)? {
        findRunInLedger(workspaceRoot: workspaceRoot, unfinishedOnly: true)
    }

    nonisolated static func findRunInLedger(workspaceRoot: URL, unfinishedOnly: Bool) -> (runId: String, profilePath: String)? {
        let db = workspaceRoot.appendingPathComponent(".local/runs.sqlite3")
        guard FileManager.default.fileExists(atPath: db.path) else { return nil }
        let proc = Process()
        let out = Pipe()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        proc.arguments = [
            "-readonly",
            "-separator", "\t",
            db.path,
            "SELECT id, COALESCE(json_extract(state, '$.path'), '') FROM runs "
                + (unfinishedOnly ? "WHERE finished = 0 " : "") + "ORDER BY rowid DESC LIMIT 1;"
        ]
        proc.standardOutput = out
        proc.standardError = Pipe()
        do {
            try proc.run()
            let data = out.fileHandleForReading.readDataToEndOfFile()
            proc.waitUntilExit()
            guard proc.terminationStatus == 0 else { return nil }
            let line = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            guard !line.isEmpty else { return nil }
            let parts = line.components(separatedBy: "\t")
            guard parts.count >= 2, !parts[0].isEmpty, !parts[1].isEmpty else { return nil }
            return (runId: parts[0], profilePath: parts[1])
        } catch {
            return nil
        }
    }
}
