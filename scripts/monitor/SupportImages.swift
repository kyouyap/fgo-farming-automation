import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct SupportImages: View {
    typealias Crop = SupportImageLibrary.Crop
    typealias Request = SupportImageLibrary.Request
    typealias Source = SupportImageLibrary.Source

    let root: URL
    let crops: [Crop]
    @State private var group = ""
    @State private var notice = "保存する画像だけ選んでください。周回設定には自動反映しません。"
    @State private var saved = Set<String>()
    @State private var saving = false

    var body: some View {
        VStack(alignment: .leading) {
            if let region = crops.first?.server {
                LabeledContent("保存先サーバー", value: region.uppercased())
                if region == "en" || region == "kr" {
                    Text("周回には同じ言語の画面の手本も登録してください。")
                        .font(.caption)
                }
            }
            TextField("登録名（再臨・霊衣の差分には同じ名前を指定）", text: $group)
            Text(notice).font(.caption).textSelection(.enabled)
            List(crops) { crop in
                HStack {
                    VStack(alignment: .leading) {
                        Text(crop.label)
                        Text(crop.registration).font(.caption).foregroundStyle(.secondary)
                            .lineLimit(1).help(crop.registration)
                    }.frame(width: 145, alignment: .leading)
                    Image(decorative: crop.image, scale: 1).resizable().scaledToFit().frame(width: 200, height: 60)
                    Spacer()
                    Button(saved.contains(crop.id) ? "保存済み" : "保存") { save(crop) }
                        .disabled(saving || saved.contains(crop.id)
                                  || group.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }.padding().frame(minWidth: 520, minHeight: 400)
    }

    private func save(_ crop: Crop) {
        saving = true
        let name = group
        Task {
            let result = await SupportImageLibrary.save(root: root, crop: crop, group: name)
            notice = result.message
            if result.stored { saved.insert(crop.id) }
            saving = false
        }
    }

    @MainActor private static var registrationWindow: NSWindow?

    @MainActor
    static func open(root: URL, profile: URL? = nil) {
        registrationWindow?.close()
        let session = SupportImageSession(root: root, profile: profile)
        let view = SupportImageRegistration(session: session)
            .onReceive(NotificationCenter.default.publisher(for: NSWindow.willCloseNotification)) { note in
                if note.object as? NSWindow === registrationWindow {
                    session.close()
                    registrationWindow = nil
                }
            }
        let window = NSWindow(contentViewController: NSHostingController(rootView: view))
        window.title = "サポート画像の登録"
        window.isReleasedWhenClosed = false
        window.setContentSize(NSSize(width: 590, height: 670))
        window.center()
        registrationWindow = window
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
    }
}

private struct SupportImageRegistration: View {
    @StateObject var session: SupportImageSession
    @State private var choosingFile = false

    var body: some View {
        VStack(alignment: .leading) {
            if let profile = session.profile {
                LabeledContent("周回YAML", value: profile.lastPathComponent)
                    .help(profile.path)
            }
            HStack {
                Button("保存PNGを選ぶ…") { choosingFile = true }
                    .disabled(session.reading)
                if session.profile != nil {
                    Button("現在のミラーリング画面を読む", action: session.readLive)
                        .disabled(session.reading)
                }
            }
            Text(SupportImageLibrary.readOnlyNotice).font(.caption).foregroundStyle(.secondary)
            switch session.phase {
            case .idle:
                Text("サポート一覧の画像を選んでください。").foregroundStyle(.secondary)
            case .reading:
                HStack {
                    ProgressView().controlSize(.small)
                    Text("サポート一覧を読み取っています")
                    Button("中止", action: session.cancel)
                }
            case .preview(let id, let crops):
                SupportImages(root: session.root, crops: crops).id(id)
            case .failed(let message):
                Text(message).foregroundStyle(.red).textSelection(.enabled)
            }
            Spacer(minLength: 0)
        }
        .padding()
        .frame(minWidth: 550, minHeight: 470, alignment: .topLeading)
        .fileImporter(isPresented: $choosingFile, allowedContentTypes: [.png]) { result in
            if case .success(let file) = result { session.readSaved(file) }
        }
    }
}

extension SupportImages {
    static func registerTab(root: URL, profile: URL) {
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.png]
        picker.directoryURL = root.appendingPathComponent(".local/calibration")
        picker.message = "サポート一覧全体が写ったPNGを選んでください"
        NSApp.activate(ignoringOtherApps: true)
        guard picker.runModal() == .OK, let file = picker.url,
              let image = NSImage(contentsOf: file) else { return }
        let prompt = NSAlert()
        prompt.messageText = "指定クラスは選択されていますか？"
        prompt.informativeText = profile.lastPathComponent + " の support.class_tab に指定したアイコンだけを登録します。既存の手本は上書きしません。"
        let preview = NSImageView(frame: NSRect(x: 0, y: 0, width: 560, height: 315))
        preview.imageScaling = .scaleProportionallyUpOrDown
        preview.image = image
        prompt.accessoryView = preview
        prompt.addButton(withTitle: "キャンセル")
        prompt.addButton(withTitle: "選択中として保存")
        prompt.addButton(withTitle: "未選択として保存")
        let state: String
        switch prompt.runModal() {
        case .alertSecondButtonReturn: state = "on"
        case .alertThirdButtonReturn: state = "off"
        default: return
        }
        DispatchQueue.global(qos: .userInitiated).async {
            let process = Process(), output = Pipe()
            process.currentDirectoryURL = root
            process.executableURL = root.appendingPathComponent("target/debug/support-crops")
            process.arguments = [file.path, "--tab-yaml", profile.path, "--tab-state", state]
            process.standardError = output
            process.standardOutput = output
            do {
                try process.run()
                let message = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                process.waitUntilExit()
                let ok = process.terminationStatus == 0
                DispatchQueue.main.async {
                    let note = NSAlert()
                    note.messageText = ok ? "クラス画像を保存しました" : "クラス画像を保存できません"
                    note.informativeText = message
                    note.runModal()
                }
            } catch {
                DispatchQueue.main.async { NSAlert(error: error).runModal() }
            }
        }
    }
}
