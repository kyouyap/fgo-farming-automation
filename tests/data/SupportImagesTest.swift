import CryptoKit
import CoreGraphics
import Foundation
import ImageIO

@main
@MainActor
enum SupportImagesTest {
    typealias Library = SupportImageLibrary

    static func main() async throws {
        let arguments = Array(CommandLine.arguments.dropFirst())
        if arguments.first == "--mock-bridge" {
            let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            guard FileManager.default.fileExists(atPath: root.appendingPathComponent("fixture-only").path) else {
                throw CocoaError(.fileReadNoSuchFile)
            }
            let session = SupportImageSession(root: root, profile: root.appendingPathComponent("q.yaml"))
            session.readLive()
            for _ in 0..<2000 {
                if !session.reading { break }
                try await Task.sleep(for: .milliseconds(10))
            }
            guard case .preview(_, let crops) = session.phase,
                  !crops.isEmpty, crops.count.isMultiple(of: 6),
                  crops.allSatisfy({ $0.server == "jp" && $0.normalizedPNG != nil }),
                  let face = crops.first(where: { $0.kind == "portrait" }),
                  let expected = face.normalizedPNG.flatMap(image) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            precondition(!FileManager.default.fileExists(atPath: ".local/support-library"))
            let registration = try Library.register(root: root, crop: face, group: "preview")
            guard registration.status == .saved, let file = registration.file,
                  let saved = image(try Data(contentsOf: root.appendingPathComponent(file))) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            precondition(saved.width == expected.width && saved.height == expected.height)
            print("Swift decoded the matched rows and registered just the selected portrait")
            return
        }
        let mockOnly = arguments.first == "--mock-only"
        let values = mockOnly ? Array(arguments.dropFirst()) : arguments
        guard values.count == (mockOnly ? 1 : 3) else {
            print("usage: SupportImages --mock-only SUPPORT_CROPS | SUPPORT_CROPS UPSTREAM FRAME")
            exit(2)
        }
        let helper = URL(fileURLWithPath: values[0])
        verifyGuidanceAndFailures()
        try await verifyCustomServers(helper: helper)
        try await verifyLivePreview(helper: helper)
        if mockOnly { return }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let fm = FileManager.default
        try fm.createDirectory(at: dir.appendingPathComponent("target/debug"), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        try fm.createDirectory(at: dir.appendingPathComponent(".local"), withIntermediateDirectories: true)
        for (name, arg) in [("target/debug/support-crops", 0), (".local/upstream", 1)] {
            try fm.createSymbolicLink(at: dir.appendingPathComponent(name),
                                      withDestinationURL: URL(fileURLWithPath: values[arg]))
        }
        let frame = URL(fileURLWithPath: values[2])
        let crops = try Library.read(root: dir, file: frame)
        precondition(crops.count == 12)
        let portrait = crops[0]
        precondition(portrait.kind == "portrait" && portrait.field == "portrait")
        precondition(crops.allSatisfy { $0.registration == "一致なし" })
        let first = try Library.register(root: dir, crop: portrait, group: "sample")
        precondition(first.status == .saved && first.server == "jp" && first.format == 1)
        let path = dir.appendingPathComponent(first.file!)
        let source = CGImageSourceCreateWithURL(frame as CFURL, nil)!
        let original = CGImageSourceCreateImageAtIndex(source, 0, nil)!
        let saved = image(try Data(contentsOf: path))!
        let scale = original.width == 1736 && original.height == 880 ? 2 : 1
        precondition(saved.width == 85 * scale && saved.height == 68 * scale)
        let folder = path.deletingLastPathComponent().path
        precondition(try! fm.contentsOfDirectory(atPath: folder).count == 1)
        if (try? Library.register(root: dir, crop: portrait, group: "../test")) != nil {
            fatalError("path traversal")
        }
        let again = try Library.register(root: dir, crop: portrait, group: "sample")
        precondition(again.status == .alreadyRegistered && again.file == nil)
        precondition(try! fm.contentsOfDirectory(atPath: folder).count == 1)
        // The first grand CE of the first row has texture, so it can be registered.
        precondition(crops[3].field == "grand_ce1")
        precondition(try! Library.register(root: dir, crop: crops[3], group: "礼装").status == .saved)
        let matched = try Library.read(root: dir, file: frame)
        precondition(matched[0].registration == "sample")
        precondition(matched[3].registration == "礼装")
        precondition(matched[1].registration == "一致なし")
        // A second name for the same face is refused, so the library stays unambiguous.
        let refused = await Library.save(root: dir, crop: portrait, group: "duplicate")
        precondition(!refused.stored && refused.message.contains("別の登録名") && refused.message.contains("「sample」"))
        precondition(!refused.message.contains(dir.path) && !refused.message.contains(".local"))
        let duplicate = dir.appendingPathComponent(".local/support-library/duplicate")
        precondition(!fm.fileExists(atPath: duplicate.path))
        precondition(try! Library.read(root: dir, file: frame)[0].registration == "sample")
        // A copy placed by hand under another name still shows as ambiguous and blocks a third name.
        try fm.createDirectory(at: duplicate, withIntermediateDirectories: false)
        try fm.copyItem(at: path, to: duplicate.appendingPathComponent(path.lastPathComponent))
        let ambiguous = try Library.read(root: dir, file: frame)
        precondition(ambiguous[0].registration == "複数の登録名が一致")
        let third = await Library.save(root: dir, crop: portrait, group: "third")
        precondition(!third.stored && third.message.contains("複数の登録名"))
        precondition(!fm.fileExists(atPath: dir.appendingPathComponent(".local/support-library/third").path))
        let cn = dir.appendingPathComponent("demo.yaml")
        try "version: 1\nquest: q\nparty: p\nserver: cn\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]".write(to: cn, atomically: true, encoding: .utf8)
        let sourceCN = dir.appendingPathComponent(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/cn_grand_bond.png")
        let chinese = try Library.read(root: dir, file: sourceCN, profile: cn)
        precondition(chinese.count == 12 && chinese.allSatisfy { $0.server == "cn" && $0.registration == "一致なし" })
        let other = try Library.register(root: dir, crop: chinese[0], group: "sample")
        precondition(other.status == .saved && other.directory == ".local/servers/cn/support-library/sample")
        precondition(other.file?.hasPrefix(".local/servers/cn/support-library/sample/portrait-") == true)
        let reread = try Library.read(root: dir, file: sourceCN, profile: cn)
        precondition(reread[0].registration == "sample")
        print("2 rows, 12 previews, face and CE matched, other names refused, manual duplicate flagged")
    }

    /// Install a stand-in reader that hands `--register`, and every request
    /// once `real-read` exists, to the real helper.
    private static func installHelper(_ executable: URL, real: URL, body: String) throws {
        let quoted = "'" + real.path.replacingOccurrences(of: "'", with: "'\\''") + "'"
        try """
        #!/bin/sh
        for argument in "$@"; do
            if [ "$argument" = --register ]; then
                printf '%s\\n' "$@" > register-args
                exec \(quoted) "$@"
            fi
        done
        if [ -e real-read ]; then exec \(quoted) "$@"; fi
        \(body)
        """.write(to: executable, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: executable.path)
    }

    /// A textured RGB image, so the run-time rule accepts it as a crop.
    private static func pattern(width: Int, height: Int, seed: UInt32) -> CGImage {
        let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                space: CGColorSpaceCreateDeviceRGB(),
                                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        let pixels = context.data!.bindMemory(to: UInt8.self, capacity: context.bytesPerRow * height)
        var state = seed
        for y in 0..<height {
            for x in 0..<width {
                for channel in 0..<4 {
                    state = state &* 1_664_525 &+ 1_013_904_223
                    pixels[y * context.bytesPerRow + x * 4 + channel] = channel == 3 ? 255 : UInt8(state >> 24)
                }
            }
        }
        return context.makeImage()!
    }

    private static func png(_ image: CGImage) -> Data {
        let data = NSMutableData()
        let output = CGImageDestinationCreateWithData(data, "public.png" as CFString, 1, nil)!
        CGImageDestinationAddImage(output, image, nil)
        precondition(CGImageDestinationFinalize(output))
        return data as Data
    }

    private static func image(_ data: Data) -> CGImage? {
        CGImageSourceCreateWithData(data as CFData, nil).flatMap { CGImageSourceCreateImageAtIndex($0, 0, nil) }
    }

    private static func tagged(_ file: URL, server: String, kind: String) throws -> Bool {
        let bytes = try Data(contentsOf: file)
        return ["fgo-support-server\0" + server, "fgo-support-kind\0" + kind, "fgo-support-format\01"]
            .allSatisfy { bytes.range(of: Data($0.utf8)) != nil }
    }

    private static func permissions(_ path: URL) throws -> Int? {
        (try FileManager.default.attributesOfItem(atPath: path.path)[.posixPermissions] as? NSNumber)?.intValue
    }

    private static func verifyGuidanceAndFailures() {
        let fields = [("portrait", "portrait"), ("player", "player"), ("ce", "normal_ce"),
                      ("grand-1", "grand_ce1"), ("grand-2", "grand_ce2"), ("grand-3", "grand_ce3")]
        let blank = pattern(width: 1, height: 1, seed: 1)
        for (kind, field) in fields {
            let crop = Library.Crop(server: "jp", id: kind, kind: kind, label: kind, registration: "一致なし",
                                    image: blank, normalizedPNG: nil)
            precondition(crop.field == field)
            let places = Library.destinations(field: field)
            precondition(places.contains { $0.contains("support.images." + field) })
            for server in ["jp", "en"] {
                for status in [Library.Registration.Status.saved, .alreadyRegistered] {
                    let registration = Library.Registration(
                        status: status, kind: field, group: "前衛", server: server, format: 1,
                        directory: ".local/support-library/前衛", file: nil)
                    let text = Library.guidance(for: registration)
                    precondition(places.allSatisfy(text.contains) && text.contains(server.uppercased()))
                    precondition(text.contains("「前衛」") && !text.contains(".local"))
                    precondition(text.contains(status == .saved ? "保存しました" : "登録済み"))
                }
            }
        }
        precondition(Library.destinations(field: "portrait").contains { $0.contains("希望サーヴァント") })
        precondition(Library.destinations(field: "player").contains { $0.contains("フレンド名") })
        precondition(Library.destinations(field: "normal_ce").allSatisfy { !$0.contains("周回設定の") })
        precondition(Library.Crop(server: "jp", id: "x", kind: "unknown", label: "", registration: "",
                                  image: blank, normalizedPNG: nil).field == nil)
        precondition(Library.readOnlyNotice.contains("クリック") && Library.readOnlyNotice.contains("出撃"))

        let hidden = "/private/fixture/個人用-library/前衛/portrait-a.png"
        for (diagnostic, expected) in [
            ("Error: この画像は別の登録名「前衛」と一致するため保存できません", Library.RegistrationFailure.otherName),
            ("Error: この画像は複数の登録名と一致するため保存できません", .ambiguous),
            ("Error: 登録名が不正です", .invalidName),
            ("Error: 登録画像の寸法が異なります", .size),
            ("Error: 登録画像が大きすぎます（8 MiBまで）", .size),
            ("Error: 登録画像の読み込み: \(hidden)\n\nCaused by:\n    登録画像の寸法が異なります", .libraryImage),
            ("Error: 登録画像に十分な画像の特徴がありません", .texture),
            ("Error: 登録先は実ディレクトリが必要です", .realDirectory),
            ("Error: 登録画像の読み込み: \(hidden)\n\nCaused by:\n    登録画像のサーバーが保存先と異なります", .otherServer),
            ("Error: 登録画像の読み込み: \(hidden)\n\nCaused by:\n    登録画像の版 2 は未対応です", .format),
            ("Error: 登録画像の読み込み: \(hidden)\n\nCaused by:\n    登録画像の種類がファイル名と異なります", .kind),
            ("Error: 登録画像の読み込み: \(hidden)\n\nCaused by:\n    登録画像の付帯情報が不完全です", .tags),
            ("Error: 別の画像登録が進行中です\n\nCaused by:\n    Resource temporarily unavailable (os error 35)", .busy),
            ("Error: 登録画像の読み込み: \(hidden)\n\nCaused by:\n    Permission denied (os error 13)", .unknown),
            ("Error: Unrecognized diagnostic at \(hidden)", .unknown),
        ] {
            let tail = Data(("noise\n" + diagnostic + "\n").utf8)
            precondition(Library.RegistrationFailure.from(tail) == expected, diagnostic)
            let error = Library.RegistrationError(diagnostic: tail)
            precondition(error.failure == expected && error.localizedDescription == error.message)
            for leak in [hidden, "個人用", "Caused by", "os error", "Unrecognized", "Error:"] {
                precondition(!error.message.contains(leak), "Leaked \(leak) for \(diagnostic)")
            }
        }
        precondition(Library.RegistrationFailure.library(Data("Error: 登録画像の寸法が異なります".utf8)) == nil)
        let named = Library.RegistrationError(diagnostic: Data("Error: この画像は別の登録名「前衛」と一致するため保存できません\n".utf8))
        precondition(named.message.contains("別の登録名「前衛」"))
        let unnamed = Library.RegistrationError(diagnostic: Data("Error: この画像は別の登録名「\(hidden)」と一致するため保存できません".utf8))
        precondition(unnamed.failure == .otherName && !unnamed.message.contains(hidden))
    }

    private static func verifyLivePreview(helper: URL) async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            .resolvingSymlinksInPath()
        let fm = FileManager.default
        let executable = root.appendingPathComponent("target/debug/support-crops")
        try fm.createDirectory(at: executable.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: root) }
        let profile = root.appendingPathComponent("suggested quest.yaml")
        try Data().write(to: profile)
        try installHelper(executable, real: helper, body: """
        printf '%s\\n' "$@" > last-args
        if [ -e failure ]; then
            /bin/cat diagnostic-noise failure >&2
            /bin/cat response.json
            exit 1
        fi
        if [ -e delayed ]; then
            finish_old() {
                : > old-finished
                exec /bin/cat old.json
            }
            trap finish_old INT
            : > started
            while [ ! -e release ]; do /bin/sleep 0.01; done
            finish_old
        fi
        exec /bin/cat response.json
        """)

        let png = png(pattern(width: 85, height: 68, seed: 11))
        func reply(_ name: String, server: String = "jp", crop: Data? = png) throws {
            var match: [String: Any] = ["kind": "portrait", "status": "unmatched", "rect": [13, 16, 85, 68]]
            if let crop { match["png"] = crop.base64EncodedString() }
            let json = try JSONSerialization.data(withJSONObject: ["server": server, "rows": [[match]]])
            try json.write(to: root.appendingPathComponent(name))
        }
        let response = "response.json"
        let args = root.appendingPathComponent("last-args")
        let registerArgs = root.appendingPathComponent("register-args")
        let library = root.appendingPathComponent(".local")
        let unconfigured = SupportImageSession(root: root, profile: nil)
        unconfigured.readLive()
        precondition(!unconfigured.reading && !fm.fileExists(atPath: args.path))
        let session = SupportImageSession(root: root, profile: profile)
        try reply(response)
        session.readLive()
        try await wait { !session.reading }
        guard case .preview(_, let crops) = session.phase, let crop = crops.first else {
            fatalError("Missing live crop")
        }
        let actual = try String(contentsOf: args, encoding: .utf8).split(separator: "\n").map(String.init)
        precondition(actual == ["--live", "--profile-library", "--quest", profile.path])
        precondition(crop.image.width == 85 && crop.image.height == 68 && crop.normalizedPNG == png)
        precondition(!fm.fileExists(atPath: library.path))

        let saved = await Library.save(root: root, crop: crop, group: "選択した行")
        precondition(saved.stored && saved.message.contains("希望サーヴァント") && saved.message.contains("JP"))
        precondition(!saved.message.contains(root.path))
        let folder = root.appendingPathComponent(".local/support-library/選択した行")
        let files = try fm.contentsOfDirectory(atPath: folder.path)
        precondition(files.count == 1 && files[0].hasPrefix("portrait-") && files[0].hasSuffix(".png"))
        let file = folder.appendingPathComponent(files[0])
        let stored = image(try Data(contentsOf: file))!
        precondition(stored.width == 85 && stored.height == 68)
        precondition(try! tagged(file, server: "jp", kind: "portrait"))
        precondition(try! permissions(file) == 0o600 && permissions(folder) == 0o700)
        // Saving the same live crop again keeps a single file.
        let again = try Library.register(root: root, crop: crop, group: "選択した行")
        precondition(again.status == .alreadyRegistered && again.group == "選択した行" && again.file == nil)
        precondition(try! fm.contentsOfDirectory(atPath: folder.path).count == 1)
        // Another name for the same crop is refused with the name it already matches.
        let renamed = await Library.save(root: root, crop: crop, group: "別名")
        precondition(!renamed.stored && renamed.message.contains("別の登録名") && renamed.message.contains("選択した行"))
        precondition(!renamed.message.contains(root.path) && !renamed.message.contains(".local"))
        precondition(!fm.fileExists(atPath: root.appendingPathComponent(".local/support-library/別名").path))
        // A trimmed name that starts with a hyphen stays one argument and is saved as the name.
        let hyphen = Library.Crop(server: "jp", id: "hyphen", kind: "portrait", label: "", registration: "一致なし",
                                  image: pattern(width: 85, height: 68, seed: 12), normalizedPNG: nil)
        let leading = await Library.save(root: root, crop: hyphen, group: "  -先頭\n")
        precondition(leading.stored && leading.message.contains("「-先頭」"))
        let passed = try String(contentsOf: registerArgs, encoding: .utf8).split(separator: "\n").map(String.init)
        precondition(passed == ["--register", "portrait", "--group=-先頭", "--server", "jp"])
        precondition(try! fm.contentsOfDirectory(atPath: root.appendingPathComponent(".local/support-library/-先頭").path).count == 1)
        for empty in ["", " \n"] {
            let result = await Library.save(root: root, crop: hyphen, group: empty)
            precondition(!result.stored)
        }
        try fm.removeItem(at: library)

        for bad in [nil, Data("not a PNG".utf8)] as [Data?] {
            try reply(response, crop: bad)
            session.readLive()
            try await wait { !session.reading }
            guard case .failed = session.phase else { fatalError("Accepted missing or invalid live image") }
            precondition(!fm.fileExists(atPath: library.path))
        }

        try reply(response, server: "jp")
        let fault = root.appendingPathComponent("failure")
        try Data(repeating: 65, count: 512 * 1024)
            .write(to: root.appendingPathComponent("diagnostic-noise"))
        let hidden = "/private/fixture/個人用-profile.yaml"
        for (diagnostic, expected) in [
            ("MCP screenshot 失敗。Failed to capture screenshot. Screen Recording is not granted, so the screen cannot be read.",
             "画面収録を許可"),
            ("ミラーリングウインドウを特定できません", "横向きで表示"),
            ("全体が写ったサポート行がありません", "行全体が写る位置"),
            ("周回設定が変わりました", "周回YAMLが変わりました"),
            ("読み取り中に画面または設定の候補が変わりました", "読み取り中に画面が変わりました"),
            ("Unrecognized diagnostic", "画面と周回YAMLを確認"),
            // The text Rust prints when the library holds a refused image.
            ("登録画像の読み込み: \(hidden)\n\nCaused by:\n    登録画像のサーバーが保存先と異なります", "別のサーバー用の画像"),
            ("登録画像の読み込み: \(hidden)\n\nCaused by:\n    登録画像の版 2 は未対応です", "未対応の登録形式の版"),
        ] {
            try "\nError: \(diagnostic)\nprofile: \(hidden)\n".write(to: fault, atomically: true, encoding: .utf8)
            session.readLive()
            try await wait { !session.reading }
            guard case .failed(let message) = session.phase else { fatalError("Accepted output from a failed helper") }
            precondition(message.contains(expected))
            precondition(!message.contains(hidden) && !message.contains("Unrecognized diagnostic"))
            precondition(!fm.fileExists(atPath: library.path))
        }
        try fm.removeItem(at: fault)

        try reply("old.json", server: "en")
        let delayed = root.appendingPathComponent("delayed")
        try Data().write(to: delayed)
        session.readLive()
        try await wait { fm.fileExists(atPath: root.appendingPathComponent("started").path) }
        session.cancel()
        try fm.removeItem(at: delayed)
        session.readLive()
        try Data().write(to: root.appendingPathComponent("release"))
        try await wait {
            !session.reading && fm.fileExists(atPath: root.appendingPathComponent("old-finished").path)
        }
        guard case .preview(let newPreview, let current) = session.phase else {
            fatalError("Replacement request did not finish")
        }
        precondition(current.first?.server == "jp")
        try await Task.sleep(for: .milliseconds(150))
        guard case .preview(let finalPreview, _) = session.phase, finalPreview == newPreview else {
            fatalError("Cancelled request replaced the current preview")
        }
        session.close()
        session.readLive()
        guard case .idle = session.phase else { fatalError("Closed session accepted another request") }

        try fm.removeItem(at: executable)
        let missingHelper = SupportImageSession(root: root, profile: profile)
        missingHelper.readLive()
        try await wait { !missingHelper.reading }
        guard case .failed(let launchMessage) = missingHelper.phase else { fatalError("Missing helper was not reported") }
        precondition(launchMessage.contains("起動できません") && !launchMessage.contains(root.path))
        let unsaved = await Library.save(root: root, crop: crop, group: "選択した行")
        precondition(!unsaved.stored && unsaved.message.contains("起動できません") && !unsaved.message.contains(root.path))
        precondition(!fm.fileExists(atPath: library.path))
        print("Live crop preview requires a profile and PNG, saves only on request, and discards cancelled results")
    }

    private static func wait(_ ready: () -> Bool) async throws {
        for _ in 0..<500 {
            if ready() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        fatalError("Support crop preview did not finish")
    }

    private static func verifyCustomServers(helper: URL) async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let fm = FileManager.default
        let bin = dir.appendingPathComponent("target/debug/support-crops")
        try fm.createDirectory(at: bin.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        try installHelper(bin, real: helper, body: "exec /bin/cat response.json")
        let frame = dir.appendingPathComponent("fixture.png")
        try png(pattern(width: 96, height: 80, seed: 5)).write(to: frame)

        let response = dir.appendingPathComponent("response.json")
        let digest = SHA256.hash(data: try Data(contentsOf: frame)).map { String(format: "%02x", $0) }.joined()
        func setRegion(_ server: String, proof: String? = nil) throws {
            let crop: [String: Any] = ["kind": "portrait", "status": "unmatched", "rect": [0, 0, 85, 68]]
            try JSONSerialization.data(withJSONObject: ["server": server, "rows": [[crop]], "sha256": proof ?? digest]).write(to: response)
        }
        try setRegion("en", proof: String(repeating: "0", count: 64))
        if (try? Library.read(root: dir, file: frame)) != nil {
            print("Accepted crop boxes from a different PNG")
            exit(1)
        }
        var savedEN: URL?
        for server in ["en", "kr"] {
            try setRegion(server)
            let crops = try Library.read(root: dir, file: frame)
            precondition(crops.count == 1 && crops[0].server == server && crops[0].normalizedPNG == nil)
            let registration = try Library.register(root: dir, crop: crops[0], group: "sample")
            let folder = ".local/servers/\(server)/support-library/sample"
            precondition(registration.status == .saved && registration.server == server && registration.directory == folder)
            let saved = dir.appendingPathComponent(registration.file!)
            precondition(saved.deletingLastPathComponent().path == dir.appendingPathComponent(folder).path)
            let image = image(try Data(contentsOf: saved))!
            precondition(image.width == 85 && image.height == 68)
            precondition(try! tagged(saved, server: server, kind: "portrait"))
            precondition(try! permissions(saved) == 0o600 && permissions(saved.deletingLastPathComponent()) == 0o700)
            if server == "en" { savedEN = saved }
            let library = saved.deletingLastPathComponent().deletingLastPathComponent()
            let outside = dir.appendingPathComponent("unrelated-" + server)
            try fm.createDirectory(at: outside, withIntermediateDirectories: false)
            try fm.createSymbolicLink(at: library.appendingPathComponent("redirect"), withDestinationURL: outside)
            let fresh = Library.Crop(server: server, id: "fresh", kind: "portrait", label: "", registration: "一致なし",
                                     image: pattern(width: 85, height: 68, seed: 21), normalizedPNG: nil)
            for group in ["redirect", "sample\u{0}hidden", ".hidden", "../other"] {
                if (try? Library.register(root: dir, crop: fresh, group: group)) != nil {
                    print("Unsafe registration accepted")
                    exit(1)
                }
            }
            let linked = await Library.save(root: dir, crop: fresh, group: "redirect")
            precondition(!linked.stored && !linked.message.contains(dir.path) && !linked.message.contains(outside.lastPathComponent))
            precondition(try! fm.contentsOfDirectory(atPath: outside.path).isEmpty)
            precondition(try! fm.contentsOfDirectory(atPath: library.path).sorted() == ["redirect", "sample"])
        }
        // An image moved in from another server's library stops the save with a fixed message.
        let moved = dir.appendingPathComponent(".local/servers/kr/support-library/moved")
        try fm.createDirectory(at: moved, withIntermediateDirectories: false)
        try fm.copyItem(at: savedEN!, to: moved.appendingPathComponent(savedEN!.lastPathComponent))
        let korean = Library.Crop(server: "kr", id: "kr", kind: "portrait", label: "", registration: "一致なし",
                                  image: pattern(width: 85, height: 68, seed: 31), normalizedPNG: nil)
        let blocked = await Library.save(root: dir, crop: korean, group: "new")
        precondition(!blocked.stored && blocked.message.contains("別のサーバー"))
        for leak in [dir.path, ".local", "portrait-", "moved", "Caused by"] {
            precondition(!blocked.message.contains(leak), "Leaked \(leak)")
        }
        precondition(!fm.fileExists(atPath: dir.appendingPathComponent(".local/servers/kr/support-library/new").path))
        for unknown in ["de", "../kr"] {
            try setRegion(unknown)
            do {
                _ = try Library.read(root: dir, file: frame)
                fatalError("Unregistered server accepted")
            } catch {}
        }
        precondition(!fm.fileExists(atPath: dir.appendingPathComponent(".local/support-library").path))
        // Reading a saved PNG through the real helper stops on an image moved
        // in from another server's library and says why, without its path.
        let movedJP = dir.appendingPathComponent(".local/support-library/moved")
        try fm.createDirectory(at: movedJP, withIntermediateDirectories: true)
        try fm.copyItem(at: savedEN!, to: movedJP.appendingPathComponent(savedEN!.lastPathComponent))
        try Data().write(to: dir.appendingPathComponent("real-read"))
        let session = SupportImageSession(root: dir, profile: nil)
        session.readSaved(frame)
        try await wait { !session.reading }
        guard case .failed(let message) = session.phase else { fatalError("Read a library with a moved image") }
        precondition(message.contains("別のサーバー用の画像"), message)
        for leak in [dir.path, ".local", "portrait-", "moved", "Caused by", "Error:"] {
            precondition(!message.contains(leak), "Leaked \(leak)")
        }
        print("EN and KR crops register in separate libraries with guidance and unknown servers are rejected")
    }
}
