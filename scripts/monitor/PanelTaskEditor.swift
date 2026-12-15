import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum PanelTaskFile {
    enum Failure: LocalizedError {
        case differentDirectory
        case invalid(String)

        var errorDescription: String? {
            switch self {
            case .differentDirectory:
                return "画像への相対パスを保つため、元のYAMLと同じフォルダに保存してください。"
            case .invalid(let message):
                return message.isEmpty ? "YAMLを検証できませんでした。" : message
            }
        }
    }

    static func validate(_ text: String, root: URL, original: URL) throws -> String {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: directory) }
        let draft = directory.appendingPathComponent("draft.yaml")
        try Data(text.utf8).write(to: draft, options: .withoutOverwriting)
        let input = try FileHandle(forReadingFrom: draft)
        defer { try? input.close() }

        let process = Process()
        let output = Pipe()
        process.executableURL = root.appendingPathComponent("target/debug/panel-action")
        process.currentDirectoryURL = root
        process.arguments = [original.path, "--validate-stdin"]
        process.standardInput = input
        process.standardOutput = output
        process.standardError = output
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        let message = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        guard process.terminationStatus == 0 else { throw Failure.invalid(message) }
        return message
    }

    static func saveCopy(_ text: String, root: URL, original: URL, to destination: URL) throws {
        let base = original.deletingLastPathComponent().resolvingSymlinksInPath()
        let parent = destination.deletingLastPathComponent().resolvingSymlinksInPath()
        guard base == parent else { throw Failure.differentDirectory }
        _ = try validate(text, root: root, original: original)
        try Data(text.utf8).write(to: destination, options: .withoutOverwriting)
    }
}

struct PanelTaskEditor: View {
    let root: URL
    let original: URL

    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var retained = ""
    @State private var discard = false
    @State private var message = ""
    @State private var loaded = false
    @State private var working = false
    @State private var failed = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("周回外の操作YAML").font(.title2.bold())
            Text(original.path).foregroundStyle(.secondary).textSelection(.enabled)
            TextEditor(text: $text)
                .font(.system(.body, design: .monospaced))
                .autocorrectionDisabled()
                .disabled(!loaded || working)
                .onChange(of: text) {
                    failed = false
                    message = "変更を検証できます。"
                }
            Text("YAMLと参照画像を検証します。保存先は元のYAMLと同じフォルダです。")
                .font(.caption).foregroundStyle(.secondary)
            if !message.isEmpty {
                Text(message).foregroundStyle(failed ? .red : .secondary).textSelection(.enabled)
            }
            HStack {
                Button("閉じる") {
                    if text == retained { dismiss() }
                    else { discard = true }
                }
                .keyboardShortcut(.cancelAction)
                .disabled(working)
                Spacer()
                if working { ProgressView().controlSize(.small) }
                Button("設定を検証") { verify() }.disabled(!loaded || working)
                Button("別名で保存…", action: chooseDestination)
                    .buttonStyle(.borderedProminent)
                    .disabled(!loaded || working)
            }
        }
        .padding(20)
        .frame(minWidth: 650, minHeight: 490)
        .interactiveDismissDisabled(working || text != retained)
        .confirmationDialog("未保存の変更を破棄しますか？", isPresented: $discard, titleVisibility: .visible) {
            Button("変更を破棄", role: .destructive) { dismiss() }
        }
        .task {
            do {
                text = try String(contentsOf: original, encoding: .utf8)
                retained = text
                loaded = true
            } catch {
                message = error.localizedDescription
                failed = true
            }
        }
    }

    @MainActor
    private func chooseDestination() {
        let picker = NSSavePanel()
        picker.allowedContentTypes = [.yaml]
        picker.directoryURL = original.deletingLastPathComponent()
        picker.nameFieldStringValue = original.deletingPathExtension().lastPathComponent + "-copy.yaml"
        if picker.runModal() == .OK, let destination = picker.url {
            verify(saveTo: destination)
        }
    }

    @MainActor
    private func verify(saveTo destination: URL? = nil) {
        let draft = text
        let root = root
        let original = original
        working = true
        failed = false
        message = "YAMLと参照画像を検証中"
        Task {
            let result = await Task.detached {
                Result {
                    if let destination {
                        try PanelTaskFile.saveCopy(draft, root: root, original: original, to: destination)
                        return "検証して別名で保存しました。\n\(destination.path)"
                    }
                    return try PanelTaskFile.validate(draft, root: root, original: original)
                }
            }.value
            do {
                message = try result.get()
                if destination != nil { retained = draft }
            } catch {
                message = error.localizedDescription
                failed = true
            }
            working = false
        }
    }
}
