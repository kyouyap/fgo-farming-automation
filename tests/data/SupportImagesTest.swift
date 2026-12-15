import CryptoKit
import CoreGraphics
import Foundation
import ImageIO

@main
@MainActor
enum SupportImagesTest {
    static func main() async throws {
        if CommandLine.arguments.dropFirst().first == "--mock-bridge" {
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
                  let face = crops.first(where: { $0.kind == "portrait" }) else {
                throw CocoaError(.fileReadCorruptFile)
            }
            precondition(!FileManager.default.fileExists(atPath: ".local/support-library"))
            let saved = try face.save(root: root, group: "preview")
            let image = try Data(contentsOf: saved)
            precondition(image == face.normalizedPNG)
            print("Swift decoded the matched rows and registered just the selected portrait")
            return
        }
        try verifyCustomServers()
        try await verifyLivePreview()
        if CommandLine.arguments.dropFirst().first == "--mock-only" { return }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let fm = FileManager.default
        try fm.createDirectory(at: dir.appendingPathComponent("target/debug"), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        try fm.createDirectory(at: dir.appendingPathComponent(".local"), withIntermediateDirectories: true)
        for (name, arg) in [("target/debug/support-crops",1), (".local/upstream",2)] {
            try fm.createSymbolicLink(at: dir.appendingPathComponent(name),
                                      withDestinationURL: URL(fileURLWithPath: CommandLine.arguments[arg]))
        }
        let frame = URL(fileURLWithPath: CommandLine.arguments[3])
        let crops = try SupportImages.read(root: dir, file: frame)
        precondition(crops.count == 12)
        let portrait = crops[0]
        precondition(portrait.kind == "portrait")
        let path = try portrait.save(root: dir, group: "sample")
        let source = CGImageSourceCreateWithURL(frame as CFURL, nil)!
        let original = CGImageSourceCreateImageAtIndex(source, 0, nil)!
        let saved = CGImageSourceCreateWithURL(path as CFURL, nil)!
        let image = CGImageSourceCreateImageAtIndex(saved, 0, nil)!
        let scale = original.width == 1736 && original.height == 880 ? 2 : 1
        precondition(image.width == 85 * scale && image.height == 68 * scale)
        let files = try fm.contentsOfDirectory(atPath: path.deletingLastPathComponent().path)
        precondition(files.count == 1)
        do {
            _ = try portrait.save(root: dir, group: "../test")
            fatalError("path traversal")
        } catch {}
        precondition(crops.allSatisfy { $0.registration == "一致なし" })
        _ = try portrait.save(root: dir, group: "sample")
        _ = try crops[3].save(root: dir, group: "礼装")
        let matched = try SupportImages.read(root: dir, file: frame)
        precondition(matched[0].registration == "sample")
        precondition(matched[3].registration == "礼装")
        precondition(matched[1].registration == "一致なし")
        _ = try portrait.save(root: dir, group: "duplicate")
        let ambiguous = try SupportImages.read(root: dir, file: frame)
        precondition(ambiguous[0].registration == "複数の登録名が一致")
        let cn = dir.appendingPathComponent("demo.yaml")
        try "version: 1\nquest: q\nparty: p\nserver: cn\nsupport: {}\nruns: 1\nturns: [{wave: 1, actions: []}]".write(to: cn, atomically: true, encoding: .utf8)
        let sourceCN = dir.appendingPathComponent(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/cn_grand_bond.png")
        let chinese = try SupportImages.read(root: dir, file: sourceCN, profile: cn)
        precondition(chinese.count == 12 && chinese.allSatisfy { $0.server == "cn" && $0.registration == "一致なし" })
        let other = try chinese[0].save(root: dir, group: "sample")
        precondition(other.path.contains("/.local/servers/cn/support-library/sample/"))
        let reread = try SupportImages.read(root: dir, file: sourceCN, profile: cn)
        precondition(reread[0].registration == "sample")
        print("2 rows, 12 previews, variant and CE matched, duplicate flagged")
    }

    private static func verifyLivePreview() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            .resolvingSymlinksInPath()
        let fm = FileManager.default
        let executable = root.appendingPathComponent("target/debug/support-crops")
        try fm.createDirectory(at: executable.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: root) }
        let profile = root.appendingPathComponent("suggested quest.yaml")
        try Data().write(to: profile)
        try """
        #!/bin/sh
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
        """.write(to: executable, atomically: true, encoding: .utf8)
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: executable.path)

        let ctx = CGContext(data: nil, width: 11, height: 8, bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpaceCreateDeviceRGB(),
                            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        ctx.setFillColor(red: 0.3, green: 0.5, blue: 0.7, alpha: 1)
        ctx.fill(CGRect(x: 0, y: 0, width: 11, height: 8))
        let data = NSMutableData()
        let output = CGImageDestinationCreateWithData(data, "public.png" as CFString, 1, nil)!
        CGImageDestinationAddImage(output, ctx.makeImage()!, nil)
        precondition(CGImageDestinationFinalize(output))
        let png = data as Data
        func reply(_ name: String, server: String = "jp", crop: Data? = png) throws {
            var match: [String: Any] = ["kind": "portrait", "status": "unmatched", "rect": [13, 16, 22, 16]]
            if let crop { match["png"] = crop.base64EncodedString() }
            let json = try JSONSerialization.data(withJSONObject: ["server": server, "rows": [[match]]])
            try json.write(to: root.appendingPathComponent(name))
        }
        let response = "response.json"
        let args = root.appendingPathComponent("last-args")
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
        precondition(crop.image.width == 11 && crop.image.height == 8)
        precondition(!fm.fileExists(atPath: library.path))
        let saved = try crop.save(root: root, group: "選択した行")
        precondition(saved.path.contains("/.local/support-library/選択した行/"))
        let savedBytes = try Data(contentsOf: saved)
        precondition(savedBytes == png)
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

    private static func verifyCustomServers() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let fm = FileManager.default
        let bin = dir.appendingPathComponent("target/debug/support-crops")
        try fm.createDirectory(at: bin.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        try "#!/bin/sh\nexec /bin/cat response.json\n".write(to: bin, atomically: true, encoding: .utf8)
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: bin.path)
        let frame = dir.appendingPathComponent("fixture.png")
        let context = CGContext(data: nil, width: 16, height: 16, bitsPerComponent: 8, bytesPerRow: 0,
                                space: CGColorSpaceCreateDeviceRGB(),
                                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        context.setFillColor(red: 0.3, green: 0.5, blue: 0.7, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 16, height: 16))
        let output = CGImageDestinationCreateWithURL(frame as CFURL, "public.png" as CFString, 1, nil)!
        CGImageDestinationAddImage(output, context.makeImage()!, nil)
        precondition(CGImageDestinationFinalize(output))

        let response = dir.appendingPathComponent("response.json")
        let digest = SHA256.hash(data: try Data(contentsOf: frame)).map { String(format: "%02x", $0) }.joined()
        func setRegion(_ server: String, proof: String? = nil) throws {
            let crop: [String: Any] = ["kind": "portrait", "status": "unmatched", "rect": [0, 0, 11, 8]]
            try JSONSerialization.data(withJSONObject: ["server": server, "rows": [[crop]], "sha256": proof ?? digest]).write(to: response)
        }
        try setRegion("en", proof: String(repeating: "0", count: 64))
        if (try? SupportImages.read(root: dir, file: frame)) != nil {
            print("Accepted crop boxes from a different PNG")
            exit(1)
        }
        for server in ["en", "kr"] {
            try setRegion(server)
            let crops = try SupportImages.read(root: dir, file: frame)
            precondition(crops.count == 1 && crops[0].server == server)
            let saved = try crops[0].save(root: dir, group: "sample")
            precondition(saved.deletingLastPathComponent() == dir.appendingPathComponent(".local/servers/\(server)/support-library/sample"))
            let source = CGImageSourceCreateWithURL(saved as CFURL, nil)!
            let image = CGImageSourceCreateImageAtIndex(source, 0, nil)!
            precondition(image.width == 11 && image.height == 8)
            let library = saved.deletingLastPathComponent().deletingLastPathComponent()
            let outside = dir.appendingPathComponent("unrelated-" + server)
            try fm.createDirectory(at: outside, withIntermediateDirectories: false)
            try fm.createSymbolicLink(at: library.appendingPathComponent("redirect"), withDestinationURL: outside)
            for group in ["redirect", "sample\u{0}hidden", ".hidden", "../other"] {
                if (try? crops[0].save(root: dir, group: group)) != nil {
                    print("Unsafe registration accepted")
                    exit(1)
                }
            }
            let unexpected = try fm.contentsOfDirectory(atPath: outside.path)
            precondition(unexpected.isEmpty)
            let permissions = try fm.attributesOfItem(atPath: saved.path)[.posixPermissions] as? NSNumber
            precondition(permissions?.intValue == 0o600)
        }
        for unknown in ["de", "../kr"] {
            try setRegion(unknown)
            do {
                _ = try SupportImages.read(root: dir, file: frame)
                fatalError("Unregistered server accepted")
            } catch {}
        }
        precondition(!fm.fileExists(atPath: dir.appendingPathComponent(".local/support-library").path))
        print("EN and KR previews save to separate libraries and unknown servers are rejected")
    }
}
