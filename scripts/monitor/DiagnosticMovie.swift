#if compiler(>=6.2)
import AppKit
import AVFoundation
import AVKit
import Darwin
import ImageIO
import SwiftUI
import UniformTypeIdentifiers

@available(macOS 26.0, *)
enum DiagnosticMovie {
    private struct Frame: Decodable {
        let png: String
        let points: [Int]
        let origin: [Int]
        let delayMs: UInt32
    }

    private enum Failure: LocalizedError {
        case session, manifest, frame(String), encode, output

        var errorDescription: String? {
            switch self {
            case .session: return "作業フォルダ内の非公開な診断セッションを選んでください。"
            case .manifest: return "完了済みの診断画像一覧を確認できませんでした。"
            case .frame(let name): return "\(name) を診断画像として読み込めませんでした。"
            case .encode: return "診断動画の作成に失敗しました。"
            case .output: return "診断動画を非公開の保存先に書き出せませんでした。"
            }
        }
    }

    private static let width = 1280
    private static let height = 720
    private static let frameRate: CMTimeScale = 10
    private static let frameBytes = 8 * 1024 * 1024
    private static let sessionBytes = 64 * 1024 * 1024

    static func directory(root: URL) -> URL {
        root.resolvingSymlinksInPath().appendingPathComponent(".local/diagnostics", isDirectory: true)
    }

    static func export(session: URL, root: URL) async throws -> URL {
        let fd = try openSession(session, root: root)
        defer { close(fd) }

        let frames = try loadManifest(fd)
        let scratch = FileManager.default.temporaryDirectory
            .appendingPathComponent("fgo-movie-" + UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: scratch) }
        let movie = scratch.appendingPathComponent("encoded.mp4")
        try await encode(frames, from: fd, to: movie)
        try Task.checkCancellation()

        let name = "diagnostic-" + UUID().uuidString + ".mp4"
        let stillOpen = try openSession(session, root: root)
        defer { close(stillOpen) }
        var original = stat(), current = stat()
        guard fstat(fd, &original) == 0, fstat(stillOpen, &current) == 0,
              original.st_dev == current.st_dev, original.st_ino == current.st_ino else { throw Failure.session }
        try publish(movie, into: fd, name: name)

        return directory(root: root).appendingPathComponent(session.lastPathComponent, isDirectory: true)
            .appendingPathComponent(name)
    }

    private static func openSession(_ session: URL, root: URL) throws -> Int32 {
        let name = session.lastPathComponent
        let suffix = name.utf8.dropFirst("capture-".utf8.count)
        guard session.isFileURL, name.hasPrefix("capture-"), (1...32).contains(suffix.count),
              suffix.allSatisfy({ (48...57).contains($0) || (65...90).contains($0) || (97...122).contains($0) }),
              session.deletingLastPathComponent().standardizedFileURL.path == directory(root: root).path else {
            throw Failure.session
        }
        let flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC
        let workspace = Darwin.open(root.resolvingSymlinksInPath().path, flags)
        guard workspace >= 0 else { throw Failure.session }
        defer { close(workspace) }
        let data = try openDirectory(parent: workspace, name: ".local", privateMode: false)
        defer { close(data) }
        let diagnostics = try openDirectory(parent: data, name: "diagnostics", privateMode: true)
        defer { close(diagnostics) }
        return try openDirectory(parent: diagnostics, name: name, privateMode: true)
    }

    private static func openDirectory(parent: Int32, name: String, privateMode: Bool) throws -> Int32 {
        let fd = Darwin.openat(parent, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
        guard fd >= 0 else { throw Failure.session }
        var info = stat()
        guard fstat(fd, &info) == 0, info.st_uid == geteuid(), !privateMode || info.st_mode & 0o077 == 0 else {
            close(fd)
            throw Failure.session
        }
        return fd
    }

    private static func readFile(_ name: String, from directory: Int32, limit: Int) throws -> Data {
        let failure: Failure = name == "frames.json" ? .manifest : .frame(name)
        let fd = Darwin.openat(directory, name, O_RDONLY | O_NONBLOCK | O_NOFOLLOW | O_CLOEXEC)
        guard fd >= 0 else { throw failure }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        var info = stat()
        guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG, info.st_uid == geteuid(),
              info.st_mode & 0o077 == 0, info.st_nlink == 1, info.st_size > 0, info.st_size <= limit,
              let bytes = try file.read(upToCount: limit + 1), bytes.count == Int(info.st_size) else { throw failure }
        return bytes
    }

    private static func loadManifest(_ fd: Int32) throws -> [Frame] {
        let bytes = try readFile("frames.json", from: fd, limit: 64 * 1024)
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        guard let entries = try? decoder.decode([Frame].self, from: bytes), (1...100).contains(entries.count),
              entries.first?.delayMs == 0 else { throw Failure.manifest }
        for (index, entry) in entries.enumerated() {
            let prefix = String(format: "%03d-", index + 1)
            guard ["battle.png", "cards.png", "loot.png"].contains(where: { prefix + $0 == entry.png }),
                  entry.origin == [0, 0], entry.points.count == 2, entry.points[0] > entry.points[1],
                  entry.points[1] > 0, entry.points[0] <= 16_384 else { throw Failure.manifest }
        }
        return entries
    }

    private static func image(_ data: Data, frame: Frame) throws -> CGImage {
        let uncached = [kCGImageSourceShouldCache: false] as CFDictionary
        guard let source = CGImageSourceCreateWithData(data as CFData, uncached),
              CGImageSourceGetCount(source) == 1, CGImageSourceGetType(source) as String? == UTType.png.identifier,
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, uncached) as? [CFString: Any],
              let w = properties[kCGImagePropertyPixelWidth] as? Int,
              let h = properties[kCGImagePropertyPixelHeight] as? Int,
              w > h, h > 0, w <= 4096, abs(w * frame.points[1] - h * frame.points[0]) <= w,
              let rendered = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                  kCGImageSourceCreateThumbnailFromImageAlways: true,
                  kCGImageSourceThumbnailMaxPixelSize: width
              ] as CFDictionary), CGImageSourceGetStatusAtIndex(source, 0) == .statusComplete else {
            throw Failure.frame(frame.png)
        }
        return rendered
    }

    private static func encode(_ frames: [Frame], from directory: Int32, to movie: URL) async throws {
        let writer = try AVAssetWriter(outputURL: movie, fileType: .mp4)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: width,
            AVVideoHeightKey: height,
            AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: 1_200_000]
        ])
        guard writer.canAdd(input) else { throw Failure.encode }
        let receiver = writer.inputPixelBufferReceiver(for: input, pixelBufferAttributes: nil)
        try writer.start()
        defer {
            if writer.status == .writing { writer.cancelWriting() }
        }
        writer.startSession(atSourceTime: .zero)

        var total = 0
        var index: Int64 = 0
        for (offset, frame) in frames.enumerated() {
            try Task.checkCancellation()
            let data = try readFile(frame.png, from: directory, limit: min(frameBytes, sessionBytes - total))
            total += data.count
            let rendered = try image(data, frame: frame)
            let pixels = try makeBuffer(rendered)
            // Recorded delays belong to the following image. Compress idle gaps.
            let ticks = offset + 1 == frames.count ? 6 : min(20, max(1, Int(frames[offset + 1].delayMs) / 100))
            for _ in 0..<ticks {
                try await receiver.append(pixels, with: CMTime(value: index, timescale: frameRate))
                index += 1
            }
        }
        writer.endSession(atSourceTime: CMTime(value: index, timescale: frameRate))
        receiver.finish()
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? Failure.encode }
    }

    private static func makeBuffer(_ image: CGImage) throws -> CVReadOnlyPixelBuffer {
        var optional: CVPixelBuffer?
        let status = CVPixelBufferCreate(kCFAllocatorDefault, width, height, kCVPixelFormatType_32BGRA,
                                         [kCVPixelBufferCGImageCompatibilityKey: true,
                                          kCVPixelBufferCGBitmapContextCompatibilityKey: true] as CFDictionary, &optional)
        guard status == kCVReturnSuccess, let pixels = optional,
              CVPixelBufferLockBaseAddress(pixels, []) == kCVReturnSuccess else { throw Failure.encode }
        let drew = draw(image, into: pixels)
        CVPixelBufferUnlockBaseAddress(pixels, [])
        guard drew else { throw Failure.encode }
        return CVReadOnlyPixelBuffer(unsafeBuffer: pixels)
    }

    private static func draw(_ image: CGImage, into pixels: CVPixelBuffer) -> Bool {
        guard let bytes = CVPixelBufferGetBaseAddress(pixels),
              let context = CGContext(data: bytes, width: width, height: height, bitsPerComponent: 8,
                                      bytesPerRow: CVPixelBufferGetBytesPerRow(pixels), space: CGColorSpaceCreateDeviceRGB(),
                                      bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue)
        else { return false }
        context.setFillColor(CGColor(gray: 0, alpha: 1))
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let scale = min(Double(width) / Double(image.width), Double(height) / Double(image.height))
        let w = Double(image.width) * scale, h = Double(image.height) * scale
        context.draw(image, in: CGRect(x: (Double(width) - w) / 2, y: (Double(height) - h) / 2, width: w, height: h))
        return true
    }

    private static func publish(_ movie: URL, into directory: Int32, name: String) throws {
        let source = try FileHandle(forReadingFrom: movie)
        defer { try? source.close() }
        let temporary = ".movie-partial-" + UUID().uuidString
        let fd = Darwin.openat(directory, temporary, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { throw Failure.output }
        defer { unlinkat(directory, temporary, 0) }
        let destination = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        var total = 0
        while let data = try source.read(upToCount: 256 * 1024), !data.isEmpty {
            try Task.checkCancellation()
            total += data.count
            guard total <= sessionBytes else { throw Failure.output }
            try destination.write(contentsOf: data)
        }
        try destination.close()
        guard total > 0, renameatx_np(directory, temporary, directory, name, UInt32(RENAME_EXCL)) == 0 else {
            throw Failure.output
        }
    }
}

@available(macOS 26.0, *)
struct DiagnosticMovieWindow: View {
    let root: URL
    @State private var session: URL?
    @State private var player: AVPlayer?
    @State private var message = ""
    @State private var task: Task<Void, Never>?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("診断画像から動画を作成").font(.headline)
            HStack {
                Button("診断セッションを選ぶ…", action: choose).disabled(task != nil)
                if let session {
                    Text(session.lastPathComponent).textSelection(.enabled)
                }
                Spacer()
                Button("動画を書き出す", action: export).disabled(session == nil || task != nil)
            }
            if task != nil {
                ProgressView().controlSize(.small)
            }
            if !message.isEmpty {
                Text(message).foregroundStyle(.secondary).textSelection(.enabled)
            }
            if let player {
                LocalMoviePlayer(player: player)
                    .aspectRatio(16 / 9, contentMode: .fit)
            } else {
                Spacer()
            }
        }
        .padding(20)
        .frame(minWidth: 620, minHeight: 440)
        .onDisappear { task?.cancel(); player?.pause() }
    }

    private func choose() {
        let chooser = NSOpenPanel()
        chooser.directoryURL = DiagnosticMovie.directory(root: root)
        chooser.prompt = "選択"
        chooser.canChooseDirectories = true
        chooser.canChooseFiles = false
        guard chooser.runModal() == .OK, let url = chooser.url else { return }
        player?.pause()
        player = nil
        session = url
        message = ""
    }

    private func export() {
        guard let session, task == nil else { return }
        player?.pause()
        player = nil
        message = "非公開の診断動画を作成中"
        task = Task.detached {
            do {
                let movie = try await DiagnosticMovie.export(session: session, root: root)
                await MainActor.run {
                    if !Task.isCancelled {
                        let local = AVPlayer(url: movie)
                        local.allowsExternalPlayback = false
                        player = local
                        message = "診断セッションに保存しました  " + movie.lastPathComponent
                    }
                    task = nil
                }
            } catch {
                await MainActor.run {
                    if !Task.isCancelled {
                        message = error.localizedDescription
                    }
                    task = nil
                }
            }
        }
    }

    static func open(root: URL) {
        let window = NSWindow(contentViewController: NSHostingController(rootView: DiagnosticMovieWindow(root: root)))
        window.isReleasedWhenClosed = true
        window.title = "診断動画"
        window.setContentSize(NSSize(width: 680, height: 460))
        window.center()
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
    }

    private struct LocalMoviePlayer: NSViewRepresentable {
        let player: AVPlayer

        func makeNSView(context: Context) -> AVPlayerView {
            let view = AVPlayerView()
            view.controlsStyle = .inline
            view.showsSharingServiceButton = false
            view.allowsPictureInPicturePlayback = false
            view.player = player
            return view
        }

        func updateNSView(_ view: AVPlayerView, context: Context) {
            view.player = player
        }
    }
}
#endif
