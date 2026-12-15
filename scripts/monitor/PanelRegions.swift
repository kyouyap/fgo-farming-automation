import AppKit
import CryptoKit
import Darwin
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

    let sha256: String?
    let live: Bool
    let taskSHA256: String
    let size: [Int]
    let panels: [Panel]

    enum CodingKeys: String, CodingKey {
        case sha256, live, size, panels
        case taskSHA256 = "task_sha256"
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        live = try values.decodeIfPresent(Bool.self, forKey: .live) ?? false
        if live {
            guard !values.contains(.sha256) else {
                throw DecodingError.dataCorruptedError(forKey: .sha256, in: values,
                                                       debugDescription: "Unexpected image digest in live report")
            }
            sha256 = nil
        } else {
            sha256 = try values.decode(String.self, forKey: .sha256)
        }
        taskSHA256 = try values.decode(String.self, forKey: .taskSHA256)
        size = try values.decode([Int].self, forKey: .size)
        panels = try values.decode([Panel].self, forKey: .panels)
    }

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
    fileprivate enum Source {
        case saved(URL), live

        func arguments(task: URL) -> [String] {
            switch self {
            case .saved(let png): return [png.path, "--panel", task.path, "--debug-regions"]
            case .live: return ["--live-regions", "--panel", task.path]
            }
        }
    }

    enum Failure: String, LocalizedError {
        case image = "保存PNGを読み取れません。"
        case changedImage = "照合結果と保存PNGが一致しません。画像を選び直してください。"
        case task = "操作YAMLを読み取れません。"
        case changedTask = "照合結果と操作YAMLが一致しません。設定を選び直してください。"
        case timeout = "認識範囲の照合が時間内に終わりませんでした。"
        case tool = "範囲を照合できません。判別ツールと操作YAMLの手本を確認してください。"
        case response = "照合範囲または画像の寸法が不正です。"

        var errorDescription: String? { rawValue }
    }

    let image: CGImage
    let report: PanelRegionReport

    static func read(root: URL, png: URL, task: URL) throws -> Self {
        try read(root: root, png: png, task: task, timeout: .seconds(20))
    }

    fileprivate static func read(root: URL, png: URL, task: URL, timeout: Duration) throws -> Self {
        let reader = helper(timeout: timeout)
        let original = try reader.file(png, failure: Failure.image)
        guard let source = CGImageSourceCreateWithData(original as CFData, nil),
              CGImageSourceGetType(source) as String? == UTType.png.identifier,
              CGImageSourceGetCount(source) == 1,
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = properties[kCGImagePropertyPixelWidth] as? Int,
              let height = properties[kCGImagePropertyPixelHeight] as? Int,
              width > 0 && height > 0 else { throw Failure.image }

        let report = try checkedReport(root: root, source: .saved(png), task: task, reader: reader)
        guard !report.live, report.size == [width, height] else { throw Failure.response }
        guard report.sha256 == digest(original),
              try reader.file(png, failure: Failure.changedImage) == original else {
            throw Failure.changedImage
        }
        guard let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
              image.width == width && image.height == height else { throw Failure.image }
        try reader.check()
        return Self(image: image, report: report)
    }

    static func readLive(root: URL, task: URL) throws -> PanelRegionReport {
        try readLive(root: root, task: task, timeout: .seconds(20))
    }

    fileprivate static func readLive(root: URL, task: URL, timeout: Duration) throws -> PanelRegionReport {
        let reader = helper(timeout: timeout)
        let report = try checkedReport(root: root, source: .live, task: task, reader: reader)
        guard report.live else { throw Failure.response }
        return report
    }

    private static func digest(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    private static func helper(timeout: Duration) -> MonitorReadHelper {
        MonitorReadHelper(timeout: timeout, timeoutError: Failure.timeout, toolError: Failure.tool)
    }

    private static func checkedReport(root: URL, source: Source, task: URL,
                                      reader: MonitorReadHelper) throws -> PanelRegionReport {
        let yaml = try reader.file(task, failure: Failure.task)
        let reply = try reader.run(root: root, helper: "detect-mode", arguments: source.arguments(task: task))
        guard let report = try? JSONDecoder().decode(PanelRegionReport.self, from: reply),
              report.size.count == 2 else { throw Failure.response }
        guard report.taskSHA256 == digest(yaml),
              try reader.file(task, failure: Failure.changedTask) == yaml else {
            throw Failure.changedTask
        }
        let width = report.size[0]
        let height = report.size[1]
        if report.live {
            guard (320...4096).contains(width), (180...2304).contains(height) else {
                throw Failure.response
            }
        }
        guard width > 0, height > 0, !report.panels.isEmpty,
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
        try reader.check()
        return report
    }
}

struct MonitorReadHelper {
    private let deadline: ContinuousClock.Instant
    private let timeoutError: Error
    private let toolError: Error

    init(timeout: Duration, timeoutError: Error, toolError: Error) {
        deadline = ContinuousClock.now + timeout
        self.timeoutError = timeoutError
        self.toolError = toolError
    }

    func check() throws {
        try Task.checkCancellation()
        guard ContinuousClock.now < deadline else { throw timeoutError }
    }

    func file(_ url: URL, failure: Error, limit: Int = .max) throws -> Data {
        try check()
        let fd = Darwin.open(url.path, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW)
        guard fd >= 0 else { throw failure }
        defer { Darwin.close(fd) }
        var info = stat()
        guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG,
              info.st_size <= limit else { throw failure }
        var bytes = Data()
        var buffer = [UInt8](repeating: 0, count: 64 * 1024)
        while true {
            try check()
            let count = Darwin.read(fd, &buffer, buffer.count)
            if count == 0 { return bytes }
            if count < 0 {
                if errno == EINTR { continue }
                throw failure
            }
            guard count <= limit - bytes.count else { throw failure }
            bytes.append(contentsOf: buffer.prefix(count))
        }
    }

    func run(root: URL, helper: String, arguments: [String], limit: Int = .max) throws -> Data {
        var pipeFDs: [Int32] = [-1, -1]
        guard pipe(&pipeFDs) == 0 else { throw toolError }
        let reader = pipeFDs[0]
        let writer = pipeFDs[1]
        defer {
            Darwin.close(reader)
            if pipeFDs[1] >= 0 { Darwin.close(writer) }
        }
        guard reader > STDERR_FILENO, writer > STDERR_FILENO,
              fcntl(reader, F_SETFD, FD_CLOEXEC) == 0,
              fcntl(writer, F_SETFD, FD_CLOEXEC) == 0,
              fcntl(reader, F_SETFL, O_NONBLOCK) == 0 else { throw toolError }

        var actions: posix_spawn_file_actions_t?
        var attributes: posix_spawnattr_t?
        guard posix_spawn_file_actions_init(&actions) == 0 else { throw toolError }
        defer { posix_spawn_file_actions_destroy(&actions) }
        guard posix_spawnattr_init(&attributes) == 0 else { throw toolError }
        defer { posix_spawnattr_destroy(&attributes) }
        #if compiler(>=6.2)
        let directory: Int32
        if #available(macOS 26, *) {
            directory = posix_spawn_file_actions_addchdir(&actions, root.path)
        } else {
            directory = posix_spawn_file_actions_addchdir_np(&actions, root.path)
        }
        #else
        let directory = posix_spawn_file_actions_addchdir_np(&actions, root.path)
        #endif
        guard directory == 0,
              posix_spawnattr_setflags(&attributes, Int16(POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_CLOEXEC_DEFAULT)) == 0,
              posix_spawnattr_setpgroup(&attributes, 0) == 0,
              posix_spawn_file_actions_addopen(&actions, STDIN_FILENO, "/dev/null", O_RDONLY, 0) == 0,
              posix_spawn_file_actions_addopen(&actions, STDERR_FILENO, "/dev/null", O_WRONLY, 0) == 0,
              posix_spawn_file_actions_adddup2(&actions, writer, STDOUT_FILENO) == 0 else { throw toolError }

        let executable = root.appendingPathComponent("target/debug/\(helper)").path
        let args = ([executable] + arguments).map { strdup($0) }
        let environment = ProcessInfo.processInfo.environment.map { strdup("\($0.key)=\($0.value)") }
        defer {
            args.forEach { free($0) }
            environment.forEach { free($0) }
        }
        guard args.allSatisfy({ $0 != nil }), environment.allSatisfy({ $0 != nil }) else { throw toolError }
        try check()
        var argv = args + [nil]
        var envp = environment + [nil]
        var pid: pid_t = 0
        guard posix_spawn(&pid, executable, &actions, &attributes, &argv, &envp) == 0 else {
            throw toolError
        }
        Darwin.close(writer)
        pipeFDs[1] = -1
        var reaped = false
        defer {
            if !reaped {
                // Only this diagnostic and its subprocesses share the group.
                kill(-pid, SIGKILL)
                while waitpid(pid, nil, 0) < 0 && errno == EINTR {}
            }
        }

        var output = Data()
        var buffer = [UInt8](repeating: 0, count: 64 * 1024)
        var status: Int32 = 0
        var eof = false
        while true {
            try check()
            if eof {
                let result = waitpid(pid, &status, WNOHANG)
                if result == pid {
                    reaped = true
                    guard status == 0 else { throw toolError }
                    return output
                }
                if result < 0 && errno != EINTR {
                    reaped = errno == ECHILD
                    throw toolError
                }
                Darwin.usleep(20_000)
                continue
            }
            var event = pollfd(fd: reader, events: Int16(POLLIN), revents: 0)
            let ready = poll(&event, 1, 20)
            if ready == 0 || (ready < 0 && errno == EINTR) { continue }
            guard ready > 0 else { throw toolError }
            let count = Darwin.read(reader, &buffer, buffer.count)
            if count < 0 {
                if errno == EINTR || errno == EAGAIN { continue }
                throw toolError
            }
            eof = count == 0
            guard count <= limit - output.count else { throw toolError }
            output.append(contentsOf: buffer.prefix(count))
        }
    }
}

@MainActor
final class PanelRegionsSession: ObservableObject {
    enum Phase {
        case idle
        case loading(UUID)
        case ready(UUID, PanelRegionPreview)
        case liveReady(UUID, PanelRegionReport)
        case failed(String)
    }

    @Published private(set) var phase = Phase.idle
    @Published private(set) var image: URL?
    @Published private(set) var task: URL?
    private let root: URL
    private let timeout: Duration
    private var worker: Task<Phase, Never>?

    init(root: URL, timeout: Duration = .seconds(20)) {
        self.root = root
        self.timeout = timeout
    }

    var canRead: Bool { image != nil && canReadLive }

    var canReadLive: Bool {
        if case .loading = phase { return false }
        return task != nil
    }

    func chooseImage(_ file: URL) {
        reset()
        image = file.resolvingSymlinksInPath()
    }

    func chooseTask(_ file: URL) {
        reset()
        task = file.resolvingSymlinksInPath()
    }

    func reset() {
        worker?.cancel()
        worker = nil
        phase = .idle
    }

    func read() {
        guard let image else { return }
        load(.saved(image))
    }

    func readLive() {
        load(.live)
    }

    private func load(_ source: PanelRegionPreview.Source) {
        guard canReadLive, let task else { return }
        let id = UUID()
        let worker = Task.detached(priority: .userInitiated) { [root, timeout] in
            do {
                switch source {
                case .saved(let png):
                    return Phase.ready(id, try PanelRegionPreview.read(root: root, png: png, task: task, timeout: timeout))
                case .live:
                    return Phase.liveReady(id, try PanelRegionPreview.readLive(root: root, task: task, timeout: timeout))
                }
            } catch {
                return Phase.failed(error.localizedDescription)
            }
        }
        self.worker = worker
        phase = .loading(id)
        Task { [weak self] in
            let result = await worker.value
            guard let self, case .loading(let current) = phase, current == id else { return }
            self.worker = nil
            phase = result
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
                Button("保存PNGの認識範囲を表示", action: session.read)
                    .buttonStyle(.borderedProminent)
                    .disabled(!session.canRead)
                Button("ライブの認識範囲を読む", action: session.readLive)
                    .disabled(!session.canReadLive)
            }
            Text("ライブではミラーリング画面を一度の診断に使い、画像を表示・保存せず、枠と判定だけを表示します。実行前の確認と承認は「周回外の操作…」で行います。")
                .foregroundStyle(.secondary)
            Divider()
            switch session.phase {
            case .idle:
                Text("操作YAMLを選び、保存PNGまたは現在のミラーリング画面を照合してください。")
                    .foregroundStyle(.secondary)
            case .loading:
                ProgressView("認識範囲を照合中").controlSize(.small)
            case .ready(let id, let preview):
                PanelRegionOverlay(report: preview.report, image: preview.image).id(id)
            case .liveReady(let id, let report):
                PanelRegionOverlay(report: report, image: nil).id(id)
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
    let report: PanelRegionReport
    let image: CGImage?
    @State private var panelIndex = 0
    @State private var selectedRegion: Int?

    private var panels: [PanelRegionReport.Panel] { report.panels }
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
                    let fitted = PanelRegionReport.fit(
                        image: CGSize(width: report.size[0], height: report.size[1]), in: geometry.size)
                    Group {
                        if let image {
                            Image(decorative: image, scale: 1).resizable()
                        } else {
                            Rectangle().fill(.quaternary)
                                .overlay(alignment: .bottomLeading) {
                                    Text("ライブ照合図").font(.caption).padding(6)
                                }
                        }
                    }
                    .frame(width: fitted.width, height: fitted.height)
                    .position(x: fitted.midX, y: fitted.midY)
                    Canvas { context, _ in
                        let indices = regions.indices.filter { $0 != selectedRegion }
                            + regions.indices.filter { $0 == selectedRegion }
                        for index in indices {
                            let region = regions[index]
                            let box = report.position(region, in: fitted)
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
