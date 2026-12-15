import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum QuestFile {
    static func validate(_ text: String, root: URL) throws -> String {
        try read(text, root: root, command: ["check", "--yaml-only"])
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }

    static func notes(_ text: String, root: URL) throws -> String {
        try read(text, root: root, command: ["notes"])
    }

    private static func read(_ text: String, root: URL, command: [String]) throws -> String {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try Data(text.utf8).write(to: file, options: .withoutOverwriting)
        defer { try? FileManager.default.removeItem(at: file) }
        return try run(command + [file.path], root: root)
    }

    static func importTurns(_ command: String, root: URL) throws -> String {
        guard !command.utf8.contains(0) else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [
                NSLocalizedDescriptionKey: "FGAコマンドにNUL文字が含まれています。"
            ])
        }
        let yaml = try run(["import-turns", "--", command], root: root)
        guard yaml.hasPrefix("turns:\n") else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [
                NSLocalizedDescriptionKey: "fgo から turns のYAMLを受け取れませんでした。"
            ])
        }
        return yaml
    }

    private static func run(_ arguments: [String], root: URL) throws -> String {
        let check = Process()
        let output = Pipe()
        check.executableURL = root.appendingPathComponent("target/debug/fgo")
        check.currentDirectoryURL = root
        check.arguments = arguments
        check.standardError = output
        check.standardOutput = output
        do {
            try check.run()
        } catch {
            throw NSError(domain: "QuestFile", code: 1, userInfo: [
                NSLocalizedDescriptionKey: "fgo を起動できませんでした。\n" + error.localizedDescription
            ])
        }
        let data = output.fileHandleForReading.readDataToEndOfFile()
        check.waitUntilExit()
        let message = String(decoding: data, as: UTF8.self)
        guard check.terminationStatus == 0 else {
            let detail = message.trimmingCharacters(in: .whitespacesAndNewlines)
            throw NSError(domain: "QuestFile", code: Int(check.terminationStatus), userInfo: [
                NSLocalizedDescriptionKey: detail.isEmpty ? "fgo が終了コード \(check.terminationStatus) で停止しました。" : detail
            ])
        }
        return message
    }

    static func addingDiagnostics(to text: String, root: URL) throws -> String {
        try adding("diagnostic_frames: 20\n", to: text, root: root)
    }

    static func addingNotes(to text: String, root: URL) throws -> String {
        try adding("notes: |-\n", to: text, root: root)
    }

    private static func adding(_ field: String, to text: String, root: URL) throws -> String {
        let draft = text + (text.hasSuffix("\n") ? "" : "\n") + field
        _ = try validate(draft, root: root)
        return draft
    }

    static func saveCopy(_ text: String, to file: URL, root: URL) throws {
        _ = try validate(text, root: root)
        try Data(text.utf8).write(to: file, options: .withoutOverwriting)
    }
}

struct QuestEditor: View {
    let root: URL
    let original: URL
    @State var text: String
    @State private var message = "変更は別名で保存します。実行中の周回には反映しません。"
    @State private var failed = false
    @State private var showNotes = false
    @State private var notePreview = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(original.lastPathComponent).font(.headline)
            TextEditor(text: $text).font(.system(.body, design: .monospaced))
                .autocorrectionDisabled()
                .onChange(of: text) {
                    failed = false
                    message = "未検証の編集があります"
                }
            Text(message).foregroundColor(failed ? .red : .secondary).textSelection(.enabled)
            HStack {
                Text("画像と端末は検査対象外です").font(.caption)
                Spacer()
                Menu("クエストメモ") {
                    Button("メモを確認…") {
                        do {
                            notePreview = try QuestFile.notes(text, root: root)
                            showNotes = true
                        } catch { report(error) }
                    }
                    Button("YAMLにメモ欄を追加") {
                        do { text = try QuestFile.addingNotes(to: text, root: root) }
                        catch { report(error) }
                    }
                }.fixedSize()
                Button("診断画像の設定を追加") {
                    do { text = try QuestFile.addingDiagnostics(to: text, root: root) }
                    catch { report(error) }
                }.help("別名で保存して実行したときだけ、確認済みの戦闘画像を保存します。値はYAMLで変更できます。")
                Button("設定を検証") {
                    do {
                        message = try QuestFile.validate(text, root: root)
                        failed = false
                    } catch { report(error) }
                }
                Button("別名で保存…") {
                    let save = NSSavePanel()
                    save.allowedContentTypes = [.yaml]
                    save.directoryURL = original.deletingLastPathComponent()
                    save.nameFieldStringValue = original.deletingPathExtension().lastPathComponent + "-copy.yaml"
                    guard save.runModal() == .OK, let url = save.url else { return }
                    do {
                        try QuestFile.saveCopy(text, to: url, root: root)
                        message = "検証して保存しました  " + url.path
                        failed = false
                    } catch { report(error) }
                }.keyboardShortcut("s")
            }
        }
        .padding()
        .frame(minWidth: 680, minHeight: 420)
        .sheet(isPresented: $showNotes) {
            VStack(alignment: .leading, spacing: 12) {
                Text("クエストメモ").font(.title2.bold())
                ScrollView {
                    Text(notePreview.isEmpty ? "メモは空です。" : notePreview)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                }
                Button("閉じる") { showNotes = false }.keyboardShortcut(.cancelAction)
            }
            .padding(20)
            .frame(width: 550, height: 330)
        }
    }

    private func report(_ error: Error) {
        message = error.localizedDescription
        failed = true
    }

    static func open(root: URL) {
        let panel = NSOpenPanel()
        panel.directoryURL = root.appendingPathComponent("examples")
        panel.allowedContentTypes = [.yaml]
        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let view = QuestEditor(root: root, original: url, text: try String(contentsOf: url, encoding: .utf8))
            let window = NSWindow(contentViewController: NSHostingController(rootView: view))
            window.isReleasedWhenClosed = true
            window.title = "周回設定"
            window.setContentSize(NSSize(width: 700, height: 620))
            window.center()
            window.makeKeyAndOrderFront(nil)
        } catch { NSAlert(error: error).runModal() }
    }
}

struct TurnImporter: View {
    let root: URL
    @State private var command = ""
    @State private var preview: Result<String, Error>?
    @State private var copyStatus: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("FGAコマンドから周回YAMLを作成").font(.headline)
            Text("FGA設定の skillCommand の値を貼り付けてください。")
            TextEditor(text: Binding(get: { command }, set: {
                command = $0
                preview = nil
                copyStatus = nil
            }))
            .font(.system(.body, design: .monospaced))
            .autocorrectionDisabled()
            .accessibilityLabel("FGAの skillCommand")
            .frame(height: 72)

            HStack {
                Button("YAMLをプレビュー") {
                    preview = Result { try QuestFile.importTurns(command, root: root) }
                    copyStatus = nil
                }
                if let copyStatus {
                    Text(copyStatus).foregroundStyle(.secondary)
                }
                Spacer()
                if case .success(let yaml) = preview {
                    Button("turns をコピー") {
                        let clipboard = NSPasteboard.general
                        clipboard.clearContents()
                        copyStatus = clipboard.setString(yaml, forType: .string)
                            ? "コピーしました" : "クリップボードにコピーできませんでした"
                    }
                }
            }

            if case .failure(let error) = preview {
                Text(error.localizedDescription).foregroundStyle(.red).textSelection(.enabled)
            }
            if case .success(let yaml) = preview {
                Text("対象の周回YAMLで既存の turns ブロック全体を貼り替え、編成に合っているか確認してください。")
                ScrollView {
                    Text(yaml).font(.system(.body, design: .monospaced))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(20)
        .frame(minWidth: 580, minHeight: 390)
    }

    static func open(root: URL) {
        let window = NSWindow(contentViewController: NSHostingController(rootView: TurnImporter(root: root)))
        window.isReleasedWhenClosed = true
        window.title = "FGAコマンドの取り込み"
        window.setContentSize(NSSize(width: 630, height: 470))
        window.center()
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
    }
}
