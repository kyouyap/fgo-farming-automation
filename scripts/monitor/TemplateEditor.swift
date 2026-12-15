import AppKit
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

    var id: Self { self }

    var dimensions: (width: Int, height: Int)? {
        switch self {
        case .source: return nil
        case .mirror: return (868, 440)
        case .battle: return (1920, 1080)
        }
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
        let mismatch = abs(viewport.width * dimensions.height - viewport.height * dimensions.width)
        guard mismatch <= max(dimensions.width, dimensions.height) else { throw Failure.invalidAspect }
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
                Text(chooseViewport ? "ゲームだけが写る表示領域をドラッグで指定してください。" : "テンプレートにする範囲をドラッグで指定してください。")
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
                            Button("表示領域を選び直す") { changeCoordinates(coordinates) }
                        }
                        Button("切り出したPNGを保存…", action: saveCrop)
                            .disabled(selection == nil)
                    }
                }
                .monospacedDigit()
                if let viewport {
                    Text("元画像の表示領域  \(viewport.rect.yaml)").font(.caption).foregroundStyle(.secondary)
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
            changeCoordinates(.source)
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
