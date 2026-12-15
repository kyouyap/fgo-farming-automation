import AppKit
import SwiftUI

struct Snapshot: Decodable {
    let state, detail, victory, updated, quest: String
    let runId: String
    let modes: [String]
    let wins, departures, refresh, pid: Int
    let left, limits: [Int]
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

struct Dashboard: View {
    let s: Snapshot?
    let control: (String) -> Void
    let message: String
    let working: Bool
    let close: () -> Void
    let images: () -> Void
    let edit: () -> Void
    let quit: () -> Void
    static let labels = [
        "support":"通常のサポート選択",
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
            if let s {
                VStack(alignment: .leading, spacing: 6) {
                    Label(s.state, systemImage: s.state == "実行中" ? "play.circle.fill" : "exclamationmark.circle.fill")
                        .font(.system(size: 18, weight: .bold)).foregroundStyle(s.tone)
                    Text(s.detail).lineLimit(3).fixedSize(horizontal:false,vertical:true).textSelection(.enabled)
                }.padding(14).frame(maxWidth:.infinity,alignment:.leading)
                    .background(s.tone.opacity(0.10), in: RoundedRectangle(cornerRadius: 12))
                if !capture || !input {
                    Text("GUIからの再開にはMacの許可が必要です。許可後にモニターを開き直してください。").font(.caption).fixedSize(horizontal:false, vertical:true)
                    HStack {
                        if !capture { permission("画面収録", "ScreenCapture") }
                        if !input { permission("アクセシビリティ", "Accessibility") }
                    }
                }
                if working {
                    ProgressView().controlSize(.small)
                } else if s.state == "実行中" || s.state == "応答確認" {
                    Button { control("stop") } label: {
                        Label("周回を停止", systemImage: "stop.fill").frame(maxWidth:.infinity)
                    }.controlSize(.large).accessibilityLabel("周回を停止")
                } else if s.state == "停止" && !s.modes.isEmpty {
                    Menu {
                        ForEach(s.modes, id: \.self) { mode in
                            Button(Self.labels[mode] ?? mode) { control(mode) }
                        }
                    } label: {
                        Label("再開する画面を選ぶ", systemImage: "play.fill")
                    }.disabled(!capture || !input).menuStyle(.borderlessButton).padding(10)
                        .background(Color.teal.opacity(0.14), in: RoundedRectangle(cornerRadius:8))
                    Text("研鑽戦Ⅵの現在の画面を選択。残り予算で再開します。").font(.caption).foregroundStyle(.secondary)
                } else if s.state == "停止" {
                    Text("回復履歴を照合するまで再開できません。").font(.caption)
                }
                if !message.isEmpty {
                    Text(message).font(.caption).fixedSize(horizontal:false, vertical:true)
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
                Text("りんごの残り予算").font(.headline)
                ForEach(0..<2, id: \.self) { i in
                    HStack {
                        Text(i == 0 ? "赤銅" : "白銀")
                        ProgressView(value: Double(max(s.left[i],0)), total:Double(max(s.limits[i],1)))
                            .tint(i == 0 ? .orange : .gray)
                        Text("\(s.left[i]) / \(s.limits[i])").frame(width:78, alignment:.trailing)
                    }
                }
                Divider()
                Text("直近の記録").font(.headline)
                VStack(alignment:.leading, spacing:6) {
                    ForEach(Array(s.events.enumerated()), id: \.offset) { _, event in
                        Text(event)
                    }
                }
            } else {
                Text("台帳を読み取れません。自動で再確認します。").foregroundStyle(.orange)
            }
            Divider()
            HStack {
                Text(s.map { "確認 " + $0.updated } ?? "状態不明").foregroundStyle(.secondary)
                Spacer()
                Menu("設定") {
                    Button("周回YAMLを編集…", action: edit)
                    Button("サポート画像を登録…", action: images)
                }.fixedSize().controlSize(.small)
                Button("モニターを終了", action: quit).controlSize(.small)
                    .help("周回は停止しません")
            }
        }.padding(20).frame(width: 350).monospacedDigit()
    }
}

final class Monitor: NSObject, NSApplicationDelegate {
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    let panel = NSPanel(contentRect:.zero, styleMask:[.titled,.nonactivatingPanel,.fullSizeContentView],
                        backing:.buffered, defer:false)
    var host: NSHostingView<Dashboard>?
    let root = URL(fileURLWithPath: Bundle.main.object(forInfoDictionaryKey:"FarmWorkspace") as! String)
    var busy = false
    var working = false
    var message = ""

    func control(_ mode: String, _ snapshot: Snapshot) {
        guard !working else { return }
        working = true
        message = ""
        render(snapshot)
        let base = root
        DispatchQueue.global(qos:.userInitiated).async {
            let p = Process(), pipe = Pipe()
            p.executableURL = base.appendingPathComponent(".venv/bin/python")
            p.arguments = [base.appendingPathComponent("scripts/lancer_vi.py").path,
                           "--monitor", snapshot.runId, String(snapshot.pid), mode]
            p.standardError = pipe
            p.standardOutput = pipe
            var notice = ""
            do {
                if mode != "stop" {
                    let open = Process()
                    open.executableURL = URL(fileURLWithPath:"/usr/bin/open")
                    open.arguments = ["-a","iPhone Mirroring"]
                    try open.run()
                    open.waitUntilExit()
                }
                try p.run()
                let data = pipe.fileHandleForReading.readDataToEndOfFile()
                p.waitUntilExit()
                if p.terminationStatus != 0 {
                    notice = String(decoding:data, as:UTF8.self).trimmingCharacters(in:.whitespacesAndNewlines)
                }
            } catch { notice = "周回プログラムを呼び出せません" }
            let result = notice
            DispatchQueue.main.asyncAfter(deadline:.now() + 0.5) {
                self.message = result
                self.working = false
                self.poll()
            }
        }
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
        poll()
        let timer = Timer(timeInterval: 1, repeats: true) { [weak self] _ in self?.poll() }
        RunLoop.main.add(timer, forMode: .common)
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        panel.orderFrontRegardless()
        return true
    }

    @objc func toggle() {
        if panel.isVisible { panel.orderOut(nil) } else { panel.orderFrontRegardless(); poll() }
    }

    func poll() {
        guard !busy, !working else { return }
        busy = true
        let base = root
        DispatchQueue.global(qos:.utility).async {
            let p = Process(), pipe = Pipe()
            p.executableURL = base.appendingPathComponent(".venv/bin/python")
            p.arguments = [base.appendingPathComponent("scripts/monitor/status.py").path]
            p.standardOutput = pipe
            let result: Snapshot?
            do {
                try p.run()
                let data = pipe.fileHandleForReading.readDataToEndOfFile()
                p.waitUntilExit()
                result = try JSONDecoder().decode(Snapshot.self, from:data)
            } catch { result = nil }
            DispatchQueue.main.async { self.render(result); self.busy = false }
        }
    }

    func render(_ value: Snapshot?) {
        let title = value.map { "FGO  \($0.wins)勝  \($0.state)" } ?? "FGO  不明"
        item.button?.title = title
        item.button?.toolTip = value?.detail
        let view = Dashboard(s:value, control:{ [weak self] mode in
            if let value { self?.control(mode, value) }
        }, message:message, working:working, close:{ [weak self] in self?.panel.orderOut(nil) },
                             images:{ [root] in SupportImages.open(root: root) },
                             edit:{ [root] in QuestEditor.open(root: root) }, quit:{ NSApp.terminate(nil) })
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
}

@main
enum FarmMonitor {
    static func main() {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        let monitor = Monitor()
        app.delegate = monitor
        app.run()
        withExtendedLifetime(monitor) {}
    }
}
