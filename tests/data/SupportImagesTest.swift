import Foundation
import ImageIO

@main
enum SupportImagesTest {
    static func main() throws {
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
}
