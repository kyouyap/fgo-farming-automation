import CoreGraphics
import Foundation
import ImageIO

@main
enum SupportImagesTest {
    static func main() throws {
        try verifyCustomServers()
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
        func setRegion(_ server: String) throws {
            let crop: [String: Any] = ["kind": "portrait", "status": "unmatched", "rect": [0, 0, 11, 8]]
            try JSONSerialization.data(withJSONObject: ["server": server, "rows": [[crop]]]).write(to: response)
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
