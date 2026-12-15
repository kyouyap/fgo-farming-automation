import Foundation

@main
enum QuestFileTest {
    static func main() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let fm = FileManager.default
        try fm.createDirectory(at: dir.appendingPathComponent("target/debug"), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: dir) }
        try fm.createSymbolicLink(at: dir.appendingPathComponent("target/debug/fgo"),
                                  withDestinationURL: URL(fileURLWithPath: CommandLine.arguments[1]))
        let dest = dir.appendingPathComponent("copy.yaml")
        let text = try String(contentsOfFile: "examples/lancer-vi.yaml", encoding: .utf8)
        try QuestFile.saveCopy(text, to: dest, root: dir)
        let copy = try String(contentsOf: dest, encoding: .utf8)
        precondition(copy.utf8.elementsEqual(text.utf8))
        print(try QuestFile.validate(copy, root: dir))
        do {
            try QuestFile.saveCopy(copy + "\n", to: dest, root: dir)
            fatalError("overwrote existing file")
        } catch {}
        let bad = dir.appendingPathComponent("invalid.yaml")
        do {
            try QuestFile.saveCopy("version: 2", to: bad, root: dir)
            fatalError("saved invalid settings")
        } catch {}
        precondition(!fm.fileExists(atPath: bad.path))
        let diagnostic = try QuestFile.addingDiagnostics(to: text, root: dir)
        precondition(diagnostic.hasPrefix(text) && diagnostic.hasSuffix("diagnostic_frames: 20\n"))
        do {
            _ = try QuestFile.addingDiagnostics(to: diagnostic, root: dir)
            fatalError("Added a second diagnostics setting")
        } catch {}
        let emptyNotes = try QuestFile.notes(text, root: dir)
        precondition(emptyNotes.isEmpty)
        let scaffold = try QuestFile.addingNotes(to: text, root: dir)
        let noted = scaffold + "  初回: 確認 \"A\"\n\n  # 次の手順を保存\n"
        let note = "初回: 確認 \"A\"\n\n# 次の手順を保存"
        let output = dir.appendingPathComponent("notes.yaml")
        try QuestFile.saveCopy(noted, to: output, root: dir)
        let edited = try String(contentsOf: output, encoding: .utf8)
        let readback = try QuestFile.notes(edited, root: dir)
        precondition(edited == noted && readback == note)
        do {
            _ = try QuestFile.addingNotes(to: edited, root: dir)
            fatalError("Added a second notes field")
        } catch {}
        let retained = try String(contentsOf: dest, encoding: .utf8)
        precondition(retained == text)
    }
}
