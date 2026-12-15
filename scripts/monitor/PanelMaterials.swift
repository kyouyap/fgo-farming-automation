import AppKit
import CryptoKit
import Darwin
import ImageIO
import SwiftUI
import UniformTypeIdentifiers

struct PanelMaterialPreview {
    enum Failure: String, LocalizedError {
        case image = "戦利品のゲーム領域を保存したPNG（16:9・522×294以上）を選んでください。"
        case changedImage = "照合したPNGが変わりました。画像を選び直してください。"
        case tool = "素材を照合できません。保存画像とFGAのdrawableフォルダを確認してください。"
        case timeout = "素材の照合が時間内に終わりませんでした。"
        case response = "照合結果の素材名、位置、または画像を確認できません。"
        case selection = "表示中の候補を選び直してください。"
        case destination = "保存先に書き込めません。"
        case exists = "同名のアイコンが保存先にあります。別のフォルダを選んでください。"

        var errorDescription: String? { rawValue }
    }

    struct Cell: Hashable {
        let row: Int
        let column: Int
    }

    struct Candidate: Identifiable {
        let material: String
        let key: String
        let row: Int
        let column: Int
        let score: Double
        let image: CGImage
        fileprivate let png: Data

        var id: Cell { Cell(row: row, column: column) }
        var filename: String { "loot-\(key)-icon.png" }
    }

    private struct Report: Decodable {
        struct Match: Decodable {
            let material: String
            let key: String
            let row: Int
            let column: Int
            let score: Double
            let iconPNG: Data

            enum CodingKeys: String, CodingKey {
                case material, key, row, column, score
                case iconPNG = "icon_png"
            }
        }

        let sha256: String
        let candidates: [Match]
    }

    let candidates: [Candidate]

    static func read(root: URL, png: URL, drawable: URL) throws -> Self {
        try read(root: root, png: png, drawable: drawable, timeout: .seconds(20))
    }

    fileprivate static func read(root: URL, png: URL, drawable: URL, timeout: Duration) throws -> Self {
        let reader = MonitorReadHelper(timeout: timeout, timeoutError: Failure.timeout, toolError: Failure.tool)
        let imageLimit = 64 * 1024 * 1024
        let original = try reader.file(png, failure: Failure.image, limit: imageLimit)
        guard let (_, w, h) = pngSource(original) else { throw Failure.image }
        let (width, widthOverflow) = w.multipliedReportingOverflow(by: 9)
        let (height, heightOverflow) = h.multipliedReportingOverflow(by: 16)
        guard w >= 522, h >= 294, !widthOverflow, !heightOverflow, abs(width - height) <= 28 else { throw Failure.image }

        let reply = try reader.run(root: root, helper: "fgo",
                                   arguments: ["material-candidates", png.path, drawable.path], limit: 1_048_576)
        guard let report = try? JSONDecoder().decode(Report.self, from: reply), report.candidates.count <= 14 else {
            throw Failure.response
        }
        let digest = SHA256.hash(data: original).map { String(format: "%02x", $0) }.joined()
        guard report.sha256 == digest, try reader.file(png, failure: Failure.changedImage, limit: imageLimit) == original else {
            throw Failure.changedImage
        }

        var cells = Set<Cell>()
        let candidates = try report.candidates.map { match in
            try reader.check()
            let key = match.key.utf8
            guard (1...64).contains(key.count), key.first.map({ (97...122).contains($0) }) == true,
                  key.last != 95, !match.key.contains("__"),
                  key.allSatisfy({ (97...122).contains($0) || (48...57).contains($0) || $0 == 95 }),
                  !match.material.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  (1...2).contains(match.row), (1...7).contains(match.column),
                  cells.insert(Cell(row: match.row, column: match.column)).inserted,
                  (0...1).contains(match.score),
                  let (source, width, height) = pngSource(match.iconPNG), width == 112 && height == 96,
                  let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
                  image.colorSpace?.model == .monochrome else { throw Failure.response }
            return Candidate(material: match.material, key: match.key, row: match.row, column: match.column,
                             score: match.score, image: image, png: match.iconPNG)
        }
        try reader.check()
        return Self(candidates: candidates)
    }

    private static func pngSource(_ data: Data) -> (CGImageSource, Int, Int)? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              CGImageSourceGetType(source) as String? == UTType.png.identifier,
              CGImageSourceGetCount(source) == 1,
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? Int,
              let height = properties[kCGImagePropertyPixelHeight] as? Int,
              width > 0 && height > 0 else { return nil }
        return (source, width, height)
    }
}

@MainActor
final class PanelMaterialSession: ObservableObject {
    enum Phase {
        case idle
        case loading(UUID)
        case ready(UUID, PanelMaterialPreview)
        case failed(String)
    }

    @Published private(set) var phase = Phase.idle
    @Published private(set) var image: URL?
    @Published private(set) var drawable: URL?
    private let root: URL
    private let timeout: Duration
    private var worker: Task<Result<PanelMaterialPreview, Error>, Never>?

    init(root: URL, timeout: Duration = .seconds(20)) {
        self.root = root
        self.timeout = timeout
    }

    var canRead: Bool {
        if case .loading = phase { return false }
        return image != nil && drawable != nil
    }

    func chooseImage(_ url: URL) {
        reset()
        image = url.resolvingSymlinksInPath()
    }

    func chooseDrawable(_ url: URL) {
        reset()
        drawable = url.resolvingSymlinksInPath()
    }

    func reset() {
        worker?.cancel()
        worker = nil
        phase = .idle
    }

    func read() {
        guard canRead, let image, let drawable else { return }
        let id = UUID()
        let worker = Task.detached(priority: .userInitiated) { [root, timeout] in
            Result { try PanelMaterialPreview.read(root: root, png: image, drawable: drawable, timeout: timeout) }
        }
        self.worker = worker
        phase = .loading(id)
        Task { [weak self] in
            let result = await worker.value
            guard let self, case .loading(let current) = phase, current == id else { return }
            self.worker = nil
            switch result {
            case .success(let preview): phase = .ready(id, preview)
            case .failure(let error): phase = .failed(error.localizedDescription)
            }
        }
    }

    func save(_ cell: PanelMaterialPreview.Cell, from id: UUID, to destination: URL) throws -> URL {
        typealias Failure = PanelMaterialPreview.Failure
        guard case .ready(let current, let preview) = phase, id == current,
              let candidate = preview.candidates.first(where: { $0.id == cell }) else { throw Failure.selection }
        guard destination.isFileURL, let canonical = realpath(destination.path, nil) else { throw Failure.destination }
        defer { free(canonical) }
        let folder = URL(fileURLWithPath: String(cString: canonical), isDirectory: true)
        let flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC
        var directory = Darwin.open("/", flags)
        guard directory >= 0 else { throw Failure.destination }
        defer { Darwin.close(directory) }
        for part in folder.pathComponents.dropFirst() {
            let next = Darwin.openat(directory, part, flags)
            guard next >= 0 else { throw Failure.destination }
            Darwin.close(directory)
            directory = next
        }
        let temporary = ".loot-icon-\(UUID().uuidString).tmp"
        let fd = Darwin.openat(directory, temporary, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { throw Failure.destination }
        defer { unlinkat(directory, temporary, 0) }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        do {
            try file.write(contentsOf: candidate.png)
            try file.close()
        } catch {
            throw Failure.destination
        }
        let name = candidate.filename
        guard renameatx_np(directory, temporary, directory, name, UInt32(RENAME_EXCL)) == 0 else {
            throw errno == EEXIST ? Failure.exists : Failure.destination
        }
        return folder.appendingPathComponent(name)
    }
}

struct PanelMaterials: View {
    @MainActor private static var window: NSWindow?
    @StateObject private var session: PanelMaterialSession
    @State private var pickingPNG = false
    @State private var pickingDrawable = false

    @MainActor
    static func open(root: URL) {
        if window == nil {
            let session = PanelMaterialSession(root: root)
            let view = PanelMaterials(session: session)
                .onReceive(NotificationCenter.default.publisher(for: NSWindow.willCloseNotification)) { note in
                    if note.object as? NSWindow === window {
                        session.reset()
                        window = nil
                    }
                }
            let opened = NSWindow(contentViewController: NSHostingController(rootView: view))
            opened.title = "戦利品の素材アイコン登録"
            opened.isReleasedWhenClosed = false
            opened.setContentSize(NSSize(width: 700, height: 610))
            opened.center()
            window = opened
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            LabeledContent("保存した戦利品PNG") {
                Text(session.image?.lastPathComponent ?? "未選択").lineLimit(1)
                Button("PNGを選ぶ…") { pickingPNG = true }
                    .fileImporter(isPresented: $pickingPNG, allowedContentTypes: [.png]) { result in
                        if case .success(let url) = result { session.chooseImage(url) }
                    }
            }
            LabeledContent("FGAのdrawableフォルダ") {
                Text(session.drawable?.path ?? "未選択").lineLimit(1).truncationMode(.middle)
                Button("フォルダを選ぶ…") { pickingDrawable = true }
                    .fileImporter(isPresented: $pickingDrawable, allowedContentTypes: [.folder]) { result in
                        if case .success(let url) = result { session.chooseDrawable(url) }
                    }
            }
            Text("固定版 FGA 972ff4c の app/src/main/res/drawable を選んでください。")
                .foregroundStyle(.secondary)
            Button("素材候補を表示", action: session.read)
                .buttonStyle(.borderedProminent)
                .disabled(!session.canRead)
            Divider()
            switch session.phase {
            case .idle:
                Text("保存画像から素材の候補を探します。")
                    .foregroundStyle(.secondary)
            case .loading:
                HStack {
                    ProgressView("素材を照合中").controlSize(.small)
                    Button("中止", action: session.reset)
                }
            case .ready(_, let preview) where preview.candidates.isEmpty:
                Text("既知の素材に一致する候補はありません。")
            case .ready(let id, let preview):
                MaterialCandidateList(session: session, previewID: id, candidates: preview.candidates).id(id)
            case .failed(let message):
                Text(message).foregroundStyle(.red).textSelection(.enabled)
            }
            Text("個数の手本と、周回YAMLへの素材キーの登録は別途必要です。")
                .foregroundStyle(.secondary)
            Spacer(minLength: 0)
        }
        .padding()
        .frame(minWidth: 580, minHeight: 400, alignment: .topLeading)
    }
}

private struct MaterialCandidateList: View {
    let session: PanelMaterialSession
    let previewID: UUID
    let candidates: [PanelMaterialPreview.Candidate]
    @State private var selection: PanelMaterialPreview.Cell?
    @State private var pending: PanelMaterialPreview.Cell?
    @State private var pickingDestination = false
    @State private var message = ""

    var body: some View {
        List(candidates, selection: $selection) { candidate in
            HStack(spacing: 12) {
                Image(decorative: candidate.image, scale: 1).resizable().scaledToFit()
                    .frame(width: 82, height: 70)
                VStack(alignment: .leading, spacing: 4) {
                    Text(candidate.material).font(.headline)
                    Text(candidate.filename).font(.caption)
                    Text("\(candidate.row)行 \(candidate.column)列 · 照合スコア \(candidate.score.formatted(.number.precision(.fractionLength(3))))")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            .tag(candidate.id)
        }
        .frame(minHeight: 150)

        HStack {
            Button("選んだ素材を保存…") {
                pending = selection
                pickingDestination = true
            }
            .disabled(selection == nil)
            .fileImporter(isPresented: $pickingDestination, allowedContentTypes: [.folder]) { result in
                guard let cell = pending, case .success(let folder) = result else { return }
                pending = nil
                do {
                    let saved = try session.save(cell, from: previewID, to: folder)
                    message = "\(saved.lastPathComponent) を保存しました。"
                } catch {
                    message = error.localizedDescription
                }
            }
            Text(message).textSelection(.enabled)
        }
    }
}
