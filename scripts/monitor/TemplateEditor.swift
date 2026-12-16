import AppKit
import Darwin
import ImageIO
import SwiftUI
import UniformTypeIdentifiers

struct TemplateRect: Equatable {
    let x: Int
    let y: Int
    let width: Int
    let height: Int

    var cgRect: CGRect { CGRect(x: x, y: y, width: width, height: height) }
    var yaml: String { "[\(x), \(y), \(width), \(height)]" }

    func fits(width columns: Int, height rows: Int) -> Bool {
        x >= 0 && y >= 0 && width > 0 && height > 0
            && width <= columns && height <= rows && x <= columns - width && y <= rows - height
    }

    static func dragged(from start: CGPoint, to end: CGPoint, display: CGSize, pixels: CGSize) -> TemplateRect? {
        guard display.width > 0, display.height > 0,
              start.x.isFinite, start.y.isFinite, end.x.isFinite, end.y.isFinite else { return nil }

        func pixel(_ point: CGFloat, displayLength: CGFloat, pixelLength: CGFloat) -> CGFloat {
            max(0, min(1, point / displayLength)) * pixelLength
        }

        let left = pixel(min(start.x, end.x), displayLength: display.width, pixelLength: pixels.width)
        let right = pixel(max(start.x, end.x), displayLength: display.width, pixelLength: pixels.width)
        let top = pixel(min(start.y, end.y), displayLength: display.height, pixelLength: pixels.height)
        let bottom = pixel(max(start.y, end.y), displayLength: display.height, pixelLength: pixels.height)
        guard right > left, bottom > top else { return nil }
        let x = Int(left.rounded(.down)), y = Int(top.rounded(.down))
        return TemplateRect(x: x, y: y, width: Int(right.rounded(.up)) - x, height: Int(bottom.rounded(.up)) - y)
    }

    func panelYAML(filename: String) -> String {
        let quoted = filename.unicodeScalars.map { scalar -> String in
            switch scalar.value {
            case 0x22: return #"\""#
            case 0x5c: return #"\\"#
            case 0x00...0x1f, 0x7f...0x9f, 0x2028, 0x2029, 0xfeff, 0xfffe, 0xffff:
                return String(format: "\\u%04X", scalar.value)
            default: return String(scalar)
            }
        }.joined()
        return "image: \"\(quoted)\"\nrect: \(yaml)"
    }
}

enum TemplateCoordinates: String, CaseIterable, Identifiable {
    case source = "元画像"
    case mirror = "ミラー 868×440"
    case battle = "戦闘 1920×1080"
    case counts = "AP・在庫 697×392"

    var id: Self { self }

    var dimensions: (width: Int, height: Int)? {
        switch self {
        case .source: return nil
        case .mirror: return (868, 440)
        case .battle: return (1920, 1080)
        case .counts: return (CountRegion.width, CountRegion.height)
        }
    }
}

enum CountRegion: String, CaseIterable, Identifiable {
    case ap, bronze, blue, silver, gold, quartz

    var id: Self { self }
    var title: String {
        switch self {
        case .ap: return "現在AP"
        case .bronze: return "赤銅の在庫"
        case .blue: return "青銅の在庫"
        case .silver: return "白銀の在庫"
        case .gold: return "黄金の在庫"
        case .quartz: return "聖晶石の所持数"
        }
    }

    static let width = 697
    static let height = 392
    static let required: [CountRegion] = [.ap, .bronze, .silver]

    func accepts(_ rect: TemplateRect) -> Bool {
        guard rect.fits(width: Self.width, height: Self.height) else { return false }
        switch self {
        case .ap: return rect.x >= 20 && rect.x + rect.width <= Self.width - 15
        case .blue, .gold:
            let row = self == .blue ? 191 : 178
            return rect.x >= 408 && rect.x + rect.width <= 518
                && rect.y >= row - 36 && rect.y + rect.height <= row - 5
        case .quartz:
            return rect.x >= 408 && rect.x + rect.width <= 518 && rect.y >= 61 && rect.y + rect.height <= 92
        case .bronze, .silver: return true
        }
    }

    func fractions(_ rect: TemplateRect) -> [Double] {
        let x = Double(rect.x) / Double(Self.width)
        let y = Double(rect.y) / Double(Self.height)
        return [x, y, min(Double(rect.width) / Double(Self.width), 1 - x),
                min(Double(rect.height) / Double(Self.height), 1 - y)]
    }

    func rectangle(from value: Any?) -> TemplateRect? {
        guard let value, let data = try? JSONSerialization.data(withJSONObject: value, options: .fragmentsAllowed),
              let box = try? JSONDecoder().decode([Double].self, from: data),
              box.count == 4, box.allSatisfy({ (0...1).contains($0) }),
              box[2] > 0, box[3] > 0, box[0] + box[2] <= 1, box[1] + box[3] <= 1 else { return nil }
        let left = Int((box[0] * Double(Self.width)).rounded())
        let top = Int((box[1] * Double(Self.height)).rounded())
        let right = Int(((box[0] + box[2]) * Double(Self.width)).rounded())
        let bottom = Int(((box[1] + box[3]) * Double(Self.height)).rounded())
        let rect = TemplateRect(x: left, y: top, width: right - left, height: bottom - top)
        return accepts(rect) ? rect : nil
    }
}

struct CountRegistration {
    enum Failure: LocalizedError {
        case unsafePath, calibration, invalidJSON, invalidRegion(CountRegion), required(CountRegion)
        case changed, recoveredBackup(String), writeFailed

        var errorDescription: String? {
            switch self {
            case .unsafePath: return "手本ディレクトリと校正ファイルに通常のローカルパスを指定してください。リンクは使用できません。"
            case .calibration: return "preview.json のミラー校正が 868×440 / [98, 39, 697, 392] と一致しません。"
            case .invalidJSON: return "既存の counts.json を読み取れません。内容を確認してください。"
            case .invalidRegion(let region): return "\(region.title)を指定できる範囲で数字を囲んでください。"
            case .required(let region): return "\(region.title)の読み取り範囲を登録してください。"
            case .changed: return "確認後に手本ディレクトリまたは校正が変更されました。保存先を選び直してください。"
            case .recoveredBackup(let path): return "保存中に校正が変更されました。保存時に退避したファイルを確認してください。\n\(path)"
            case .writeFailed: return "手本ディレクトリに counts.json を保存できませんでした。"
            }
        }
    }

    private struct Identity: Equatable {
        let device: dev_t
        let inode: ino_t

        init(_ attributes: stat) {
            device = attributes.st_dev
            inode = attributes.st_ino
        }
    }

    private struct Snapshot: Equatable {
        let identity: Identity
        let data: Data
    }

    private struct Calibration: Decodable {
        let size, viewport: [Int]
    }

    let folder: URL
    private let directory: Identity
    private let calibration: Snapshot
    private let previous: Snapshot?
    private let values: [String: Any]

    init(folder: URL) throws {
        self.folder = folder
        let fd = try Self.openDirectory(folder)
        defer { close(fd) }
        directory = Identity(try Self.attributes(fd))
        guard let calibration = try Self.read("preview.json", at: fd),
              Self.uniqueJSONKeys(calibration.data),
              let preview = try? JSONDecoder().decode(Calibration.self, from: calibration.data),
              preview.size == [868, 440], preview.viewport == [98, 39, 697, 392] else { throw Failure.calibration }
        self.calibration = calibration
        previous = try Self.read("counts.json", at: fd)
        if let previous {
            guard let object = try? JSONSerialization.jsonObject(with: previous.data),
                  let counts = object as? [String: Any],
                  Self.uniqueJSONKeys(previous.data) else { throw Failure.invalidJSON }
            values = counts
        } else {
            values = [:]
        }
    }

    var hasExistingFile: Bool { previous != nil }

    func existing(_ field: CountRegion) -> String {
        guard let value = values[field.rawValue] else { return "未登録" }
        return field.rectangle(from: value)?.yaml ?? "不正な登録値"
    }

    func makeData(_ edits: [CountRegion: TemplateRect]) throws -> Data {
        var result = values
        for field in CountRegion.allCases {
            if let rect = edits[field] {
                guard field.accepts(rect) else { throw Failure.invalidRegion(field) }
                result[field.rawValue] = field.fractions(rect)
            } else if CountRegion.required.contains(field), field.rectangle(from: values[field.rawValue]) == nil {
                throw Failure.required(field)
            } else if let value = values[field.rawValue], !(value is NSNull), field.rectangle(from: value) == nil {
                throw Failure.invalidRegion(field)
            }
        }
        return try JSONSerialization.data(withJSONObject: result, options: [.prettyPrinted, .sortedKeys]) + Data([0x0A])
    }

    func save(_ edits: [CountRegion: TemplateRect]) throws -> URL? {
        guard !edits.isEmpty else { throw Failure.writeFailed }
        let data = try makeData(edits)
        let fd = try Self.openDirectory(folder)
        defer { close(fd) }
        guard try Identity(Self.attributes(fd)) == directory,
              try Self.read("preview.json", at: fd) == calibration,
              try Self.read("counts.json", at: fd) == previous else { throw Failure.changed }

        let name = "counts-before-\(UUID().uuidString).json"
        let file = openat(fd, name, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard file >= 0 else { throw Failure.writeFailed }
        let writer = FileHandle(fileDescriptor: file, closeOnDealloc: true)
        var removeTemporary = true
        defer {
            try? writer.close()
            if removeTemporary { unlinkat(fd, name, 0) }
        }
        try writer.write(contentsOf: data)
        try writer.synchronize()
        let created = Snapshot(identity: Identity(try Self.attributes(file)), data: data)

        guard try Self.read("preview.json", at: fd) == calibration,
              try Self.read("counts.json", at: fd) == previous,
              try Self.read(name, at: fd) == created else { throw Failure.changed }
        if let previous {
            // Keep the displaced file as a backup and compare it with the reviewed file.
            guard renameatx_np(fd, name, fd, "counts.json", UInt32(RENAME_SWAP)) == 0 else { throw Failure.writeFailed }
            removeTemporary = false
            let backup = folder.appendingPathComponent(name)
            let installed = try? Self.read("counts.json", at: fd)
            guard installed == created, (try? Self.read(name, at: fd)) == previous else {
                if installed?.identity == created.identity,
                   renameatx_np(fd, name, fd, "counts.json", UInt32(RENAME_SWAP)) == 0 {
                    removeTemporary = true
                    throw Failure.changed
                }
                throw Failure.recoveredBackup(backup.path)
            }
            return backup
        }
        guard renameatx_np(fd, name, fd, "counts.json", UInt32(RENAME_EXCL)) == 0 else {
            throw errno == EEXIST ? Failure.changed : Failure.writeFailed
        }
        removeTemporary = false
        guard try Self.read("counts.json", at: fd) == created else { throw Failure.changed }
        return nil
    }

    private static func openDirectory(_ url: URL) throws -> Int32 {
        let parts = url.pathComponents
        let localHost = url.host.map { $0.isEmpty || $0 == "localhost" } ?? true
        guard url.isFileURL, localHost, parts.first == "/", parts.count > 1 else { throw Failure.unsafePath }
        let flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC
        var fd = open("/", flags)
        guard fd >= 0 else { throw Failure.unsafePath }
        for part in parts.dropFirst() {
            guard !part.isEmpty, part != ".", part != "..", !part.contains("/"), !part.utf8.contains(0) else {
                close(fd)
                throw Failure.unsafePath
            }
            let next = openat(fd, part, flags)
            close(fd)
            guard next >= 0 else { throw Failure.unsafePath }
            fd = next
        }
        return fd
    }

    private static func attributes(_ fd: Int32) throws -> stat {
        var info = stat()
        guard fstat(fd, &info) == 0 else { throw Failure.unsafePath }
        return info
    }

    private static func read(_ name: String, at directory: Int32) throws -> Snapshot? {
        let fd = openat(directory, name, O_RDONLY | O_NONBLOCK | O_NOFOLLOW | O_CLOEXEC)
        if fd < 0 {
            if errno == ENOENT { return nil }
            throw Failure.unsafePath
        }
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        let limit = 1024 * 1024
        let info = try attributes(fd)
        guard info.st_mode & S_IFMT == S_IFREG, info.st_nlink == 1,
              info.st_size >= 0, info.st_size <= limit else { throw Failure.unsafePath }
        var data = Data()
        while let chunk = try handle.read(upToCount: min(65536, limit + 1 - data.count)), !chunk.isEmpty {
            data.append(chunk)
            guard data.count <= limit else { throw Failure.unsafePath }
        }
        return Snapshot(identity: Identity(info), data: data)
    }

    private static func uniqueJSONKeys(_ data: Data) -> Bool {
        // The JSON parser has checked syntax. Check decoded member names before it drops duplicates.
        guard String(data: data, encoding: .utf8) != nil, !data.contains(0) else { return false }
        let bytes = Array(data)
        var scopes: [Set<String>?] = []
        var index = 0
        while index < bytes.count {
            switch bytes[index] {
            case 0x7B: scopes.append(Set())  // {
            case 0x5B: scopes.append(nil)    // [
            case 0x7D, 0x5D:
                guard !scopes.isEmpty else { return false }
                scopes.removeLast()
            case 0x22:
                let start = index
                index += 1
                while index < bytes.count && bytes[index] != 0x22 {
                    index += bytes[index] == 0x5C ? 2 : 1
                }
                guard index < bytes.count else { return false }
                var next = index + 1
                while next < bytes.count && [0x20, 0x09, 0x0A, 0x0D].contains(bytes[next]) { next += 1 }
                if next < bytes.count && bytes[next] == 0x3A {
                    guard let key = try? JSONDecoder().decode(String.self, from: Data(bytes[start...index])),
                          let scope = scopes.indices.last, scopes[scope]?.insert(key).inserted == true else {
                        return false
                    }
                }
            default: break
            }
            index += 1
        }
        return scopes.isEmpty
    }
}

struct TemplatePNG {
    enum Failure: LocalizedError {
        case invalidPNG, invalidArea, invalidAspect, resizeFailed, encodeFailed

        var errorDescription: String? {
            switch self {
            case .invalidPNG: return "PNGを読み込めませんでした。"
            case .invalidArea: return "画像の内側で範囲を指定してください。"
            case .invalidAspect: return "選んだ範囲の縦横比が座標の基準と合いません。表示領域の端を選び直してください。"
            case .resizeFailed: return "表示領域の解像度を変換できませんでした。"
            case .encodeFailed: return "切り出した画像をPNGにできませんでした。"
            }
        }
    }

    let image: CGImage

    var size: CGSize { CGSize(width: image.width, height: image.height) }
    var bounds: TemplateRect { TemplateRect(x: 0, y: 0, width: image.width, height: image.height) }

    var calibratedCountViewport: TemplateRect? {
        if image.width == CountRegion.width && image.height == CountRegion.height { return bounds }
        guard [868, 1736].contains(image.width), image.height * 868 == image.width * 440 else { return nil }
        let scale = image.width / 868
        return TemplateRect(x: 98 * scale, y: 39 * scale, width: CountRegion.width * scale, height: CountRegion.height * scale)
    }

    static func read(_ url: URL) throws -> TemplatePNG {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              CGImageSourceGetType(source) as String? == UTType.png.identifier,
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
              CGImageSourceGetStatusAtIndex(source, 0) == .statusComplete else { throw Failure.invalidPNG }
        return TemplatePNG(image: image)
    }

    func normalized(to coordinates: TemplateCoordinates, viewport: TemplateRect) throws -> TemplatePNG {
        guard let dimensions = coordinates.dimensions else { return self }
        let cropped = try crop(viewport)
        // Project the complete mirror first. Cropping a rounded game area
        // before scaling shifts the digit boxes on small windows.
        let mirrorError = abs(viewport.width * 440 - viewport.height * 868)
        let retina = viewport.width.isMultiple(of: 2) && viewport.height.isMultiple(of: 2)
            && viewport.height >= 660 && mirrorError <= 1736
        let mirror = (330...1320).contains(viewport.height) && (mirrorError <= 868 || retina)
        if coordinates == .counts && mirror {
            let calibrated = try normalized(to: .mirror, viewport: viewport)
            guard let game = calibrated.calibratedCountViewport else { throw Failure.invalidArea }
            return TemplatePNG(image: try calibrated.crop(game))
        }
        let mismatch = abs(viewport.width * dimensions.height - viewport.height * dimensions.width)
        guard mismatch <= max(dimensions.width, dimensions.height) || (coordinates == .mirror && mirror) else { throw Failure.invalidAspect }
        if cropped.width == dimensions.width, cropped.height == dimensions.height {
            return TemplatePNG(image: cropped)
        }
        guard let colorSpace = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: nil, width: dimensions.width, height: dimensions.height,
                                      bitsPerComponent: 8, bytesPerRow: 0, space: colorSpace,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { throw Failure.resizeFailed }
        context.interpolationQuality = .high
        context.draw(cropped, in: CGRect(x: 0, y: 0, width: dimensions.width, height: dimensions.height))
        guard let output = context.makeImage() else { throw Failure.resizeFailed }
        return TemplatePNG(image: output)
    }

    func save(_ rect: TemplateRect, at url: URL) throws {
        let cropped = try crop(rect)
        guard let data = NSBitmapImageRep(cgImage: cropped).representation(using: .png, properties: [:]) else {
            throw Failure.encodeFailed
        }
        try data.write(to: url, options: .withoutOverwriting)
    }

    private func crop(_ rect: TemplateRect) throws -> CGImage {
        guard rect.fits(width: image.width, height: image.height),
              let cropped = image.cropping(to: rect.cgRect) else { throw Failure.invalidArea }
        return cropped
    }
}

struct TemplateEditor: View {
    @MainActor private static var window: NSWindow?

    @State private var input: (url: URL, png: TemplatePNG)?
    @State private var coordinates = TemplateCoordinates.source
    @State private var viewport: (rect: TemplateRect, png: TemplatePNG)?
    @State private var selection: TemplateRect?
    @GestureState private var dragSelection: TemplateRect?
    @State private var saved: (url: URL, yaml: String?)?
    @State private var error: String?
    @State private var countField = CountRegion.ap
    @State private var countDraft: [CountRegion: TemplateRect] = [:]
    @State private var countDirectory: URL?
    @State private var countBackup: URL?

    @MainActor
    static func open() {
        if window == nil {
            let editor = NSWindow(contentViewController: NSHostingController(rootView: TemplateEditor()))
            editor.title = "テンプレート画像の切り出し"
            editor.isReleasedWhenClosed = false
            editor.setContentSize(NSSize(width: 780, height: 590))
            editor.center()
            window = editor
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Button("PNGを開く…", action: choosePNG)
                if let input {
                    Text(input.url.lastPathComponent).lineLimit(1).truncationMode(.middle).help(input.url.path)
                }
                Spacer()
                Picker("座標の基準", selection: Binding(get: { coordinates }, set: changeCoordinates)) {
                    ForEach(TemplateCoordinates.allCases) { option in Text(option.rawValue).tag(option) }
                }
                .fixedSize()
                .disabled(input == nil)
            }
            if let input {
                let canvas = viewport?.png ?? input.png
                let chooseViewport = coordinates != .source && viewport == nil
                Text(instruction(choosingViewport: chooseViewport))
                canvasView(canvas)
                HStack {
                    Text("\(canvas.image.width)×\(canvas.image.height) px").foregroundStyle(.secondary)
                    if let selection {
                        Text("左・上・幅・高さ  \(selection.yaml)").textSelection(.enabled)
                    }
                    Spacer()
                    if chooseViewport {
                        Button("PNG全体を表示領域にする") { normalize(input.png.bounds) }
                        Button("選択範囲を表示領域にする") {
                            if let selection { normalize(selection) }
                        }.disabled(selection == nil)
                    } else {
                        if viewport != nil {
                            Button("表示領域を選び直す") {
                                viewport = nil
                                selection = nil
                                saved = nil
                                error = nil
                            }
                        }
                        if coordinates != .counts {
                            Button("切り出したPNGを保存…", action: saveCrop)
                                .disabled(selection == nil)
                        }
                    }
                }
                .monospacedDigit()
                if let viewport {
                    Text("元画像の表示領域  \(viewport.rect.yaml)").font(.caption).foregroundStyle(.secondary)
                }
                if coordinates == .counts && !chooseViewport {
                    countControls
                }
                if let saved {
                    Text("保存先  \(saved.url.path)").font(.caption).textSelection(.enabled)
                    if let yaml = saved.yaml {
                        HStack {
                            Text(yaml).font(.system(.body, design: .monospaced)).textSelection(.enabled)
                            Spacer()
                            Button("YAMLをコピー") {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(yaml, forType: .string)
                            }
                        }
                    }
                }
            } else {
                Text("ゲーム画面を保存したPNGを開いてください。").foregroundStyle(.secondary)
                Spacer()
            }
            if let error { Text(error).foregroundStyle(.red).textSelection(.enabled) }
        }
        .padding(18)
        .frame(minWidth: 700, minHeight: 470)
    }

    private func instruction(choosingViewport: Bool) -> String {
        if choosingViewport && coordinates == .counts {
            return "ミラー全体かゲーム領域を指定してください。余白があればドラッグで除きます。"
        }
        if choosingViewport { return "ゲームだけが写る表示領域をドラッグで指定してください。" }
        guard coordinates == .counts else { return "テンプレートにする範囲をドラッグで指定してください。" }
        switch countField {
        case .ap: return "現在APの数字を囲んでください。"
        case .blue, .gold: return "\(countField.title)は2行目の所持数だけを囲んでください。"
        case .bronze, .silver: return "\(countField.title)の所持数だけを囲んでください。"
        case .quartz: return "回復一覧の聖晶石の所持数だけを囲んでください。"
        }
    }

    private var countControls: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Picker("登録する数字", selection: $countField) {
                    ForEach(CountRegion.allCases) { field in Text(field.title).tag(field) }
                }.fixedSize()
                Button("選択範囲を下書きに追加") {
                    guard let selection else { return }
                    countDraft[countField] = selection
                    saved = nil
                    countBackup = nil
                    error = nil
                }
                .disabled(selection.map { !countField.accepts($0) } ?? true)
                Spacer()
                Button("登録内容を確認…", action: saveCounts).disabled(countDraft.isEmpty)
            }
            if let selection, !countField.accepts(selection) {
                Text("この数値の登録範囲から外れています。").font(.caption).foregroundStyle(.secondary)
            }
            if !countDraft.isEmpty {
                Menu("下書き \(countDraft.count) 件") {
                    ForEach(CountRegion.allCases.filter { countDraft[$0] != nil }) { field in
                        Button("\(field.title)を下書きから削除") { countDraft.removeValue(forKey: field) }
                    }
                }.fixedSize()
                Text(CountRegion.allCases.compactMap { field in
                    countDraft[field].map { "\(field.title) \($0.yaml)" }
                }.joined(separator: "　"))
                .font(.caption).textSelection(.enabled)
            }
            if let countBackup {
                Text("更新前の控え  \(countBackup.path)").font(.caption).textSelection(.enabled)
            }
        }
    }

    private func canvasView(_ canvas: TemplatePNG) -> some View {
        GeometryReader { geometry in
            let scale = min(geometry.size.width / canvas.size.width, geometry.size.height / canvas.size.height)
            let display = CGSize(width: canvas.size.width * scale, height: canvas.size.height * scale)
            ZStack(alignment: .topLeading) {
                Image(decorative: canvas.image, scale: 1)
                    .resizable()
                    .frame(width: display.width, height: display.height)
                if let selection = dragSelection ?? selection {
                    Rectangle()
                        .fill(Color.accentColor.opacity(0.22))
                        .overlay { Rectangle().strokeBorder(Color.accentColor, lineWidth: 2) }
                        .frame(width: CGFloat(selection.width) * scale, height: CGFloat(selection.height) * scale)
                        .offset(x: CGFloat(selection.x) * scale, y: CGFloat(selection.y) * scale)
                        .allowsHitTesting(false)
                }
            }
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 1)
                .updating($dragSelection) { drag, current, _ in
                    current = TemplateRect.dragged(from: drag.startLocation, to: drag.location,
                                                   display: display, pixels: canvas.size)
                }
                .onEnded { drag in
                    selection = TemplateRect.dragged(from: drag.startLocation, to: drag.location,
                                                     display: display, pixels: canvas.size)
                    saved = nil
                    error = nil
                })
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(.black.opacity(0.12))
    }

    @MainActor
    private func choosePNG() {
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.png]
        picker.directoryURL = input?.url.deletingLastPathComponent()
        guard picker.runModal() == .OK, let url = picker.url else { return }
        do {
            input = (url, try TemplatePNG.read(url))
            changeCoordinates(coordinates == .counts ? .counts : .source)
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func changeCoordinates(_ option: TemplateCoordinates) {
        coordinates = option
        viewport = nil
        selection = nil
        saved = nil
        error = nil
        if option == .counts, let rect = input?.png.calibratedCountViewport {
            normalize(rect)
        }
    }

    private func normalize(_ rect: TemplateRect) {
        guard let input else { return }
        do {
            viewport = (rect, try input.png.normalized(to: coordinates, viewport: rect))
            selection = nil
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    @MainActor
    private func saveCounts() {
        let picker = NSOpenPanel()
        picker.canChooseFiles = false
        picker.canChooseDirectories = true
        picker.canCreateDirectories = false
        picker.resolvesAliases = false
        picker.directoryURL = countDirectory ?? input?.url.deletingLastPathComponent()
        picker.message = "preview.json がある、この周回設定の手本ディレクトリを選んでください。"
        guard picker.runModal() == .OK, let folder = picker.url else { return }
        do {
            let registration = try CountRegistration(folder: folder)
            let edits = countDraft
            _ = try registration.makeData(edits)
            let confirm = NSAlert()
            confirm.messageText = registration.hasExistingFile ? "counts.json を更新しますか？" : "counts.json を作成しますか？"
            let changes = CountRegion.allCases.compactMap { field -> String? in
                guard let rect = edits[field] else { return nil }
                return "\(field.title)  \(registration.existing(field)) → \(rect.yaml)"
            }
            var detail = [folder.appendingPathComponent("counts.json").path, "数字はゲーム領域のピクセル座標です。"] + changes
            if registration.hasExistingFile { detail.append("更新前のファイルは同じフォルダに控えとして保存します。") }
            confirm.informativeText = detail.joined(separator: "\n")
            confirm.addButton(withTitle: "キャンセル")
            confirm.addButton(withTitle: registration.hasExistingFile ? "控えを残して更新" : "作成")
            guard confirm.runModal() == .alertSecondButtonReturn else { return }
            countBackup = try registration.save(edits)
            countDirectory = folder
            countDraft = [:]
            saved = (url: folder.appendingPathComponent("counts.json"), yaml: nil)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    @MainActor
    private func saveCrop() {
        guard let input, let selection else { return }
        let picker = NSSavePanel()
        picker.allowedContentTypes = [.png]
        picker.directoryURL = input.url.deletingLastPathComponent()
        picker.nameFieldStringValue = input.url.deletingPathExtension().lastPathComponent + "-crop.png"
        guard picker.runModal() == .OK, let url = picker.url else { return }
        do {
            try (viewport?.png ?? input.png).save(selection, at: url)
            let panelSize = selection.width >= 8 && selection.height >= 8
            saved = (url, coordinates != .battle && panelSize ? selection.panelYAML(filename: url.lastPathComponent) : nil)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}
