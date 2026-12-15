import CryptoKit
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
        let sha256: String?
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

    enum Source {
        case saved(URL, profile: URL?)
        case live(profile: URL)

        var arguments: [String] {
            switch self {
            case .saved(let file, let profile):
                return [file.path, "--profile-library"] + (profile.map { ["--quest", $0.path] } ?? [])
            case .live(let profile):
                return ["--live", "--profile-library", "--quest", profile.path]
            }
        }
    }

    private enum ReadFailure: String, LocalizedError {
        case launch = "サポート画像の読取ツールを起動できません。モニターのビルドを確認してください。"
        case permission = "システム設定で周回モニターに画面収録を許可し、モニターを開き直してください。"
        case mirror = "iPhoneミラーリングを接続し、MacにFGOのサポート一覧を横向きで表示してください。"
        case changedScreen = "読み取り中に画面が変わりました。サポート一覧を表示したまま読み取り直してください。"
        case changedProfile = "読み取り中に周回YAMLが変わりました。設定を確認して読み取り直してください。"
        case noRows = "サポート一覧を表示し、行全体が写る位置で読み取り直してください。"
        case settings = "周回YAMLのサーバー、画面の補正、サポート画面の手本を確認してください。"
        case resources = "認識資材の準備を確認してください。READMEに準備手順があります。"
        case invalidResponse = "サポート画像の読み取り結果を表示できませんでした。"
        case unknown = "サポート一覧を読み取れませんでした。画面と周回YAMLを確認してください。"

        var errorDescription: String? { rawValue }

        static func from(_ tail: Data, source: Source) -> Self {
            let message = String(decoding: tail, as: UTF8.self)
            func has(_ fragments: String...) -> Bool {
                fragments.contains { message.contains($0) }
            }
            if case .live = source {
                if has("Screen Recording is not granted, so the screen cannot be read.") { return .permission }
                if has("ミラーリングウインドウを特定できません", "ミラーリング未接続",
                       "ミラーリングが一時停止中です", "iPhone本体の使用によりミラーリングが終了しました",
                       "Failed to capture screenshot.") { return .mirror }
                if has("読み取り中にミラーリングの位置や倍率が変わりました",
                       "読み取り中に画面または設定の候補が変わりました", "寸法変更") { return .changedScreen }
                if has("周回設定が変わりました") { return .changedProfile }
                if has("固定したコミットと一致しないか、追跡ファイルに変更があります",
                       "OCRモデルがありません", "実行ファイルを確認してください") { return .resources }
            }
            if has("サポート一覧を確認できません", "全体が写ったサポート行がありません",
                   "サポート画面を確認できません") { return .noRows }
            if has("登録情報が必要です", "未登録の編成", "確認ボタンの画像が不正",
                   "サポート確認ボタンの寸法が異なります", "missing calibration",
                   "mirroring calibration", "未対応の画面サイズ") { return .settings }
            return .unknown
        }
    }

    final class Request: @unchecked Sendable {
        private let process = Process()
        private let output = Pipe()
        private let errors = Pipe()
        private let source: Source
        private let lock = NSLock()
        private var cancelled = false
        private var failure = ReadFailure.unknown

        init(root: URL, source: Source) {
            self.source = source
            process.currentDirectoryURL = root
            process.executableURL = root.appendingPathComponent("target/debug/support-crops")
            process.arguments = source.arguments
            process.standardInput = FileHandle.nullDevice
            process.standardOutput = output
            process.standardError = errors
        }

        func cancel() {
            lock.withLock {
                cancelled = true
                if process.isRunning { process.interrupt() }
            }
        }

        func read() throws -> [Crop] {
            try lock.withLock {
                guard !cancelled else { throw CancellationError() }
                do { try process.run() }
                catch { throw ReadFailure.launch }
            }

            let drained = DispatchGroup()
            DispatchQueue.global(qos: .utility).async(group: drained) {
                let diagnostic = Self.readDiagnosticTail(self.errors.fileHandleForReading)
                let failure = ReadFailure.from(diagnostic, source: self.source)
                self.lock.withLock { self.failure = failure }
            }

            let json: Data
            do {
                json = try output.fileHandleForReading.readToEnd() ?? Data()
            } catch {
                cancel()
                throw ReadFailure.invalidResponse
            }
            process.waitUntilExit()
            drained.wait()
            guard process.terminationStatus == 0 else {
                throw lock.withLock { failure }
            }
            do { return try SupportImages.decode(json, source: source) }
            catch { throw ReadFailure.invalidResponse }
        }

        private static func readDiagnosticTail(_ file: FileHandle) -> Data {
            defer { try? file.close() }
            // Rust writes its error at exit, after the bridge's diagnostic output.
            let limit = 8 * 1024
            var tail = Data()
            while let chunk = try? file.read(upToCount: 4096), !chunk.isEmpty {
                tail.append(chunk)
                if tail.count > limit { tail.removeFirst(tail.count - limit) }
            }
            return tail
        }
    }

    nonisolated static func read(root: URL, file: URL, profile: URL? = nil) throws -> [Crop] {
        try Request(root: root, source: .saved(file, profile: profile)).read()
    }

    nonisolated private static func decode(_ json: Data, source: Source) throws -> [Crop] {
        let preview = try JSONDecoder().decode(Preview.self, from: json)
        let image: CGImage?
        switch source {
        case .saved(let file, _):
            let data = try Data(contentsOf: file)
            let digest = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
            guard preview.sha256 == digest,
                  let source = CGImageSourceCreateWithData(data as CFData, nil),
                  let original = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            image = original
        case .live:
            image = nil
        }
        let rows = preview.rows
        let names = ["portrait": ("portrait", "顔"), "player": ("player", "名前"),
                     "normal_ce": ("ce", "通常礼装"), "grand_ce1": ("grand-1", "冠位礼装 1"),
                     "grand_ce2": ("grand-2", "冠位礼装 2"), "grand_ce3": ("grand-3", "冠位礼装 3")]
        var result = [Crop]()
        for (index, row) in rows.enumerated() {
            for match in row {
                let box = match.rect
                guard let (kind, label) = names[match.kind], box.count == 4,
                      box[0] >= 0, box[1] >= 0, box[2] > 0, box[3] > 0 else {
                    throw CocoaError(.fileReadCorruptFile)
                }
                let crop: CGImage
                if let image {
                    let rect = CGRect(x: box[0], y: box[1], width: box[2], height: box[3])
                    guard let original = image.cropping(to: rect) else { throw CocoaError(.fileReadCorruptFile) }
                    crop = original
                } else {
                    guard let png = match.png,
                          let source = CGImageSourceCreateWithData(png as CFData, nil),
                          CGImageSourceGetType(source) as String? == UTType.png.identifier,
                          CGImageSourceGetCount(source) == 1,
                          let normalized = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
                        throw CocoaError(.fileReadCorruptFile)
                    }
                    crop = normalized
                }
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

@MainActor
final class SupportImageSession: ObservableObject {
    enum Phase {
        case idle
        case reading(SupportImages.Request)
        case preview(UUID, [SupportImages.Crop])
        case failed(String)
    }

    let root: URL
    let profile: URL?
    @Published private(set) var phase = Phase.idle
    private var closed = false

    init(root: URL, profile: URL?) {
        self.root = root
        self.profile = profile
    }

    var reading: Bool {
        if case .reading = phase { return true }
        return false
    }

    func readSaved(_ file: URL) {
        load(.saved(file, profile: profile))
    }

    func readLive() {
        guard let profile else { return }
        load(.live(profile: profile))
    }

    private func load(_ source: SupportImages.Source) {
        guard !closed, !reading else { return }
        let request = SupportImages.Request(root: root, source: source)
        phase = .reading(request)
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                Result { try request.read() }
            }.value
            guard let self, case .reading(let active) = phase, active === request else { return }
            switch result {
            case .success(let crops) where crops.isEmpty:
                phase = .failed("全体が写っているサポート行が見つかりません")
            case .success(let crops):
                phase = .preview(UUID(), crops)
            case .failure(let error):
                phase = .failed(error.localizedDescription)
            }
        }
    }

    func cancel() {
        if case .reading(let request) = phase {
            phase = .idle
            Task.detached { request.cancel() }
        }
    }

    func close() {
        closed = true
        cancel()
        phase = .idle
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
