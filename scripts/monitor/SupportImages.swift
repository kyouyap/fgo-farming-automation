import AppKit
import Darwin
import SwiftUI
import UniformTypeIdentifiers

struct SupportImages: View {
    private struct Match: Decodable {
        enum Status: String, Decodable { case matched, unmatched, ambiguous }
        let kind: String
        let status: Status
        let group: String?
        let rect: [Int]
        let png: Data?
    }

    private enum RegistrationServer: String, Decodable {
        case jp, cn, tw, en, kr

        var folder: String {
            self == .jp ? ".local/support-library" : ".local/servers/\(rawValue)/support-library"
        }
    }

    private struct Preview: Decodable {
        let server: RegistrationServer
        let rows: [[Match]]
    }

    struct Crop: Identifiable {
        let server: String
        let id: String
        let kind: String
        let label: String
        let registration: String
        let image: CGImage
        let normalizedPNG: Data?

        func save(root: URL, group: String) throws -> URL {
            let name = group.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !name.isEmpty, name.first != ".", !name.contains("/"), !name.contains(":"), !name.utf8.contains(0) else {
                throw NSError(domain: "SupportImages", code: 1, userInfo: [NSLocalizedDescriptionKey: "登録名を確認してください"])
            }
            guard let region = RegistrationServer(rawValue: server) else { throw CocoaError(.fileReadCorruptFile) }
            let dir = root.appendingPathComponent(region.folder).appendingPathComponent(name)
            let path = dir.appendingPathComponent(kind + "-" + UUID().uuidString + ".png")
            guard let data = normalizedPNG ?? NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else {
                throw CocoaError(.fileWriteUnknown)
            }
            // Keep the destination pinned from the project root through the group.
            let flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC
            var parent = Darwin.open(root.path, flags)
            guard parent >= 0 else { throw CocoaError(.fileWriteNoPermission) }
            defer { Darwin.close(parent) }
            for part in region.folder.components(separatedBy: "/") + [name] {
                guard mkdirat(parent, part, 0o700) == 0 || errno == EEXIST else {
                    throw CocoaError(.fileWriteNoPermission)
                }
                let child = Darwin.openat(parent, part, flags)
                guard child >= 0 else { throw CocoaError(.fileWriteNoPermission) }
                Darwin.close(parent)
                parent = child
            }
            let leaf = path.lastPathComponent
            let fd = Darwin.openat(parent, leaf, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
            guard fd >= 0 else { throw CocoaError(.fileWriteNoPermission) }
            let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
            do {
                try file.write(contentsOf: data)
                try file.close()
            } catch {
                unlinkat(parent, leaf, 0)
                throw error
            }
            return path
        }
    }

    static func read(root: URL, file: URL, profile: URL? = nil) throws -> [Crop] {
        let p = Process(), pipe = Pipe()
        p.currentDirectoryURL = root
        p.executableURL = root.appendingPathComponent("target/debug/support-crops")
        p.arguments = [file.path, "--profile-library"] + (profile.map { ["--quest", $0.path] } ?? [])
        p.standardOutput = pipe
        try p.run()
        let json = pipe.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        guard p.terminationStatus == 0, let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let preview = try JSONDecoder().decode(Preview.self, from: json)
        let rows = preview.rows
        let names = ["portrait": ("portrait", "顔"), "player": ("player", "名前"),
                     "normal_ce": ("ce", "通常礼装"), "grand_ce1": ("grand-1", "冠位礼装 1"),
                     "grand_ce2": ("grand-2", "冠位礼装 2"), "grand_ce3": ("grand-3", "冠位礼装 3")]
        var result = [Crop]()
        for (index, row) in rows.enumerated() {
            for match in row {
                let box = match.rect
                guard let (kind, label) = names[match.kind], box.count == 4 else {
                    throw CocoaError(.fileReadCorruptFile)
                }
                let rect = CGRect(x: box[0], y: box[1], width: box[2], height: box[3])
                guard let crop = image.cropping(to: rect) else { throw CocoaError(.fileReadCorruptFile) }
                let registration: String
                switch match.status {
                case .matched:
                    guard let name = match.group else { throw CocoaError(.fileReadCorruptFile) }
                    registration = name
                case .ambiguous: registration = "複数の登録名が一致"
                case .unmatched: registration = "一致なし"
                }
                result.append(Crop(server: preview.server.rawValue, id: "\(index)-\(kind)", kind: kind,
                                   label: "\(index + 1)行目  " + label,
                                   registration: registration, image: crop, normalizedPNG: match.png))
            }
        }
        return result
    }

    let root: URL
    let crops: [Crop]
    @State private var group = ""
    @State private var notice = "保存する画像だけ選んでください。周回設定には自動反映しません。"
    @State private var saved = Set<String>()

    var body: some View {
        VStack(alignment: .leading) {
            if let region = crops.first?.server, region == "en" || region == "kr" {
                Text("\(region.uppercased()) のサポート画像を登録します。周回には同じ言語の画面の手本も登録してください。")
                    .font(.caption)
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
                    Button(saved.contains(crop.id) ? "保存済み" : "保存") {
                        do {
                            let url = try crop.save(root: root, group: group)
                            notice = url.deletingLastPathComponent().path
                            saved.insert(crop.id)
                        } catch { notice = error.localizedDescription }
                    }.disabled(group.isEmpty || saved.contains(crop.id))
                }
            }
        }.padding().frame(minWidth: 520, minHeight: 400)
    }

    static func open(root: URL, profile: URL? = nil) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png]
        panel.directoryURL = root.appendingPathComponent(".local/calibration")
        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let file = panel.url else { return }
        do {
            let crops = try read(root: root, file: file, profile: profile)
            guard !crops.isEmpty else {
                let alert = NSAlert()
                alert.messageText = "全体が写っているサポート行が見つかりません"
                alert.runModal()
                return
            }
            let view = SupportImages(root: root, crops: crops)
            let window = NSWindow(contentViewController: NSHostingController(rootView: view))
            window.title = "サポート画像の登録"
            window.setContentSize(NSSize(width: 590, height: 620))
            window.center()
            window.makeKeyAndOrderFront(nil)
        } catch { NSAlert(error: error).runModal() }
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
