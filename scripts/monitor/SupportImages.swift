import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct SupportImages: View {
    struct Row: Decodable {
        let portrait, player, normal_ce: [Int]
        let grand_ce: [[Int]]
    }

    struct Crop: Identifiable {
        let id: String
        let kind: String
        let label: String
        let image: CGImage

        func save(root: URL, group: String) throws -> URL {
            let name = group.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !name.isEmpty, name.first != ".", !name.contains("/"), !name.contains(":") else {
                throw NSError(domain: "SupportImages", code: 1, userInfo: [NSLocalizedDescriptionKey: "登録名を確認してください"])
            }
            let dir = root.appendingPathComponent(".local/support-library").appendingPathComponent(name)
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            let path = dir.appendingPathComponent(kind + "-" + UUID().uuidString + ".png")
            guard let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else {
                throw CocoaError(.fileWriteUnknown)
            }
            try data.write(to: path, options: .withoutOverwriting)
            return path
        }
    }

    static func read(root: URL, file: URL) throws -> [Crop] {
        let p = Process(), pipe = Pipe()
        p.currentDirectoryURL = root
        p.executableURL = root.appendingPathComponent("target/debug/support-crops")
        p.arguments = [file.path]
        p.standardOutput = pipe
        try p.run()
        let json = pipe.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        guard p.terminationStatus == 0, let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            throw CocoaError(.fileReadCorruptFile)
        }
        let rows = try JSONDecoder().decode([Row].self, from: json)
        var result = [Crop]()
        for (index, row) in rows.enumerated() {
            var parts = [("portrait", "顔", row.portrait), ("player", "名前", row.player),
                         ("ce", "通常礼装", row.normal_ce)]
            for (slot, box) in row.grand_ce.enumerated() {
                parts.append(("grand-\(slot + 1)", "冠位礼装 \(slot + 1)", box))
            }
            for (kind, label, box) in parts where box.count == 4 {
                let rect = CGRect(x: box[0], y: box[1], width: box[2], height: box[3])
                if let crop = image.cropping(to: rect) {
                    result.append(Crop(id: "\(index)-\(kind)", kind: kind, label: "\(index + 1)行目  " + label, image: crop))
                }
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
            TextField("登録名（再臨・霊衣の差分には同じ名前を指定）", text: $group)
            Text(notice).font(.caption).textSelection(.enabled)
            List(crops) { crop in
                HStack {
                    Text(crop.label).frame(width: 145, alignment: .leading)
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

    static func open(root: URL) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png]
        panel.directoryURL = root.appendingPathComponent(".local/calibration")
        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let file = panel.url else { return }
        do {
            let crops = try read(root: root, file: file)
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
