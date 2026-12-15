import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum QuestServer: String, CaseIterable, Identifiable {
    case jp, cn, tw, en, kr

    var id: Self { self }
    var title: String {
        switch self {
        case .jp: return "日本版（JP）"
        case .cn: return "中国大陸版（CN）"
        case .tw: return "繁体字版（TW）"
        case .en: return "英語版（EN・手本要登録）"
        case .kr: return "韓国版（KR・手本要登録）"
        }
    }
}

struct VisibleQuestServers: RawRepresentable {
    static let key = "monitor.visibleQuestServers"
    static let initial = Self(rawValue: QuestServer.jp.rawValue)
    private(set) var servers: [QuestServer]

    init(rawValue: String) {
        let codes = rawValue.split(separator: ",")
        let known = QuestServer.allCases.filter { codes.contains(Substring($0.rawValue)) }
        servers = known.isEmpty ? [.jp] : known
    }

    var rawValue: String { servers.map(\.rawValue).joined(separator: ",") }

    mutating func set(_ server: QuestServer, visible: Bool) {
        var updated = Set(servers)
        if visible { updated.insert(server) } else { updated.remove(server) }
        if !updated.isEmpty { servers = QuestServer.allCases.filter { updated.contains($0) } }
    }
}

enum QuestSimilarityField: String, CaseIterable, Identifiable {
    case minimum, mlb
    case stageCounter = "stage_counter"
    case npCardType = "np_card_type"
    case npCardDetection = "np_card_detection"

    var id: Self { self }
    var title: String {
        switch self {
        case .minimum: return "全体の最低しきい値"
        case .mlb: return "最大解放の印"
        case .stageCounter: return "Wave番号"
        case .npCardType: return "宝具カードの色（ミラーリング）"
        case .npCardDetection: return "宝具カードの検出"
        }
    }
}

private struct SimilarityBlock {
    private struct Entry {
        let line: Int
        let valueRange: Range<String.Index>
        let value: Int
    }

    private static let headerPattern = try! NSRegularExpression(
        pattern: #"^similarity[ \t]*:[ \t]*(?:#[^\r\n]*)?$"#
    )
    private static let fieldPattern = try! NSRegularExpression(
        pattern: #"^( +)([a-z_]+)[ \t]*:[ \t]+([0-9]+)(?:[ \t]+#[^\r\n]*)?[ \t]*$"#
    )
    static let unsupported = CocoaError(.fileReadCorruptFile, userInfo: [
        NSLocalizedDescriptionKey: "この similarity 欄はYAML上で直接編集し、設定を検証してください。"
    ])

    private let text: String
    private let lines: [Substring]
    private let header: Int?
    private let entries: [QuestSimilarityField: Entry]
    private let indent: String

    init(_ text: String) throws {
        self.text = text
        let lines = text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        self.lines = lines
        let headers = lines.indices.filter { index in
            let line = lines[index]
            return Self.headerPattern.firstMatch(in: text, range: NSRange(line.startIndex..<line.endIndex, in: text)) != nil
        }
        guard headers.count <= 1 else { throw Self.unsupported }
        header = headers.first
        var entries: [QuestSimilarityField: Entry] = [:]
        var indent: String?
        if let header {
            for index in lines.indices.dropFirst(header + 1) {
                let line = lines[index]
                let trimmed = line.trimmingCharacters(in: .whitespaces)
                if trimmed.isEmpty || trimmed.hasPrefix("#") { continue }
                guard line.first == " " || line.first == "\t" else { break }
                guard let match = Self.fieldPattern.firstMatch(in: text, range: NSRange(line.startIndex..<line.endIndex, in: text)),
                      let indentRange = Range(match.range(at: 1), in: text),
                      let keyRange = Range(match.range(at: 2), in: text),
                      let valueRange = Range(match.range(at: 3), in: text),
                      let field = QuestSimilarityField(rawValue: String(text[keyRange])),
                      let value = Int(text[valueRange]), (1...100).contains(value),
                      entries[field] == nil else { throw Self.unsupported }
                let spaces = String(text[indentRange])
                guard indent == nil || indent == spaces else { throw Self.unsupported }
                indent = spaces
                entries[field] = Entry(line: index, valueRange: valueRange, value: value)
            }
        }
        self.entries = entries
        self.indent = indent ?? "  "
    }

    var values: [QuestSimilarityField: Int] { entries.mapValues(\.value) }

    func verifyTopLevel(root: URL) throws {
        guard let header else {
            do {
                _ = try QuestFile.validate(appending("similarity: {}"), root: root)
            } catch {
                throw Self.unsupported
            }
            return
        }

        let marker = "__fgo_monitor_similarity_probe__"
        let start = lines[header].startIndex
        let key = start..<text.index(start, offsetBy: "similarity".count)
        do {
            _ = try QuestFile.validate(text.replacingCharacters(in: key, with: marker), root: root)
        } catch where error.localizedDescription.contains("unknown field `\(marker)`") {
            return
        }
        throw Self.unsupported
    }

    private var newline: String {
        text.first(where: \.isNewline).map(String.init) ?? "\n"
    }

    private func appending(_ block: String) -> String {
        text + (text.isEmpty || text.last?.isNewline == true ? "" : newline) + block + newline
    }

    func editing(_ values: [QuestSimilarityField: Int]) -> String {
        let added = QuestSimilarityField.allCases.compactMap { field -> String? in
            guard let value = values[field], entries[field] == nil else { return nil }
            return "\(indent)\(field.rawValue): \(value)"
        }
        guard let header else {
            return added.isEmpty ? text : appending((["similarity:"] + added).joined(separator: newline))
        }
        var replacements: [Int: String] = [:]
        for (field, entry) in entries {
            let line = lines[entry.line]
            if let value = values[field] {
                if value != entry.value {
                    replacements[entry.line] = String(text[line.startIndex..<entry.valueRange.lowerBound])
                        + String(value) + String(text[entry.valueRange.upperBound..<line.endIndex])
                }
            } else {
                replacements[entry.line] = comment(on: line)
            }
        }
        if values.isEmpty { replacements[header] = comment(on: lines[header]) }
        let insertion = entries.values.map(\.line).max() ?? header
        var draft = ""
        for (index, line) in lines.enumerated() {
            let replacement = replacements[index]
            if replacement != "" {
                draft += replacement ?? String(line)
                if line.endIndex < text.endIndex { draft.append(text[line.endIndex]) }
            }
            if index == insertion && !added.isEmpty {
                if draft.last?.isNewline != true { draft += newline }
                draft += added.joined(separator: newline) + newline
            }
        }
        return draft
    }

    private func comment(on line: Substring) -> String {
        guard let start = line.firstIndex(of: "#") else { return "" }
        return String(line.prefix(while: { $0 == " " })) + String(line[start...])
    }
}

enum QuestFile {
    private static let serverLine: NSRegularExpression = {
        let codes = QuestServer.allCases.map(\.rawValue).joined(separator: "|")
        return try! NSRegularExpression(
            pattern: #"(?m)^server[ \t]*:[ \t]+(['"]?)(\#(codes))\1(?:[ \t]+#[^\r\n]*)?[ \t]*\r?$"#
        )
    }()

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

    private static func similarityBlock(_ text: String, root: URL) throws -> SimilarityBlock {
        _ = try validate(text, root: root)
        let block = try SimilarityBlock(text)
        try block.verifyTopLevel(root: root)
        return block
    }

    static func similarity(_ text: String, root: URL) throws -> [QuestSimilarityField: Int] {
        try similarityBlock(text, root: root).values
    }

    static func settingSimilarity(_ values: [QuestSimilarityField: Int], in text: String, root: URL) throws -> String {
        guard values.values.allSatisfy({ (1...100).contains($0) }) else {
            throw NSError(domain: "QuestFile", code: 2, userInfo: [
                NSLocalizedDescriptionKey: "認識しきい値は1〜100で指定してください。"
            ])
        }
        let draft = try similarityBlock(text, root: root).editing(values)
        _ = try validate(draft, root: root)
        return draft
    }

    static func newDraft(server: QuestServer) -> String {
        """
        version: 1
        server: \(server.rawValue)
        quest: クエスト名
        party: 編成名
        runs: 1
        confirm_departure: true
        support: {}
        turns: [{wave: 1, actions: []}]

        """
    }

    static func settingServer(_ server: QuestServer, in text: String, root: URL) throws -> String {
        _ = try validate(text, root: root)
        let matches = serverLine.matches(in: text, range: NSRange(text.startIndex..., in: text))
        let unsupported = CocoaError(.fileReadCorruptFile, userInfo: [
            NSLocalizedDescriptionKey: "サーバー欄を自動で編集できません。YAMLの server を直接編集し、設定を検証してください。"
        ])
        if matches.isEmpty {
            do {
                return try adding("server: \(server.rawValue)\n", to: text, root: root)
            } catch {
                throw unsupported
            }
        }
        guard matches.count == 1, let range = Range(matches[0].range(at: 2), in: text) else {
            throw unsupported
        }
        let marker = "__fgo_monitor_server_probe__"
        // Let the CLI distinguish the actual server field from text inside a YAML scalar.
        do {
            _ = try validate(text.replacingCharacters(in: range, with: marker), root: root)
        } catch where error.localizedDescription.contains("server: unknown variant `\(marker)`") {
            let draft = text.replacingCharacters(in: range, with: server.rawValue)
            _ = try validate(draft, root: root)
            return draft
        }
        throw unsupported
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
    let original: URL?
    @State var text: String
    @AppStorage(VisibleQuestServers.key) private var visibleServers = VisibleQuestServers.initial
    @State private var message = "新しいファイルとして保存します。"
    @State private var failed = false
    @State private var showNotes = false
    @State private var notePreview = ""
    @State private var showSimilarity = false
    @State private var similarityInputs: [QuestSimilarityField: String] = [:]
    @State private var similarityError = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(original?.lastPathComponent ?? "新しい周回設定").font(.headline)
                Spacer()
                Button("認識しきい値…") {
                    do {
                        similarityInputs = try QuestFile.similarity(text, root: root).mapValues(String.init)
                        similarityError = ""
                        showSimilarity = true
                    } catch { report(error) }
                }
                Menu("サーバーを指定") {
                    ForEach(visibleServers.servers) { server in
                        Button(server.title) {
                            do { text = try QuestFile.settingServer(server, in: text, root: root) }
                            catch { report(error) }
                        }
                    }
                }.fixedSize()
            }
            TextEditor(text: $text).font(.system(.body, design: .monospaced))
                .autocorrectionDisabled()
                .onChange(of: text) {
                    failed = false
                    message = "保存前の編集があります"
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
                Button(original == nil ? "保存…" : "別名で保存…") {
                    let save = NSSavePanel()
                    save.allowedContentTypes = [.yaml]
                    save.directoryURL = original?.deletingLastPathComponent() ?? root
                    save.nameFieldStringValue = original.map { $0.deletingPathExtension().lastPathComponent + "-copy.yaml" }
                        ?? "new-quest.yaml"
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
        .sheet(isPresented: $showSimilarity) {
            VStack(alignment: .leading, spacing: 12) {
                Text("認識しきい値").font(.title2.bold())
                Text("1〜100%。空欄は個別指定を省略します。標準値、全体の最低値、個別指定のうち最も厳しい値を使います。")
                    .fixedSize(horizontal: false, vertical: true)
                Grid(alignment: .leading, horizontalSpacing: 20, verticalSpacing: 7) {
                    ForEach(QuestSimilarityField.allCases) { field in
                        GridRow {
                            Text(field.title)
                            TextField("標準", text: Binding(
                                get: { similarityInputs[field, default: ""] },
                                set: { similarityInputs[field] = $0 }
                            ))
                            .accessibilityLabel(field.title)
                        }
                    }
                }
                if !similarityError.isEmpty {
                    Text(similarityError).foregroundStyle(.red).textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack {
                    Spacer()
                    Button("キャンセル") { showSimilarity = false }.keyboardShortcut(.cancelAction)
                    Button("YAMLに反映", action: applySimilarity).keyboardShortcut(.defaultAction)
                }
            }
            .padding(20)
            .frame(width: 470)
        }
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

    private func applySimilarity() {
        var values: [QuestSimilarityField: Int] = [:]
        for field in QuestSimilarityField.allCases {
            let entry = similarityInputs[field, default: ""].trimmingCharacters(in: .whitespaces)
            if entry.isEmpty { continue }
            guard let value = Int(entry), (1...100).contains(value) else {
                similarityError = "\(field.title)は1〜100の整数で指定してください。"
                return
            }
            values[field] = value
        }
        do {
            text = try QuestFile.settingSimilarity(values, in: text, root: root)
            showSimilarity = false
        } catch {
            similarityError = error.localizedDescription
        }
    }

    static func open(root: URL) {
        let panel = NSOpenPanel()
        panel.directoryURL = root.appendingPathComponent("examples")
        panel.allowedContentTypes = [.yaml]
        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            show(root: root, original: url, text: try String(contentsOf: url, encoding: .utf8))
        } catch { NSAlert(error: error).runModal() }
    }

    static func create(root: URL, server: QuestServer) {
        show(root: root, original: nil, text: QuestFile.newDraft(server: server))
    }

    private static func show(root: URL, original: URL?, text: String) {
        let view = QuestEditor(root: root, original: original, text: text)
        let window = NSWindow(contentViewController: NSHostingController(rootView: view))
        window.isReleasedWhenClosed = true
        window.title = "周回設定"
        window.setContentSize(NSSize(width: 700, height: 620))
        window.center()
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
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
