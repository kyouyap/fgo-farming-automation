import AppKit
import Foundation

@main
enum PanelTaskEditorTest {
    static func main() throws {
        if CommandLine.arguments.dropFirst().first == "--skill-ui" {
            let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            let original = root.appendingPathComponent("task.yaml")
            let draft = try String(contentsOf: original, encoding: .utf8)
            let payload = try PanelTaskFile.invoke(draft, root: root, original: original, arguments: ["--read-skills"])
            var live = try PanelSkillDraft.parse(payload)
            precondition(live.levels == [nil,9,nil] && live.locked == [1])
            live.preset(6)
            let goals = String(decoding: try JSONEncoder().encode(live.goals), as: UTF8.self)
            let output = try PanelTaskFile.invoke(draft, root: root, original: original, arguments: ["--set-skill-goals", goals])
            let revised = try JSONDecoder().decode([String:String].self, from: Data(output.utf8))["yaml"]!
            precondition(revised.contains("2: 9") && revised.contains("1: 10"))
            try PanelTaskFile.saveCopy(revised, root: root, original: original, to: root.appendingPathComponent("copy.yaml"))
            let originalData = try Data(contentsOf: original)
            precondition(originalData == Data(draft.utf8))
            print("スキル一覧の読取・目標設定・別名保存を模擬端末で確認")
            return
        }
        var plan = try PanelSkillDraft.parse(#"{"servant":"demo","levels":[1,8,null],"goals":{"1":4,"2":9,"3":10},"locked":[3]}"#)
        plan.preset(6)
        precondition(plan.goals == ["1":6, "2":8, "3":10])
        plan.preset(9)
        precondition(plan.goals == ["1":9, "2":9, "3":10])
        plan.preset(10)
        precondition(plan.goals == ["1":10, "2":10, "3":10])
        for malformed in [
            #"{"servant":"demo","levels":[1,8,null],"goals":{"1":4,"2":9,"3":10},"locked":[]}"#,
            #"{"servant":"demo","levels":[1,8,null],"goals":{"1":4,"2":9},"locked":[1]}"#,
            #"{"servant":"demo","levels":[1,8],"goals":{"1":4,"2":9},"locked":[]}"#,
            #"{"servant":"demo","levels":[1,8,null],"goals":{"1":4,"2":9,"4":10},"locked":[4]}"#,
        ] {
            precondition((try? PanelSkillDraft.parse(malformed)) == nil)
        }
        let manager = FileManager.default
        let root = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let toolDir = root.appendingPathComponent("target/debug")
        let settings = root.appendingPathComponent("設定 folder")
        let assets = settings.appendingPathComponent("画像 files")
        try manager.createDirectory(at: toolDir, withIntermediateDirectories: true)
        defer { try? manager.removeItem(at: root) }
        try manager.createDirectory(at: assets, withIntermediateDirectories: true)
        let binary = URL(fileURLWithPath: CommandLine.arguments[1]).standardizedFileURL
        try manager.createSymbolicLink(at: toolDir.appendingPathComponent("panel-action"), withDestinationURL: binary)
        try fixturePNG().write(to: assets.appendingPathComponent("mark sample.png"))

        let original = settings.appendingPathComponent("selected.yaml")
        let originalText = "# 設定原本\n"
        try Data(originalText.utf8).write(to: original)
        let validation = try PanelTaskFile.validate(draft, root: root, original: original)
        precondition(validation.contains("YAMLと参照画像"))
        let copy = settings.appendingPathComponent("変更版.yaml")
        try PanelTaskFile.saveCopy(draft, root: root, original: original, to: copy)
        let saved = try String(contentsOf: copy, encoding: .utf8)
        precondition(saved == draft)

        do {
            try PanelTaskFile.saveCopy(draft, root: root, original: original, to: original)
            fatalError("Invalid operation overwrote the original")
        } catch let error as CocoaError {
            precondition(error.code == .fileWriteFileExists)
        }
        let retained = try String(contentsOf: original, encoding: .utf8)
        precondition(retained == originalText)

        let elsewhere = root.appendingPathComponent("moved.yaml")
        do {
            try PanelTaskFile.saveCopy(draft, root: root, original: original, to: elsewhere)
            fatalError("Saved a copy under a different asset base")
        } catch PanelTaskFile.Failure.differentDirectory {}
        precondition(!manager.fileExists(atPath: elsewhere.path))

        let invalidCopy = settings.appendingPathComponent("invalid.yaml")
        for invalid in [
            draft.replacingOccurrences(of: "job: fixture", with: "job: Doesn't parse as a job"),
            draft.replacingOccurrences(of: "mark sample.png", with: "missing.png"),
            draft.replacingOccurrences(of: "[0, 0, 8, 8]", with: "[900, 0, 8, 8]"),
            draft + "\npolicy: {mode: gifts, item: ember, max_stack: 5, max_total: 10}\n",
        ] {
            do {
                try PanelTaskFile.saveCopy(invalid, root: root, original: original, to: invalidCopy)
                fatalError("Saved a copy that should fail validation")
            } catch PanelTaskFile.Failure.invalid(let diagnostic) {
                precondition(!diagnostic.isEmpty)
            }
            precondition(!manager.fileExists(atPath: invalidCopy.path))
        }

        precondition(!manager.fileExists(atPath: root.appendingPathComponent(".local").path))
        print("パネルYAMLの検証・相対画像パス・別名保存・原本保護・未検証の保存拒否を確認")
    }

    private static func fixturePNG() throws -> Data {
        guard let image = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 32, pixelsHigh: 24,
                                           bitsPerSample: 8, samplesPerPixel: 3, hasAlpha: false, isPlanar: false,
                                           colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
              let bytes = image.bitmapData else { throw CocoaError(.fileWriteUnknown) }
        var random: UInt32 = 20261216
        for i in 0..<(image.bytesPerRow * image.pixelsHigh) {
            random = random &* 1664525 &+ 1013904223
            bytes[i] = UInt8(truncatingIfNeeded: random >> 16)
        }
        guard let data = image.representation(using: .png, properties: [:]) else { throw CocoaError(.fileWriteUnknown) }
        return data
    }

    private static let draft = """
        # 編集中の設定
        job: fixture
        policy: {mode: gifts, item: ember, max_stack: 5, max_total: 10}
        profile:
          size: [32, 24]
          panels:
            - screen: gift
              title: {image: "画像 files/mark sample.png", rect: [0, 0, 8, 8]}
              button: {image: "画像 files/mark sample.png", rect: [12, 0, 8, 8]}
              fields:
                quantity: !digits [0, 8, 10, 8]
        """
}
