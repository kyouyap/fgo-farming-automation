import SwiftUI

struct QuestTurnHistory: Identifiable {
    enum Edit {
        case insert, duplicate, delete, appendWave, duplicateAsWave
        case replace(wave: Int, body: String)
    }

    enum Failure: String, LocalizedError {
        case layout = "ターン履歴では turns をブロック形式で記述し、各ターンを - wave: 番号 で始めてください。YAMLで直接編集できます。"
        case anchor = "このターンにはYAMLアンカーがあります。参照先を確認し、YAMLで直接編集してください。"
        case lastTurn = "周回設定には少なくとも1ターンが必要です。"
        case wave = "Waveは1〜255で指定してください。"
        case body = "ターン本文には wave 行の下のYAMLだけを入れ、字下げを保ってください。"

        var errorDescription: String? { rawValue }
    }

    struct Turn: Identifiable {
        let id: Int
        let wave, number: Int
        fileprivate let range, waveRange, bodyRange: Range<String.Index>
        let hasAnchor: Bool

        var title: String { "Wave \(wave) · ターン \(number)" }
    }

    private struct Start {
        let line, body: String.Index
        let wave: Int
        let waveRange: Range<String.Index>
    }

    private static let heading = try! NSRegularExpression(pattern: #"^turns[ ]*:[ \t]*(?:#.*)?$"#)
    private static let start = try! NSRegularExpression(pattern: #"^([ ]*)-[ ]+wave[ ]*:[ ]+([0-9]+)(?:[ \t]+#.*)?[ \t]*$"#)
    private static let anchor = try! NSRegularExpression(pattern: #"(?:^|[\s\[\]{},:])&[^\s\[\]{},]+"#)
    private static let validatedCount = try! NSRegularExpression(pattern: #" / 設定したターン数 ([0-9]+) / AP上限 "#)

    let id = UUID()
    let yaml: String
    let turns: [Turn]
    private let indent: String
    private let newline: String

    static func open(_ yaml: String, root: URL) throws -> Self {
        let report = try QuestFile.validate(yaml, root: root)
        let history = try Self(yaml)
        try history.verifyCount(in: report)
        // Prove that the identified sequence is the top-level turns field.
        for position in Set([0, history.turns.count - 1]) {
            try history.verifyTurn(position, root: root)
        }
        return history
    }

    private init(_ yaml: String) throws {
        self.yaml = yaml
        let lines = yaml.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        let headers = lines.indices.filter {
            let line = lines[$0]
            return Self.heading.firstMatch(in: yaml, range: NSRange(line.startIndex..<line.endIndex, in: yaml)) != nil
        }
        guard headers.count == 1, let header = headers.first else { throw Failure.layout }
        newline = lines[header].endIndex < yaml.endIndex ? String(yaml[lines[header].endIndex]) : "\n"

        var parsed: [Turn] = []
        var prefix: String?
        var active: Start?
        var end: String.Index?
        func append(_ current: Start, through end: String.Index) {
            let last = parsed.last
            let number = last?.wave == current.wave ? (last?.number ?? 0) + 1 : 1
            let span = current.line..<end
            parsed.append(Turn(id: parsed.count, wave: current.wave, number: number,
                               range: span, waveRange: current.waveRange, bodyRange: current.body..<end,
                               hasAnchor: Self.containsAnchor(String(yaml[span]))))
        }

        for line in lines.dropFirst(header + 1) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty || trimmed.hasPrefix("#") { continue }
            let spaces = line.prefix(while: { $0 == " " })
            if let prefix, spaces.count < prefix.count || (prefix.isEmpty && spaces.isEmpty && !trimmed.hasPrefix("-")) { break }
            let last = line.endIndex < yaml.endIndex ? yaml.index(after: line.endIndex) : line.endIndex
            if prefix.map({ spaces == $0 }) ?? true {
                guard let match = Self.start.firstMatch(in: yaml, range: NSRange(line.startIndex..<line.endIndex, in: yaml)),
                      let waveRange = Range(match.range(at: 2), in: yaml),
                      let wave = Int(yaml[waveRange]), (1...255).contains(wave) else { throw Failure.layout }
                if let active, let end { append(active, through: end) }
                prefix = String(spaces)
                active = Start(line: line.startIndex, body: last, wave: wave, waveRange: waveRange)
            }
            end = last
        }
        if let active, let end { append(active, through: end) }
        guard let prefix, !parsed.isEmpty else { throw Failure.layout }
        indent = prefix
        turns = parsed
    }

    func body(at index: Int) -> String {
        String(yaml[turns[index].bodyRange])
    }

    private static func containsAnchor(_ yaml: String) -> Bool {
        anchor.firstMatch(in: yaml, range: NSRange(yaml.startIndex..., in: yaml)) != nil
    }

    private func verifyCount(in report: String) throws {
        let range = NSRange(report.startIndex..., in: report)
        guard let match = Self.validatedCount.matches(in: report, range: range).last,
              let digits = Range(match.range(at: 1), in: report),
              Int(report[digits]) == turns.count else { throw Failure.layout }
    }

    private func verifyTurn(_ position: Int, root: URL) throws {
        let draft = yaml.replacingCharacters(in: turns[position].waveRange, with: "fgo_monitor_turn_probe")
        do {
            _ = try QuestFile.validate(draft, root: root)
        } catch where error.localizedDescription.contains("turns[\(position)].wave: invalid type: string \"fgo_monitor_turn_probe\"") {
            return
        } catch {
            throw Failure.layout
        }
        throw Failure.layout
    }

    fileprivate func applying(_ edit: Edit, to index: Int, root: URL) throws -> (Self, Int) {
        try verifyTurn(index, root: root)
        let turn = turns[index]
        var nextIndex = index
        let draft: String
        let count: Int
        switch edit {
        case .insert:
            draft = yaml.replacingCharacters(in: turn.range.lowerBound..<turn.range.lowerBound, with: blank(turn.wave))
            count = turns.count + 1
        case .duplicate:
            guard !turn.hasAnchor else { throw Failure.anchor }
            let original = String(yaml[turn.range])
            let copy = original.last?.isNewline == true ? original : original + newline
            draft = yaml.replacingCharacters(in: turn.range.lowerBound..<turn.range.lowerBound, with: copy)
            count = turns.count + 1
        case .delete:
            guard turns.count > 1 else { throw Failure.lastTurn }
            guard !turn.hasAnchor else { throw Failure.anchor }
            draft = yaml.replacingCharacters(in: turn.range, with: "")
            count = turns.count - 1
            nextIndex = min(index, count - 1)
        case .appendWave, .duplicateAsWave:
            let last = turns[turns.count - 1]
            guard last.wave < 255 else { throw Failure.wave }
            let added: String
            if case .duplicateAsWave = edit {
                guard !turn.hasAnchor else { throw Failure.anchor }
                added = replacingWave(in: turn, with: last.wave + 1)
            } else {
                added = blank(last.wave + 1)
            }
            let end = last.range.upperBound
            let separator = yaml[last.range].last?.isNewline == true ? "" : newline
            let terminator = added.last?.isNewline == false && end < yaml.endIndex ? newline : ""
            draft = yaml.replacingCharacters(in: end..<end, with: separator + added + terminator)
            nextIndex = turns.count
            count = turns.count + 1
        case .replace(let wave, let body):
            guard (1...255).contains(wave) else { throw Failure.wave }
            if body == self.body(at: index) {
                draft = yaml.replacingCharacters(in: turn.waveRange, with: String(wave))
            } else {
                guard !turn.hasAnchor, !Self.containsAnchor(body) else { throw Failure.anchor }
                guard body.split(whereSeparator: \.isNewline).allSatisfy({ line in
                    let content = line.trimmingCharacters(in: .whitespaces)
                    return content.isEmpty || content.hasPrefix("#")
                        || line.prefix(while: { $0 == " " }).count > indent.count
                }) else { throw Failure.body }
                let header = yaml[turn.range.lowerBound..<turn.waveRange.lowerBound] + String(wave)
                    + yaml[turn.waveRange.upperBound..<turn.bodyRange.lowerBound]
                let separator = turn.range.upperBound < yaml.endIndex && body.last?.isNewline == false ? newline : ""
                draft = yaml.replacingCharacters(in: turn.range, with: header + body + separator)
            }
            count = turns.count
        }
        let report = try QuestFile.validate(draft, root: root)
        let history = try Self(draft)
        guard history.turns.count == count else { throw Failure.layout }
        try history.verifyCount(in: report)
        try history.verifyTurn(nextIndex, root: root)
        return (history, nextIndex)
    }

    private func replacingWave(in turn: Turn, with wave: Int) -> String {
        yaml[turn.range.lowerBound..<turn.waveRange.lowerBound] + String(wave)
            + yaml[turn.waveRange.upperBound..<turn.range.upperBound]
    }

    private func blank(_ wave: Int) -> String {
        "\(indent)- wave: \(wave)\(newline)\(indent)  actions: []\(newline)"
    }
}

struct QuestTurnDraft {
    private(set) var history: QuestTurnHistory
    private(set) var selected = 0
    private var previous: [(QuestTurnHistory, Int)] = []

    init(_ history: QuestTurnHistory) { self.history = history }

    var canUndo: Bool { !previous.isEmpty }

    mutating func select(_ index: Int) {
        guard history.turns.indices.contains(index) else { return }
        selected = index
    }

    mutating func apply(_ edit: QuestTurnHistory.Edit, root: URL) throws {
        let (updated, next) = try history.applying(edit, to: selected, root: root)
        guard !updated.yaml.utf8.elementsEqual(history.yaml.utf8) else { return }
        previous.append((history, selected))
        (history, selected) = (updated, next)
    }

    mutating func undo() {
        if let prior = previous.popLast() { (history, selected) = prior }
    }
}

struct QuestTurnEditor: View {
    let root: URL
    let onApply: (String) -> Void
    @State private var draft: QuestTurnDraft
    @State private var wave: Int
    @State private var turnYAML: String
    @State private var error = ""
    @Environment(\.dismiss) private var dismiss

    init(root: URL, history: QuestTurnHistory, onApply: @escaping (String) -> Void) {
        self.root = root
        self.onApply = onApply
        _draft = State(initialValue: QuestTurnDraft(history))
        _wave = State(initialValue: history.turns[0].wave)
        _turnYAML = State(initialValue: history.body(at: 0))
    }

    private var turn: QuestTurnHistory.Turn { draft.history.turns[draft.selected] }
    private var dirty: Bool { wave != turn.wave || turnYAML != draft.history.body(at: draft.selected) }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("ターン履歴").font(.title2.bold())
            HSplitView {
                List(draft.history.turns, selection: Binding<Int?>(
                    get: { draft.selected },
                    set: { index in
                        guard !dirty, let index else { return }
                        draft.select(index)
                        reload()
                    }
                )) { entry in
                    Text(entry.title).tag(entry.id)
                }
                .disabled(dirty)
                .frame(minWidth: 185, idealWidth: 210)
                VStack(alignment: .leading, spacing: 8) {
                    Text(turn.title).font(.headline)
                    Stepper("Wave \(wave)", value: $wave, in: 1...255)
                    Text("このターンのYAML").font(.caption)
                    TextEditor(text: $turnYAML)
                        .font(.system(.body, design: .monospaced))
                        .autocorrectionDisabled()
                        .disabled(turn.hasAnchor)
                    if turn.hasAnchor {
                        Text("参照に使うアンカーがあります。本文・複製・削除はYAMLで編集できます。")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    if dirty {
                        HStack {
                            Button("このターンの変更を破棄", action: reload)
                            Button("このターンに反映") { apply(.replace(wave: wave, body: turnYAML)) }
                        }
                    }
                }
                .padding(.leading, 8)
                .frame(minWidth: 440)
            }
            HStack {
                Button("前に挿入") { apply(.insert) }
                Menu("複製") {
                    Button("同じWaveに複製") { apply(.duplicate) }
                    Button("最後に新しいWaveとして複製") { apply(.duplicateAsWave) }
                }
                .disabled(turn.hasAnchor)
                Button("削除", role: .destructive) { apply(.delete) }
                    .disabled(turn.hasAnchor || draft.history.turns.count == 1)
                Button("最後にWaveを追加") { apply(.appendWave) }
                Spacer()
                Button("元に戻す") { draft.undo(); reload() }.disabled(!draft.canUndo)
            }
            .disabled(dirty)
            if !error.isEmpty {
                Text(error).foregroundStyle(.red).textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                Button("キャンセル") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("YAMLに反映") {
                    onApply(draft.history.yaml)
                    dismiss()
                }
                .disabled(dirty)
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(minWidth: 690, minHeight: 460)
    }

    private func apply(_ edit: QuestTurnHistory.Edit) {
        do {
            try draft.apply(edit, root: root)
            reload()
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func reload() {
        wave = turn.wave
        turnYAML = draft.history.body(at: draft.selected)
        error = ""
    }
}
