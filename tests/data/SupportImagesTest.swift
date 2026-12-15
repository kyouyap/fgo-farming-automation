import Foundation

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
        let crops = try SupportImages.read(root: dir, file: URL(fileURLWithPath: CommandLine.arguments[3]))
        precondition(crops.count == 12)
        let portrait = crops[0]
        precondition(portrait.kind == "portrait")
        let path = try portrait.save(root: dir, group: "sample")
        let files = try fm.contentsOfDirectory(atPath: path.deletingLastPathComponent().path)
        precondition(files.count == 1)
        do {
            _ = try portrait.save(root: dir, group: "../test")
            fatalError("path traversal")
        } catch {}
        print("2 rows, 12 previews, 1 selected file")
    }
}
