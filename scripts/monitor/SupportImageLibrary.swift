import Combine
import CoreGraphics
import CryptoKit
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Reads support crops through `support-crops` and registers them with the
/// run-time matching rule. The Rust helper decides names, matching and
/// storage; this file only runs it and turns its answers into fixed text.
enum SupportImageLibrary {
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
    }

    private struct Preview: Decodable {
        let server: RegistrationServer
        let rows: [[Match]]
        let sha256: String?
    }

    /// `support.images` key, file prefix and label of each crop.
    private static let kinds = [
        ("portrait", "portrait", "顔"), ("player", "player", "名前"), ("normal_ce", "ce", "通常礼装"),
        ("grand_ce1", "grand-1", "冠位礼装 1"), ("grand_ce2", "grand-2", "冠位礼装 2"), ("grand_ce3", "grand-3", "冠位礼装 3"),
    ]

    struct Crop: Identifiable {
        let server: String
        let id: String
        let kind: String
        let label: String
        let registration: String
        let image: CGImage
        let normalizedPNG: Data?

        /// The `support.images` key, which `support-crops --register` takes.
        var field: String? {
            SupportImageLibrary.kinds.first { $0.1 == kind }?.0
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

        /// A refused library image explains a failed read from either source;
        /// otherwise the screen and settings text below.
        static func error(from tail: Data, source: Source) -> any Error {
            if let library = RegistrationFailure.library(tail) { return library }
            return from(tail, source: source)
        }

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
        private var failure: any Error = ReadFailure.unknown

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
                let diagnostic = SupportImageLibrary.diagnosticTail(self.errors.fileHandleForReading)
                let failure = ReadFailure.error(from: diagnostic, source: self.source)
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
            do { return try SupportImageLibrary.decode(json, source: source) }
            catch { throw ReadFailure.invalidResponse }
        }
    }

    /// The last 8 KiB of a helper's diagnostics. Rust writes its error at
    /// exit, after the bridge's diagnostic output.
    private static func diagnosticTail(_ file: FileHandle) -> Data {
        defer { try? file.close() }
        let limit = 8 * 1024
        var tail = Data()
        while let chunk = try? file.read(upToCount: 4096), !chunk.isEmpty {
            tail.append(chunk)
            if tail.count > limit { tail.removeFirst(tail.count - limit) }
        }
        return tail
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
        var result = [Crop]()
        for (index, row) in preview.rows.enumerated() {
            for match in row {
                let box = match.rect
                guard let (_, kind, label) = kinds.first(where: { $0.0 == match.kind }), box.count == 4,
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

    // MARK: Registration

    /// The JSON line `support-crops --register` prints. Paths are relative
    /// to the project root.
    struct Registration: Decodable {
        enum Status: String, Decodable { case saved, alreadyRegistered = "already_registered" }
        let status: Status
        let kind: String
        let group: String
        let server: String
        let format: Int
        let directory: String
        let file: String?
    }

    /// Fixed text for each refusal. Diagnostics may carry library paths, so
    /// only these texts (and the other registration name) are shown.
    enum RegistrationFailure: String, LocalizedError {
        case otherName = "この画像は別の登録名と一致するため保存しませんでした。"
        case ambiguous = "この画像は複数の登録名と一致するため保存しませんでした。登録画像を整理してから保存してください。"
        case invalidName = "登録名を確認してください。空の名前、先頭の「.」、/ \\ : と制御文字は使えません。"
        case size = "この候補は登録画像の寸法と異なるため保存できません。画面の表示形式を確認してください。"
        case libraryImage = "登録済みの画像に寸法の異なるものがあるため、照合できません。登録画像を確認してください。"
        case texture = "この候補には照合に十分な模様がありません（空の枠など）。別の候補を選んでください。"
        case realDirectory = "登録先がシンボリックリンクなど実フォルダ以外になっているため保存できません。"
        case otherServer = "登録画像に別のサーバー用の画像があるため、照合できません。登録画像を確認してください。"
        case format = "登録画像に未対応の登録形式の版の画像があるため、照合できません。モニターを更新してください。"
        case kind = "登録画像に種類とファイル名が食い違う画像があるため、照合できません。登録画像を確認してください。"
        case tags = "登録画像に付帯情報が不完全な画像があるため、照合できません。登録画像を確認してください。"
        case busy = "別の画像登録が進行中です。しばらくしてから保存し直してください。"
        case launch = "サポート画像の登録ツールを起動できません。モニターのビルドを確認してください。"
        case invalidResponse = "登録結果を確認できませんでした。モニターのビルドを確認してください。"
        case unknown = "サポート画像を保存できませんでした。登録名と登録先を確認してください。"

        var errorDescription: String? { rawValue }

        static func from(_ tail: Data) -> Self {
            let message = String(decoding: tail, as: UTF8.self)
            func has(_ fragment: String) -> Bool { message.contains(fragment) }
            if has("と一致するため保存できません") && has("別の登録名「") { return .otherName }
            if has("複数の登録名と一致するため保存できません") { return .ambiguous }
            if has("登録名が不正です") { return .invalidName }
            if let library = library(tail) { return library }
            if has("登録画像の寸法が異なります") || has("登録画像が大きすぎます") { return .size }
            if has("登録画像に十分な画像の特徴がありません") { return .texture }
            if has("登録先は実ディレクトリが必要です") { return .realDirectory }
            if has("別の画像登録が進行中です") { return .busy }
            return .unknown
        }

        /// Library images `read_library` refuses, which stop reads and saves alike.
        static func library(_ tail: Data) -> Self? {
            let message = String(decoding: tail, as: UTF8.self)
            func has(_ fragment: String) -> Bool { message.contains(fragment) }
            if has("登録画像のサーバーが保存先と異なります") { return .otherServer }
            if has("登録画像の版") && has("は未対応です") { return .format }
            if has("登録画像の種類がファイル名と異なります") { return .kind }
            if has("登録画像の付帯情報が不完全です") { return .tags }
            if has("登録画像の寸法が異なります") && has("登録画像の読み込み") { return .libraryImage }
            return nil
        }
    }

    struct RegistrationError: LocalizedError {
        let failure: RegistrationFailure
        let message: String

        init(_ failure: RegistrationFailure) {
            self.failure = failure
            message = failure.rawValue
        }

        init(diagnostic tail: Data) {
            failure = .from(tail)
            if failure == .otherName, let name = Self.otherName(in: tail) {
                message = "この画像は別の登録名「\(name)」と一致するため保存しませんでした。同じ対象なら登録名を「\(name)」にしてください。"
            } else {
                message = failure.rawValue
            }
        }

        var errorDescription: String? { message }

        /// The registration name Rust quoted, when it is one plain name.
        private static func otherName(in tail: Data) -> String? {
            let text = String(decoding: tail, as: UTF8.self)
            guard let start = text.range(of: "別の登録名「", options: .backwards),
                  let end = text.range(of: "」と一致するため保存できません", range: start.upperBound..<text.endIndex) else {
                return nil
            }
            let name = String(text[start.upperBound..<end.lowerBound])
            guard !name.isEmpty, name.count <= 80,
                  !name.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) || "/\\:".unicodeScalars.contains($0) }) else {
                return nil
            }
            return name
        }
    }

    /// Everything one `--register` run needs, prepared on the caller's actor.
    private struct RegistrationRequest {
        let field: String
        let group: String
        let server: String
        let png: Data

        init(crop: Crop, group: String) throws {
            let name = group.trimmingCharacters(in: .whitespacesAndNewlines)
            // An argument cannot carry NUL; Rust checks every other rule.
            guard !name.isEmpty, !name.unicodeScalars.contains("\u{0}") else {
                throw RegistrationError(.invalidName)
            }
            guard let field = crop.field, let png = crop.normalizedPNG ?? SupportImageLibrary.png(crop.image) else {
                throw RegistrationError(.unknown)
            }
            self.field = field
            self.group = name
            server = crop.server
            self.png = png
        }

        var arguments: [String] {
            // One argument, so a name that starts with "-" stays a name.
            ["--register", field, "--group=" + group, "--server", server]
        }
    }

    private static func png(_ image: CGImage) -> Data? {
        let data = NSMutableData()
        guard let output = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil) else {
            return nil
        }
        CGImageDestinationAddImage(output, image, nil)
        return CGImageDestinationFinalize(output) ? data as Data : nil
    }

    /// One `support-crops --register` process fed from a pipe.
    private final class Registrar: @unchecked Sendable {
        private let process = Process()
        private let input = Pipe()
        private let output = Pipe()
        private let errors = Pipe()
        private let lock = NSLock()
        private var diagnostic = Data()

        init(root: URL, arguments: [String]) {
            process.currentDirectoryURL = root
            process.executableURL = root.appendingPathComponent("target/debug/support-crops")
            process.arguments = arguments
            process.standardInput = input
            process.standardOutput = output
            process.standardError = errors
        }

        func run(_ png: Data) throws -> Data {
            do { try process.run() }
            catch { throw RegistrationError(.launch) }
            let writer = input.fileHandleForWriting
            // A helper that exits early must not end the monitor with SIGPIPE.
            _ = fcntl(writer.fileDescriptor, F_SETNOSIGPIPE, 1)
            let finished = DispatchGroup()
            DispatchQueue.global(qos: .utility).async(group: finished) {
                try? writer.write(contentsOf: png)
                try? writer.close()
            }
            DispatchQueue.global(qos: .utility).async(group: finished) {
                let tail = SupportImageLibrary.diagnosticTail(self.errors.fileHandleForReading)
                self.lock.withLock { self.diagnostic = tail }
            }
            let json = try? output.fileHandleForReading.readToEnd()
            process.waitUntilExit()
            finished.wait()
            guard process.terminationStatus == 0 else {
                throw RegistrationError(diagnostic: lock.withLock { diagnostic })
            }
            guard let json else { throw RegistrationError(.invalidResponse) }
            return json
        }
    }

    nonisolated private static func register(root: URL, _ request: RegistrationRequest) throws -> Registration {
        let json = try Registrar(root: root, arguments: request.arguments).run(request.png)
        guard let registration = try? JSONDecoder().decode(Registration.self, from: json),
              registration.kind == request.field, registration.server == request.server else {
            throw RegistrationError(.invalidResponse)
        }
        return registration
    }

    /// Register one crop under `group` with the run-time matching rule.
    /// Throws `RegistrationError`, whose text never carries a path.
    nonisolated static func register(root: URL, crop: Crop, group: String) throws -> Registration {
        try register(root: root, RegistrationRequest(crop: crop, group: group))
    }

    struct SaveResult {
        let stored: Bool
        let message: String
    }

    /// Register off the main thread and describe the result for the window.
    /// `stored` is true when the library holds the crop under `group`.
    @MainActor
    static func save(root: URL, crop: Crop, group: String) async -> SaveResult {
        let request: RegistrationRequest
        do { request = try RegistrationRequest(crop: crop, group: group) }
        catch { return SaveResult(stored: false, message: error.localizedDescription) }
        let result = await Task.detached(priority: .userInitiated) { () -> Result<Registration, RegistrationError> in
            do { return .success(try register(root: root, request)) }
            catch let error as RegistrationError { return .failure(error) }
            catch { return .failure(RegistrationError(.unknown)) }
        }.value
        switch result {
        case .success(let registration):
            return SaveResult(stored: true, message: guidance(for: registration))
        case .failure(let error):
            return SaveResult(stored: false, message: error.message)
        }
    }

    // MARK: Guidance

    /// Where a registration name of this `support.images` key can be used.
    static func destinations(field: String) -> [String] {
        switch field {
        case "portrait":
            return ["周回設定の「希望サーヴァント」", "YAMLの support.images.portrait"]
        case "player":
            return ["周回設定の「フレンド名」（フレンドのみ）", "YAMLの support.images.player"]
        case "normal_ce":
            return ["YAMLの support.images.normal_ce（冠位礼装の枠とは併用不可）"]
        case "grand_ce1", "grand_ce2", "grand_ce3":
            return ["YAMLの support.images." + field]
        default:
            return []
        }
    }

    static func guidance(for registration: Registration) -> String {
        let server = registration.server.uppercased()
        let head = registration.status == .saved
            ? "「\(registration.group)」に保存しました（\(server)）。"
            : "「\(registration.group)」に登録済みです（\(server)）。"
        let places = destinations(field: registration.kind)
        guard !places.isEmpty else { return head }
        return head + "\(server)の周回設定でだけ使えます：" + places.joined(separator: "、")
    }

    static let readOnlyNotice = "読み取りは画面を読むだけで、クリック・出撃・自動保存はしません。"
}

@MainActor
final class SupportImageSession: ObservableObject {
    enum Phase {
        case idle
        case reading(SupportImageLibrary.Request)
        case preview(UUID, [SupportImageLibrary.Crop])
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

    private func load(_ source: SupportImageLibrary.Source) {
        guard !closed, !reading else { return }
        let request = SupportImageLibrary.Request(root: root, source: source)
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
