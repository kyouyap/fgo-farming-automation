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

enum QuestRecordingMode: String, CaseIterable, Identifiable {
    case off, first, latest, fullRun

    var id: Self { self }
    var title: String {
        switch self {
        case .off: return "録画しない"
        case .first: return "最初の60秒"
        case .latest: return "最後の60秒"
        case .fullRun: return "全画面（1分ごとに保存、最大1時間）"
        }
    }
}

enum QuestApple: String, CaseIterable, Identifiable {
    case bronze, blue, silver, gold, quartz

    static var apples: [Self] { allCases.filter { $0 != .quartz } }

    var id: Self { self }
    var title: String {
        switch self {
        case .bronze: return "赤銅"
        case .blue: return "青銅"
        case .silver: return "白銀"
        case .gold: return "黄金"
        case .quartz: return "聖晶石"
        }
    }
}

struct QuestApplePreferences {
    let defaults: UserDefaults

    func remembered(for server: QuestServer) -> QuestApple? {
        let remembered = defaults.string(forKey: key(for: server)).flatMap(QuestApple.init(rawValue:))
        return remembered == .quartz ? nil : remembered
    }

    func remember(_ apple: QuestApple, for server: QuestServer) {
        if apple != .quartz { defaults.set(apple.rawValue, forKey: key(for: server)) }
    }

    private func key(for server: QuestServer) -> String {
        "monitor.rememberedApple.\(server.rawValue)"
    }
}

struct QuestQuartzPreferences {
    let defaults: UserDefaults

    func visible(for server: QuestServer) -> Bool {
        defaults.bool(forKey: key("visible", server))
    }

    func setVisible(_ visible: Bool, for server: QuestServer) {
        defaults.set(visible, forKey: key("visible", server))
    }

    func rememberedLimit(for server: QuestServer) -> UInt32? {
        let limit = UInt32(exactly: defaults.integer(forKey: key("limit", server)))
        return limit == 0 ? nil : limit
    }

    func rememberLimit(_ limit: UInt32, for server: QuestServer) {
        if limit > 0 { defaults.set(Int(limit), forKey: key("limit", server)) }
    }

    private func key(_ property: String, _ server: QuestServer) -> String {
        "monitor.quartz.\(property).\(server.rawValue)"
    }
}

struct QuestAppleBudget: Equatable, Identifiable {
    let apple: QuestApple
    var limit: UInt32
    var batchMax: UInt32?

    var id: QuestApple { apple }

    var mapping: String {
        let batch = batchMax.map { ", batch_max: \($0)" } ?? ""
        return "{ type: \(apple.rawValue), limit: \(limit)\(batch) }"
    }
}

private struct AppleBudgetBlock {
    private struct Field {
        let key, value, suffix, prefix: String

        init(_ text: String) throws {
            let range = NSRange(text.startIndex..<text.endIndex, in: text)
            guard let match = AppleBudgetBlock.fieldPattern.firstMatch(in: text, range: range) else {
                throw AppleBudgetBlock.unsupported
            }
            func part(_ group: Int) -> String {
                Range(match.range(at: group), in: text).map { String(text[$0]) } ?? ""
            }
            prefix = part(1)
            key = part(2)
            value = part(3)
            suffix = part(4)
        }
    }

    private struct Row {
        let budget: QuestAppleBudget
        let fields: [Field]
        let raw, leading, trailing: String
        let isFlow: Bool

        init(raw: String, fields: [Field], leading: String, trailing: String = "", isFlow: Bool) throws {
            let kind = fields.filter { $0.key == "type" }
            let limits = fields.filter { $0.key == "limit" }
            let batches = fields.filter { $0.key == "batch_max" }
            guard kind.count == 1, let apple = QuestApple(rawValue: kind[0].value),
                  limits.count == 1, let limit = UInt32(limits[0].value),
                  batches.count <= 1, fields.count == 2 + batches.count else { throw AppleBudgetBlock.unsupported }
            let batch = batches.first.flatMap { UInt32($0.value) }
            guard batches.isEmpty || (batch ?? 0) > 0 else { throw AppleBudgetBlock.unsupported }
            budget = QuestAppleBudget(apple: apple, limit: limit, batchMax: batch)
            self.fields = fields
            self.raw = raw
            self.leading = leading
            self.trailing = trailing
            self.isFlow = isFlow
        }

        func editing(_ next: QuestAppleBudget, newline: String) -> String {
            guard budget != next else { return raw }
            var rows = fields.compactMap { field -> String? in
                switch field.key {
                case "limit":
                    return field.prefix + (budget.limit == next.limit ? field.value : String(next.limit)) + field.suffix
                case "batch_max":
                    if let batchMax = next.batchMax {
                        return field.prefix + (budget.batchMax == batchMax ? field.value : String(batchMax)) + field.suffix
                    }
                    if let comment = field.suffix.firstIndex(of: "#") {
                        return String(field.prefix.prefix(while: { $0 == " " })) + field.suffix[comment...]
                    }
                    return nil
                default:
                    return field.prefix + field.value + field.suffix
                }
            }
            if budget.batchMax == nil, let batchMax = next.batchMax {
                let indent = isFlow ? " " : String(repeating: " ", count: leading.count)
                rows.append("\(indent)batch_max: \(batchMax)")
            }
            return isFlow
                ? leading + "{" + rows.joined(separator: ",") + "}" + trailing
                : leading + rows.joined(separator: newline)
        }
    }

    private enum Layout {
        case absent
        case flow(Range<String.Index>, prefix: String, suffix: String)
        case block(Range<String.Index>, indent: String, afterHeaderColon: String.Index)
    }

    private static let headerPattern = try! NSRegularExpression(
        pattern: #"^apples[ \t]*:[ \t]*(\[[^\[\]\r\n]*\])?[ \t]*(?:#[^\r\n]*)?$"#
    )
    private static let mappingPattern = try! NSRegularExpression(pattern: #"\{[^{}\r\n]+\}"#)
    private static let itemPattern = try! NSRegularExpression(pattern: #"^( *)- (.+)$"#)
    private static let fieldPattern = try! NSRegularExpression(
        pattern: #"^([ \t]*(type|limit|batch_max)[ \t]*:[ \t]+)([a-z0-9]+)([ \t]*(?:#[^\r\n]*)?)$"#
    )
    private static let unsupported = CocoaError(.fileReadCorruptFile, userInfo: [
        NSLocalizedDescriptionKey: "この apples 欄はYAML上で直接編集し、設定を検証してください。"
    ])
    private let text: String
    private let layout: Layout
    private let rows: [Row]
    private let separators: [String]
    private let newline: String

    init(_ text: String, root: URL) throws {
        _ = try QuestFile.validate(text, root: root)
        self.text = text
        let newline = text.first(where: \.isNewline).map(String.init) ?? "\n"
        self.newline = newline
        let lines = text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        let headers = lines.enumerated().compactMap { index, line in
            Self.headerPattern.firstMatch(in: text, range: NSRange(line.startIndex..<line.endIndex, in: text))
                .map { (index, $0) }
        }
        guard headers.count <= 1 else { throw Self.unsupported }
        guard let (index, header) = headers.first else {
            do {
                let end = text.last?.isNewline == true ? "" : newline
                _ = try QuestFile.validate(text + end + "apples: []" + newline, root: root)
            } catch { throw Self.unsupported }
            layout = .absent
            rows = []
            separators = []
            return
        }
        let key = lines[index].startIndex
        let marker = "__fgo_monitor_apples_probe__"
        do {
            _ = try QuestFile.validate(text.replacingCharacters(in: key..<text.index(key, offsetBy: 6), with: marker), root: root)
            throw Self.unsupported
        } catch where error.localizedDescription.contains("unknown field `\(marker)`") {}

        if let flow = Range(header.range(at: 1), in: text) {
            let inner = text.index(after: flow.lowerBound)..<text.index(before: flow.upperBound)
            let slices = Self.mappingPattern.matches(in: text, range: NSRange(inner, in: text))
                .compactMap { Range($0.range, in: text) }
            var between: [String] = []
            for (a, b) in zip(slices, slices.dropFirst()) {
                let separator = String(text[a.upperBound..<b.lowerBound])
                guard separator.trimmingCharacters(in: .whitespaces) == "," else { throw Self.unsupported }
                between.append(separator)
            }
            let prefix = String(text[inner.lowerBound..<(slices.first?.lowerBound ?? inner.upperBound)])
            let suffix = slices.last.map { String(text[$0.upperBound..<inner.upperBound]) } ?? ""
            guard prefix.trimmingCharacters(in: .whitespaces).isEmpty,
                  suffix.trimmingCharacters(in: .whitespaces).isEmpty else { throw Self.unsupported }
            layout = .flow(inner, prefix: prefix, suffix: suffix)
            separators = between
            rows = try slices.map { try Self.flowRow(String(text[$0]), leading: "", trailing: "") }
        } else {
            var items: [Row] = []
            var ranges: [Range<String.Index>] = []
            var indent: String?
            var i = index + 1
            while i < lines.count {
                let line = lines[i]
                let trimmed = line.trimmingCharacters(in: .whitespaces)
                if trimmed.isEmpty || trimmed.hasPrefix("#") { i += 1; continue }
                guard let match = Self.itemPattern.firstMatch(in: text, range: NSRange(line.startIndex..<line.endIndex, in: text)),
                      let spaces = Range(match.range(at: 1), in: text),
                      let body = Range(match.range(at: 2), in: text) else {
                    if line.first?.isWhitespace == true { throw Self.unsupported }
                    break
                }
                let spacing = String(text[spaces])
                guard indent == nil || indent == spacing else { throw Self.unsupported }
                indent = spacing
                let leading = spacing + "- "
                let start = line.startIndex
                var end = line.endIndex
                i += 1
                if text[body].hasPrefix("{"),
                   let map = Self.mappingPattern.firstMatch(in: text, range: NSRange(body, in: text)),
                   let mapping = Range(map.range, in: text), mapping.lowerBound == body.lowerBound {
                    let trailing = String(text[mapping.upperBound..<body.upperBound])
                    let clean = trailing.trimmingCharacters(in: .whitespaces)
                    guard clean.isEmpty || clean.hasPrefix("#") else { throw Self.unsupported }
                    items.append(try Self.flowRow(String(text[mapping]), leading: leading, trailing: trailing))
                } else {
                    var fields = [try Field(String(text[body]))]
                    guard fields[0].key == "type" else { throw Self.unsupported }
                    let continuation = spacing + "  "
                    while i < lines.count, lines[i].hasPrefix(continuation),
                          !lines[i].trimmingCharacters(in: .whitespaces).hasPrefix("#"),
                          !lines[i].trimmingCharacters(in: .whitespaces).isEmpty {
                        let field = try Field(String(lines[i]))
                        guard field.prefix.prefix(while: { $0 == " " }) == continuation else { throw Self.unsupported }
                        fields.append(field)
                        end = lines[i].endIndex
                        i += 1
                    }
                    items.append(try Row(raw: String(text[start..<end]), fields: fields, leading: leading, isFlow: false))
                }
                ranges.append(start..<end)
            }
            guard let first = ranges.first, let last = ranges.last, let indent else { throw Self.unsupported }
            guard let colon = lines[index].firstIndex(of: ":") else { throw Self.unsupported }
            layout = .block(first.lowerBound..<last.upperBound, indent: indent, afterHeaderColon: text.index(after: colon))
            rows = items
            separators = zip(ranges, ranges.dropFirst()).map { String(text[$0.upperBound..<$1.lowerBound]) }
        }
        guard Set(rows.map(\.budget.apple)).count == rows.count else { throw Self.unsupported }
    }

    var budgets: [QuestAppleBudget] { rows.map(\.budget) }

    private static func flowRow(_ mapping: String, leading: String, trailing: String) throws -> Row {
        let fields = try mapping.dropFirst().dropLast().split(separator: ",", omittingEmptySubsequences: false)
            .map { try Field(String($0)) }
        return try Row(raw: leading + mapping + trailing, fields: fields, leading: leading, trailing: trailing, isFlow: true)
    }

    func editing(_ budgets: [QuestAppleBudget]) throws -> String {
        guard budgets != self.budgets else { return text }
        let kindsChanged = budgets.map(\.apple) != self.budgets.map(\.apple)
        guard !kindsChanged || !separators.contains(where: { $0.contains("#") }) else { throw Self.unsupported }
        let originals = Dictionary(uniqueKeysWithValues: rows.map { ($0.budget.apple, $0) })
        func render(separator: String, leading: String = "") -> String {
            budgets.enumerated().map { index, budget in
                let row = originals[budget.apple]?.editing(budget, newline: newline) ?? leading + budget.mapping
                return index == 0 ? row : (separators.indices.contains(index - 1) ? separators[index - 1] : separator) + row
            }.joined()
        }
        switch layout {
        case .absent:
            let end = text.last?.isNewline == true ? "" : newline
            return text + end + "apples: [" + render(separator: ", ") + "]" + newline
        case .flow(let inner, let prefix, let suffix):
            return text.replacingCharacters(in: inner, with: prefix + render(separator: ", ") + suffix)
        case .block(let range, let indent, let afterColon):
            if budgets.isEmpty {
                guard rows.allSatisfy({ !$0.raw.contains("#") }) else { throw Self.unsupported }
                return String(text[..<afterColon]) + " []" + text[afterColon..<range.lowerBound] + text[range.upperBound...]
            }
            let retained = Set(budgets.map(\.apple))
            if rows.contains(where: { $0.raw.contains("#") && !retained.contains($0.budget.apple) }) {
                throw Self.unsupported
            }
            return text.replacingCharacters(in: range, with: render(separator: newline, leading: indent + "- "))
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

private struct RecordingFields {
    private enum Key: String, CaseIterable {
        case screen = "record_screen"
        case window = "record_window"
        case scope = "record_scope"
    }

    private struct Entry {
        let key: Range<String.Index>
        let value: Range<String.Index>
        let removal: Range<String.Index>
    }

    private static let pattern = try! NSRegularExpression(
        pattern: #"^(record_screen|record_window|record_scope)[ \t]*:[ \t]+(true|false|first|latest|battle|run)(?:[ \t]+#[^\r\n]*)?[ \t]*$"#
    )
    static let unsupported = CocoaError(.fileReadCorruptFile, userInfo: [
        NSLocalizedDescriptionKey: "録画欄を自動で編集できません。YAMLの record_screen、record_window、record_scope を直接編集し、設定を検証してください。"
    ])

    private let text: String
    private let entries: [Key: Entry]
    let mode: QuestRecordingMode

    init(_ text: String) throws {
        self.text = text
        var entries: [Key: Entry] = [:]
        for line in text.split(whereSeparator: \.isNewline) {
            let range = line.startIndex..<line.endIndex
            guard let match = Self.pattern.firstMatch(in: text, range: NSRange(range, in: text)),
                  let keyRange = Range(match.range(at: 1), in: text),
                  let valueRange = Range(match.range(at: 2), in: text),
                  let key = Key(rawValue: String(text[keyRange])) else { continue }
            guard entries[key] == nil else { throw Self.unsupported }
            let lineEnd = line.endIndex == text.endIndex ? line.endIndex : text.index(after: line.endIndex)
            let removal = line.startIndex..<(line.firstIndex(of: "#") ?? lineEnd)
            entries[key] = Entry(key: keyRange, value: valueRange, removal: removal)
        }
        self.entries = entries

        let enabled = entries[.screen].map { text[$0.value] } ?? "false"
        let window = entries[.window].map { text[$0.value] }
        let scope = entries[.scope].map { text[$0.value] } ?? "battle"
        switch (enabled, window, scope) {
        case ("false", nil, "battle"): mode = .off
        case ("true", nil, "battle"), ("true", "first"?, "battle"): mode = .first
        case ("true", "latest"?, "battle"): mode = .latest
        case ("true", nil, "run"), ("true", "first"?, "run"): mode = .fullRun
        default: throw Self.unsupported
        }
    }

    func verifyTopLevel(root: URL) throws {
        let marker = "__fgo_monitor_recording_probe__"
        for entry in entries.values {
            do {
                _ = try QuestFile.validate(text.replacingCharacters(in: entry.key, with: marker), root: root)
            } catch where error.localizedDescription.contains("unknown field `\(marker)`") {
                continue
            } catch {
                throw Self.unsupported
            }
            throw Self.unsupported
        }
        // Exercise every key so Rust can detect a duplicate or a document that cannot accept a new field.
        for mode in [QuestRecordingMode.latest, .fullRun] {
            do {
                _ = try QuestFile.validate(editing(mode), root: root)
            } catch {
                throw Self.unsupported
            }
        }
    }

    func editing(_ mode: QuestRecordingMode) -> String {
        if mode == self.mode { return text }
        let desired: [Key: String] = switch mode {
        case .off: [.screen: "false"]
        case .first: entries[.window] == nil ? [.screen: "true"] : [.screen: "true", .window: "first"]
        case .latest: [.screen: "true", .window: "latest"]
        case .fullRun: [.screen: "true", .scope: "run"]
        }
        var edits: [(range: Range<String.Index>, replacement: String)] = []
        var added: [String] = []
        for key in Key.allCases {
            let value = desired[key]
            if let entry = entries[key] {
                if let value {
                    edits.append((entry.value, value))
                } else {
                    edits.append((entry.removal, ""))
                }
            } else if let value {
                added.append("\(key.rawValue): \(value)")
            }
        }
        var result = ""
        var position = text.startIndex
        for edit in edits.sorted(by: { $0.range.lowerBound < $1.range.lowerBound }) {
            result += text[position..<edit.range.lowerBound]
            result += edit.replacement
            position = edit.range.upperBound
        }
        result += text[position...]
        if !added.isEmpty {
            let newline = text.first(where: \.isNewline).map(String.init) ?? "\n"
            if result.last?.isNewline == false { result += newline }
            result += added.joined(separator: newline) + newline
        }
        return result
    }
}

enum QuestFile {
    private static let serverProbe = "__fgo_monitor_server_probe__"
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

    static func recordingMode(_ text: String, root: URL) throws -> QuestRecordingMode {
        try recordingFields(text, root: root).mode
    }

    static func settingRecordingMode(_ mode: QuestRecordingMode, in text: String, root: URL) throws -> String {
        let draft = try recordingFields(text, root: root).editing(mode)
        if draft != text { _ = try validate(draft, root: root) }
        return draft
    }

    private static func recordingFields(_ text: String, root: URL) throws -> RecordingFields {
        _ = try validate(text, root: root)
        let fields = try RecordingFields(text)
        try fields.verifyTopLevel(root: root)
        return fields
    }

    static func addingDiagnostics(to text: String, root: URL) throws -> String {
        try adding("diagnostic_frames: 20\n", to: text, root: root)
    }

    static func addingNotes(to text: String, root: URL) throws -> String {
        try adding("notes: |-\n", to: text, root: root)
    }

    static func appleBudgets(_ text: String, root: URL) throws -> [QuestAppleBudget] {
        try AppleBudgetBlock(text, root: root).budgets
    }

    static func settingAppleBudgets(_ budgets: [QuestAppleBudget], in text: String, root: URL) throws -> String {
        guard Set(budgets.map(\.apple)).count == budgets.count,
              budgets.allSatisfy({ $0.batchMax != 0 && ($0.apple != .quartz || ($0.limit > 0 && $0.batchMax == nil)) }) else {
            throw NSError(domain: "QuestFile", code: 3, userInfo: [
                NSLocalizedDescriptionKey: "回復予算の種類、累計上限、一括上限を確認してください。"
            ])
        }
        let block = try AppleBudgetBlock(text, root: root)
        let hadQuartz = block.budgets.contains { $0.apple == .quartz }
        let hasQuartz = budgets.contains { $0.apple == .quartz }
        var draft = try block.editing(budgets)
        if hadQuartz != hasQuartz {
            draft = try settingQuartzPermission(hasQuartz, original: text, draft: draft, root: root)
        }
        _ = try validate(draft, root: root)
        return draft
    }

    private static func settingQuartzPermission(_ enabled: Bool, original: String, draft: String, root: URL) throws -> String {
        let unsupported = CocoaError(.fileReadCorruptFile, userInfo: [
            NSLocalizedDescriptionKey: "allow_quartz 欄を自動で編集できません。YAMLを直接編集してください。"
        ])
        let pattern = try! NSRegularExpression(pattern: #"(?m)^(allow_quartz)[ \t]*:[ \t]+(true|false)(?:[ \t]+#[^\r\n]*)?[ \t]*\r?$"#)
        func match(in text: String) -> NSTextCheckingResult? {
            let matches = pattern.matches(in: text, range: NSRange(text.startIndex..<text.endIndex, in: text))
            return matches.count == 1 ? matches.first : nil
        }
        guard let entry = match(in: original), let key = Range(entry.range(at: 1), in: original) else {
            guard enabled, match(in: draft) == nil else { throw unsupported }
            let newline = original.first(where: \.isNewline).map(String.init) ?? "\n"
            return draft + (draft.last?.isNewline == true ? "" : newline) + "allow_quartz: true" + newline
        }
        let marker = "__fgo_monitor_quartz_probe__"
        do {
            _ = try validate(original.replacingCharacters(in: key, with: marker), root: root)
            throw unsupported
        } catch where error.localizedDescription.contains("unknown field `\(marker)`") {}
        guard let target = match(in: draft), let value = Range(target.range(at: 2), in: draft) else { throw unsupported }
        return draft.replacingCharacters(in: value, with: enabled ? "true" : "false")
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
        turns:
          - wave: 1
            actions: []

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
        guard recognizesServerProbe(in: text.replacingCharacters(in: range, with: serverProbe), root: root) else {
            throw unsupported
        }
        let draft = text.replacingCharacters(in: range, with: server.rawValue)
        _ = try validate(draft, root: root)
        return draft
    }

    private static func recognizesServerProbe(in text: String, root: URL) -> Bool {
        do {
            _ = try validate(text, root: root)
            return false
        } catch {
            return error.localizedDescription.contains("server: unknown variant `\(serverProbe)`")
        }
    }

    fileprivate static func resolvedServer(in validatedText: String, root: URL) -> QuestServer? {
        let matches = serverLine.matches(in: validatedText, range: NSRange(validatedText.startIndex..., in: validatedText))
        if matches.isEmpty {
            let separator = validatedText.last?.isNewline == true ? "" : "\n"
            let probe = validatedText + separator + "server: \(serverProbe)\n"
            return recognizesServerProbe(in: probe, root: root) ? .jp : nil
        }
        guard matches.count == 1, let range = Range(matches[0].range(at: 2), in: validatedText),
              recognizesServerProbe(in: validatedText.replacingCharacters(in: range, with: serverProbe), root: root) else {
            return nil
        }
        return QuestServer(rawValue: String(validatedText[range]))
    }

    static func rememberedApple(in validatedText: String, root: URL, preferences: QuestApplePreferences) -> QuestApple? {
        resolvedServer(in: validatedText, root: root).flatMap { preferences.remembered(for: $0) }
    }

    private static func adding(_ field: String, to text: String, root: URL) throws -> String {
        let draft = text + (text.hasSuffix("\n") ? "" : "\n") + field
        _ = try validate(draft, root: root)
        return draft
    }

    static func saveCopy(_ text: String, to file: URL, root: URL, applePreferences: QuestApplePreferences? = nil,
                         quartzPreferences: QuestQuartzPreferences? = nil) throws {
        _ = try validate(text, root: root)
        try Data(text.utf8).write(to: file, options: .withoutOverwriting)
        if applePreferences != nil || quartzPreferences != nil,
           let budgets = try? appleBudgets(text, root: root),
           let server = resolvedServer(in: text, root: root) {
            if let first = budgets.first(where: { $0.apple != .quartz && $0.limit > 0 }) {
                applePreferences?.remember(first.apple, for: server)
            }
            if let quartz = budgets.first(where: { $0.apple == .quartz }) {
                quartzPreferences?.rememberLimit(quartz.limit, for: server)
            }
        }
    }
}

struct QuestEditor: View {
    struct AppleInput: Equatable, Identifiable {
        let id: QuestApple
        var limit: String
        var batchMax: String

        init(_ budget: QuestAppleBudget) {
            id = budget.apple
            limit = String(budget.limit)
            batchMax = budget.batchMax.map(String.init) ?? ""
        }

        static func prioritizing(_ apple: QuestApple, in inputs: [Self]) -> [Self]? {
            guard apple != .quartz, let index = inputs.firstIndex(where: {
                $0.id == apple && (UInt32($0.limit.trimmingCharacters(in: .whitespaces)) ?? 0) > 0
            }), inputs[..<index].contains(where: { $0.id != .quartz }) else { return nil }
            var reordered = inputs.filter { $0.id != .quartz && $0.id != apple }
            reordered.insert(inputs[index], at: 0)
            if let quartz = inputs.firstIndex(where: { $0.id == .quartz }) {
                reordered.insert(inputs[quartz], at: quartz)
            }
            return reordered
        }
    }

    let root: URL
    let original: URL?
    @State var text: String
    @AppStorage(VisibleQuestServers.key) private var visibleServers = VisibleQuestServers.initial
    @State private var message = "新しいファイルとして保存します。"
    @State private var failed = false
    @State private var turnHistory: QuestTurnHistory?
    @State private var showNotes = false
    @State private var notePreview = ""
    @State private var showRecording = false
    @State private var recordingMode = QuestRecordingMode.off
    @State private var recordingError = ""
    @State private var showSimilarity = false
    @State private var similarityInputs: [QuestSimilarityField: String] = [:]
    @State private var similarityError = ""
    @State private var showAppleBudgets = false
    @State private var appleInputs: [AppleInput] = []
    @State private var rememberedApple: QuestApple?
    @State private var appleError = ""
    private let applePreferences = QuestApplePreferences(defaults: .standard)
    private let quartzPreferences = QuestQuartzPreferences(defaults: .standard)
    @State private var quartzVisible = false
    @State private var quartzServer: QuestServer?
    @State private var quartzLimit = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(original?.lastPathComponent ?? "新しい周回設定").font(.headline)
                Spacer()
                Button("回復予算…") {
                    do {
                        appleInputs = try QuestFile.appleBudgets(text, root: root).map(AppleInput.init)
                        quartzServer = QuestFile.resolvedServer(in: text, root: root)
                        quartzVisible = quartzServer.map(quartzPreferences.visible(for:)) ?? false
                        quartzLimit = appleInputs.first(where: { $0.id == .quartz })?.limit ?? ""
                        rememberedApple = quartzServer.flatMap(applePreferences.remembered(for:))
                        appleError = ""
                        showAppleBudgets = true
                    } catch { report(error) }
                }
                Button("戦闘録画…") {
                    do {
                        recordingMode = try QuestFile.recordingMode(text, root: root)
                        recordingError = ""
                        showRecording = true
                    } catch { report(error) }
                }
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
            Button("ターン履歴…") {
                do { turnHistory = try QuestTurnHistory.open(text, root: root) }
                catch { report(error) }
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
                        try QuestFile.saveCopy(text, to: url, root: root, applePreferences: applePreferences,
                                               quartzPreferences: quartzPreferences)
                        message = "検証して保存しました  " + url.path
                        failed = false
                    } catch { report(error) }
                }.keyboardShortcut("s")
            }
        }
        .padding()
        .frame(minWidth: 680, minHeight: 420)
        .sheet(item: $turnHistory) { history in
            QuestTurnEditor(root: root, history: history) { text = $0 }
        }
        .sheet(isPresented: $showAppleBudgets) { appleBudgetSheet }
        .sheet(isPresented: $showRecording) {
            VStack(alignment: .leading, spacing: 12) {
                Text("戦闘録画").font(.title2.bold())
                Picker("録画範囲", selection: $recordingMode) {
                    ForEach(QuestRecordingMode.allCases) { mode in
                        Text(mode.title).tag(mode)
                    }
                }
                .pickerStyle(.radioGroup)
                Text(recordingMode == .fullRun
                    ? "識別できたゲーム画面を1分ごとのAPNGに分けてローカルに保存します。フレンド名など画面上の個人情報も含まれます。識別できない画面と画面が途切れた時間は黒で記録します。"
                    : "確認できた戦闘画面だけをローカルにAPNGで保存します。画面を確認できない時間は黒で記録します。")
                    .fixedSize(horizontal: false, vertical: true)
                if !recordingError.isEmpty {
                    Text(recordingError).foregroundStyle(.red).textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                HStack {
                    Spacer()
                    Button("キャンセル") { showRecording = false }.keyboardShortcut(.cancelAction)
                    Button("YAMLに反映") {
                        do {
                            text = try QuestFile.settingRecordingMode(recordingMode, in: text, root: root)
                            showRecording = false
                        } catch { recordingError = error.localizedDescription }
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
            .padding(20)
            .frame(width: 460)
        }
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

    private var appleBudgetSheet: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("AP回復予算").font(.title2.bold())
            Text("優先順の番号が小さい項目から使います。累計上限が0のりんごは使用しません。")
            Text("一括上限は1回の回復あたりの個数です。空欄は周回設定の一括回復に従います。")
                .fixedSize(horizontal: false, vertical: true)
            if appleInputs.contains(where: { $0.id == .blue || $0.id == .gold }) {
                Text("ミラーリングで青銅・黄金を使う場合は、対応する回復画面の手本を登録してください。")
                    .font(.caption)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Grid(alignment: .leading, horizontalSpacing: 10, verticalSpacing: 8) {
                GridRow {
                    Text("順").bold()
                    Text("種類").bold()
                    Text("累計上限").bold()
                    Text("一括上限").bold()
                }
                ForEach($appleInputs) { $row in
                    let apple = row.id
                    if apple != .quartz {
                        GridRow {
                            Text(budgetOrder(apple)).monospacedDigit()
                            Text(apple.title)
                            TextField("0", text: $row.limit).accessibilityLabel(apple.title + "の累計上限")
                            TextField("未指定", text: $row.batchMax).accessibilityLabel(apple.title + "の一括上限")
                            moveBudgetButtons(apple)
                            Button("削除") { appleInputs.removeAll { $0.id == apple } }
                                .accessibilityLabel(apple.title + "を一覧から削除")
                        }
                    }
                }
            }
            Menu("りんごを追加") {
                ForEach(QuestApple.apples.filter { apple in !appleInputs.contains(where: { $0.id == apple }) }) { apple in
                    Button(apple.title) { appleInputs.append(AppleInput(QuestAppleBudget(apple: apple, limit: 0))) }
                }
            }
            .disabled(appleInputs.filter { $0.id != .quartz }.count == QuestApple.apples.count)
            if let rememberedApple, AppleInput.prioritizing(rememberedApple, in: appleInputs) != nil {
                Button("前回の\(rememberedApple.title)を先頭に移動") {
                    if let reordered = AppleInput.prioritizing(rememberedApple, in: appleInputs) {
                        appleInputs = reordered
                    }
                }
            }
            Divider()
            quartzBudgetControls
            if !appleError.isEmpty {
                Text(appleError).foregroundStyle(.red).textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                Button("キャンセル") { showAppleBudgets = false }.keyboardShortcut(.cancelAction)
                Button("YAMLに反映", action: applyAppleBudgets).keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 520)
    }

    private func budgetOrder(_ item: QuestApple) -> String {
        appleInputs.firstIndex(where: { $0.id == item }).map { String($0 + 1) } ?? ""
    }

    @ViewBuilder private func moveBudgetButtons(_ item: QuestApple) -> some View {
        Button { moveApple(item, by: -1) } label: { Image(systemName: "arrow.up") }
            .accessibilityLabel(item.title + "を前に移動")
            .disabled(appleInputs.first?.id == item)
        Button { moveApple(item, by: 1) } label: { Image(systemName: "arrow.down") }
            .accessibilityLabel(item.title + "を後に移動")
            .disabled(appleInputs.last?.id == item)
    }

    private var quartzBudgetControls: some View {
        let enabled = appleInputs.contains { $0.id == .quartz }
        return VStack(alignment: .leading, spacing: 8) {
            Toggle("聖晶石の設定を表示", isOn: Binding(get: { quartzVisible }, set: { value in
                quartzVisible = value
                if let quartzServer { quartzPreferences.setVisible(value, for: quartzServer) }
            }))
            if quartzVisible || enabled {
                Toggle("この周回で聖晶石の使用を許可する", isOn: Binding(get: { enabled }, set: { enabled in
                    if enabled {
                        appleInputs.append(AppleInput(QuestAppleBudget(apple: .quartz, limit: 0)))
                    } else {
                        appleInputs.removeAll { $0.id == .quartz }
                    }
                }))
                Text("ミラーリングと出撃確認が必要です。聖晶石は1個使うたびに承認します。")
                    .font(.caption).fixedSize(horizontal: false, vertical: true)
                if enabled {
                    HStack {
                        Text("優先順 \(budgetOrder(.quartz))").monospacedDigit()
                        TextField("聖晶石の累計上限", text: $quartzLimit)
                            .accessibilityLabel("聖晶石の累計上限")
                        moveBudgetButtons(.quartz)
                    }
                    if let quartzServer, let limit = quartzPreferences.rememberedLimit(for: quartzServer) {
                        Button("前回の上限 \(limit)個を入力") { quartzLimit = String(limit) }
                            .help("\(quartzServer.title)の設定を前回保存したときの上限です。")
                    }
                }
            }
        }
    }

    private func moveApple(_ apple: QuestApple, by offset: Int) {
        guard let index = appleInputs.firstIndex(where: { $0.id == apple }),
              appleInputs.indices.contains(index + offset) else { return }
        appleInputs.swapAt(index, index + offset)
    }

    private func applyAppleBudgets() {
        var budgets: [QuestAppleBudget] = []
        for input in appleInputs {
            if input.id == .quartz {
                guard let limit = UInt32(quartzLimit.trimmingCharacters(in: .whitespaces)), limit > 0 else {
                    appleError = "聖晶石の累計上限は1以上の整数で指定してください。"
                    return
                }
                budgets.append(QuestAppleBudget(apple: .quartz, limit: limit))
                continue
            }
            guard let limit = UInt32(input.limit.trimmingCharacters(in: .whitespaces)) else {
                appleError = "\(input.id.title)の累計上限は0以上の整数で指定してください。"
                return
            }
            let batchText = input.batchMax.trimmingCharacters(in: .whitespaces)
            let batch = UInt32(batchText)
            guard batchText.isEmpty || (batch ?? 0) > 0 else {
                appleError = "\(input.id.title)の一括上限は空欄か1以上の整数で指定してください。"
                return
            }
            budgets.append(QuestAppleBudget(apple: input.id, limit: limit, batchMax: batch))
        }
        do {
            text = try QuestFile.settingAppleBudgets(budgets, in: text, root: root)
            showAppleBudgets = false
        } catch {
            appleError = error.localizedDescription
        }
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
