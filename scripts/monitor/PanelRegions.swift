import AppKit
import CryptoKit
import ImageIO
import SwiftUI
import UniformTypeIdentifiers

struct PanelRegionReport: Decodable {
    enum Status: String, Decodable {
        case matched, missing, conflict, unchecked

        var title: String {
            switch self {
            case .matched: return "一致"
            case .missing: return "未検出"
            case .conflict: return "競合"
            case .unchecked: return "未判定"
            }
        }

        var reason: String {
            switch self {
            case .matched: return "登録した目印または項目を確認できました。"
            case .missing: return "登録した目印または項目を確認できませんでした。"
            case .conflict: return "操作を妨げる表示、または区別できない候補が見つかりました。"
            case .unchecked: return "この範囲は一致・不一致の判定対象になりませんでした。"
            }
        }

        var color: Color {
            switch self {
            case .matched: return .green
            case .missing: return .orange
            case .conflict: return .red
            case .unchecked: return .gray
            }
        }
    }

    struct Region: Decodable {
        let label: String
        let rect: [Int]
        let status: Status

        var pixels: CGRect {
            CGRect(x: rect[0], y: rect[1], width: rect[2], height: rect[3])
        }
    }

    struct Panel: Decodable {
        let screen: String
        let regions: [Region]
    }

    let sha256: String
    let size: [Int]
    let panels: [Panel]

    static func fit(image: CGSize, in available: CGSize) -> CGRect {
        let scale = min(available.width / image.width, available.height / image.height)
        let width = image.width * scale
        let height = image.height * scale
        return CGRect(x: (available.width - width) / 2, y: (available.height - height) / 2,
                      width: width, height: height)
    }

    func position(_ region: Region, in fitted: CGRect) -> CGRect {
        let scale = fitted.width / CGFloat(size[0])
        let pixels = region.pixels
        return CGRect(x: fitted.minX + pixels.minX * scale, y: fitted.minY + pixels.minY * scale,
                      width: pixels.width * scale, height: pixels.height * scale)
    }
}

struct PanelRegionPreview {
    enum Failure: String, LocalizedError {
        case image = "保存PNGを読み取れません。"
        case changedImage = "照合結果と保存PNGが一致しません。画像を選び直してください。"
        case tool = "範囲を照合できません。判別ツールと操作YAMLの手本を確認してください。"
        case response = "照合範囲または画像の寸法が不正です。"

        var errorDescription: String? { rawValue }
    }

    let image: CGImage
    let report: PanelRegionReport

    static func read(root: URL, png: URL, task: URL) throws -> Self {
        guard let original = try? Data(contentsOf: png),
              let source = CGImageSourceCreateWithData(original as CFData, nil),
              CGImageSourceGetType(source) as String? == UTType.png.identifier,
              CGImageSourceGetCount(source) == 1,
              let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else { throw Failure.image }
        let digest = SHA256.hash(data: original).map { String(format: "%02x", $0) }.joined()

        let process = Process()
        let output = Pipe()
        process.currentDirectoryURL = root
        process.executableURL = root.appendingPathComponent("target/debug/detect-mode")
        process.arguments = [png.path, "--panel", task.path, "--debug-regions"]
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = output
        let reply: Data
        do {
            try process.run()
            reply = try output.fileHandleForReading.readToEnd() ?? Data()
            process.waitUntilExit()
        } catch {
            throw Failure.tool
        }
        guard process.terminationStatus == 0 else { throw Failure.tool }
        guard let report = try? JSONDecoder().decode(PanelRegionReport.self, from: reply) else { throw Failure.response }
        guard report.sha256 == digest, (try? Data(contentsOf: png)) == original else {
            throw Failure.changedImage
        }
        let width = image.width
        let height = image.height
        guard report.size == [width, height], !report.panels.isEmpty,
              report.panels.allSatisfy({ panel in
                  !panel.screen.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                      && panel.regions.allSatisfy { region in
                          let r = region.rect
                          return !region.label.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                              && r.count == 4 && r[0] >= 0 && r[1] >= 0
                              && (1...width).contains(r[2]) && (1...height).contains(r[3])
                              && r[0] <= width - r[2] && r[1] <= height - r[3]
                      }
              }) else { throw Failure.response }
        return Self(image: image, report: report)
    }
}

@MainActor
final class PanelRegionsSession: ObservableObject {
    enum Phase {
        case idle
        case loading(UUID)
        case ready(UUID, PanelRegionPreview)
        case failed(String)
    }

    @Published private(set) var phase = Phase.idle
    @Published private(set) var image: URL?
    @Published private(set) var task: URL?
    private let root: URL

    init(root: URL) { self.root = root }

    var canRead: Bool {
        if case .loading = phase { return false }
        return image != nil && task != nil
    }

    func chooseImage(_ file: URL) {
        image = file.resolvingSymlinksInPath()
        phase = .idle
    }

    func chooseTask(_ file: URL) {
        task = file.resolvingSymlinksInPath()
        phase = .idle
    }

    func reset() {
        phase = .idle
    }

    func read() {
        guard canRead, let image, let task else { return }
        let id = UUID()
        let root = self.root
        phase = .loading(id)
        Task { [weak self] in
            let result = await Task.detached(priority: .userInitiated) {
                Result { try PanelRegionPreview.read(root: root, png: image, task: task) }
            }.value
            guard let self, case .loading(let current) = phase, current == id else { return }
            switch result {
            case .success(let preview): phase = .ready(id, preview)
            case .failure(let error): phase = .failed(error.localizedDescription)
            }
        }
    }
}

struct PanelRegions: View {
    @MainActor private static var window: NSWindow?
    @StateObject private var session: PanelRegionsSession
    @State private var pickingPNG = false
    @State private var pickingTask = false

    @MainActor
    static func open(root: URL) {
        if window == nil {
            let session = PanelRegionsSession(root: root)
            let view = PanelRegions(session: session)
                .onReceive(NotificationCenter.default.publisher(for: NSWindow.willCloseNotification)) { note in
                    if note.object as? NSWindow === window {
                        session.reset()
                        window = nil
                    }
                }
            let opened = NSWindow(contentViewController: NSHostingController(rootView: view))
            opened.title = "操作パネルの認識範囲"
            opened.isReleasedWhenClosed = false
            opened.setContentSize(NSSize(width: 960, height: 660))
            opened.center()
            window = opened
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            LabeledContent("保存PNG") {
                Text(session.image?.lastPathComponent ?? "未選択").lineLimit(1)
                Button("画像を選ぶ…") { pickingPNG = true }
                    .fileImporter(isPresented: $pickingPNG, allowedContentTypes: [.png]) { result in
                        if case .success(let url) = result { session.chooseImage(url) }
                    }
            }
            LabeledContent("操作YAML") {
                Text(session.task?.lastPathComponent ?? "未選択").lineLimit(1)
                Button("YAMLを選ぶ…") { pickingTask = true }
                    .fileImporter(isPresented: $pickingTask, allowedContentTypes: [.yaml]) { result in
                        if case .success(let url) = result { session.chooseTask(url) }
                    }
            }
            HStack {
                Button("認識範囲を表示", action: session.read)
                    .buttonStyle(.borderedProminent)
                    .disabled(!session.canRead)
                Text("保存画像の診断用です。実行前の確認と承認は「周回外の操作…」で行います。")
                    .foregroundStyle(.secondary)
            }
            Divider()
            switch session.phase {
            case .idle:
                Text("調べる保存PNGと、その画面を登録した操作YAMLを選んでください。")
                    .foregroundStyle(.secondary)
            case .loading:
                ProgressView("保存画像を照合中").controlSize(.small)
            case .ready(let id, let preview):
                PanelRegionOverlay(preview: preview).id(id)
            case .failed(let message):
                Text(message).foregroundStyle(.red).textSelection(.enabled)
            }
            Spacer(minLength: 0)
        }
        .padding()
        .frame(minWidth: 730, minHeight: 470, alignment: .topLeading)
    }
}

private struct PanelRegionOverlay: View {
    let preview: PanelRegionPreview
    @State private var panelIndex = 0
    @State private var selectedRegion: Int?

    private var panels: [PanelRegionReport.Panel] { preview.report.panels }
    private var regions: [PanelRegionReport.Region] { panels[panelIndex].regions }

    var body: some View {
        VStack(alignment: .leading) {
            Picker("登録画面", selection: Binding(get: { panelIndex }, set: {
                selectedRegion = nil
                panelIndex = $0
            })) {
                ForEach(panels.indices, id: \.self) { index in
                    Text("\(index + 1) · \(panels[index].screen)").tag(index)
                }
            }
            HSplitView {
                GeometryReader { geometry in
                    let image = preview.image
                    let fitted = PanelRegionReport.fit(
                        image: CGSize(width: image.width, height: image.height), in: geometry.size)
                    Image(decorative: image, scale: 1).resizable()
                        .frame(width: fitted.width, height: fitted.height)
                        .position(x: fitted.midX, y: fitted.midY)
                    Canvas { context, _ in
                        let indices = regions.indices.filter { $0 != selectedRegion }
                            + regions.indices.filter { $0 == selectedRegion }
                        for index in indices {
                            let region = regions[index]
                            let box = preview.report.position(region, in: fitted)
                            let selected = selectedRegion == index
                            context.stroke(Path(box), with: .color(region.status.color),
                                           lineWidth: selected ? 3 : 1.5)
                            let title = selected ? "\(index + 1) \(region.label)" : "\(index + 1)"
                            let label = context.resolve(Text(title).font(.caption2.bold()).foregroundColor(.white))
                            let size = label.measure(in: fitted.size)
                            let x = max(fitted.minX, min(box.minX, fitted.maxX - size.width - 6))
                            let y = max(fitted.minY, min(box.minY, fitted.maxY - size.height - 4))
                            let background = CGRect(x: x, y: y, width: size.width + 6, height: size.height + 4)
                            context.fill(Path(background), with: .color(.black.opacity(0.85)))
                            context.draw(label, at: CGPoint(x: background.midX, y: background.midY))
                        }
                    }
                    .accessibilityHidden(true)
                }
                .frame(minWidth: 320)
                List(selection: $selectedRegion) {
                    ForEach(regions.indices, id: \.self) { index in
                        let region = regions[index]
                        VStack(alignment: .leading, spacing: 3) {
                            Text("\(index + 1)  \(region.label)")
                            Text(region.status.title).bold()
                            Text(region.status.reason).foregroundStyle(.secondary)
                        }
                        .font(.caption)
                        .tag(index)
                    }
                }
                .frame(minWidth: 250)
            }
        }
    }
}
