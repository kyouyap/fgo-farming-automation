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
        try invoke(text, root: root, original: original, arguments: ["--validate-stdin"])
    }

    static func invoke(_ text: String, root: URL, original: URL, arguments: [String]) throws -> String {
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
        process.arguments = [original.path] + arguments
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
    @State private var skillPlan: PanelSkillDraft?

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
                Button("スキル一覧を読む…") { editSkills(nil) }
                    .help("ミラーリング中のスキル一覧を読み取って目標を編集します。強化は実行しません。")
                    .disabled(!loaded || working)
                Button("設定を検証") { verify() }.disabled(!loaded || working)
                Button("別名で保存…", action: chooseDestination)
                    .buttonStyle(.borderedProminent)
                    .disabled(!loaded || working)
            }
        }
        .padding(20)
        .frame(minWidth: 650, minHeight: 490)
        .interactiveDismissDisabled(working || text != retained)
        .sheet(isPresented: Binding(get: { skillPlan != nil }, set: { if !$0 { skillPlan = nil } })) {
            if let plan = Binding($skillPlan) {
                SkillTargets(plan: plan, apply: {
                    let goals = skillPlan?.goals
                    skillPlan = nil
                    if let goals { editSkills(goals) }
                }, cancel: { skillPlan = nil })
            }
        }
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
    private func editSkills(_ goals: [String:Int]?) {
        guard goals != nil || CGPreflightScreenCaptureAccess() else {
            failed = true
            message = "ミラーリングの読み取りには画面収録の許可が必要です。"
            return
        }
        let draft = text, root = root, original = original
        working = true
        failed = false
        message = goals == nil ? "スキル一覧を照合中" : "目標を検証中"
        Task {
            defer { working = false }
            do {
                let output = try await Task.detached {
                    var args = ["--read-skills"]
                    if let goals {
                        args = ["--set-skill-goals", String(decoding: try JSONEncoder().encode(goals), as: UTF8.self)]
                    }
                    return try PanelTaskFile.invoke(draft, root: root, original: original, arguments: args)
                }.value
                guard draft == text else { throw PanelTaskFile.Failure.invalid("下書きが変更されました。") }
                if goals == nil {
                    skillPlan = try PanelSkillDraft.parse(output)
                    message = "一覧を確認しました。ゲームへの入力はありません。"
                } else {
                    struct Edited: Decodable { let yaml: String }
                    text = try JSONDecoder().decode(Edited.self, from: Data(output.utf8)).yaml
                    message = "目標を下書きに反映しました。"
                }
            } catch {
                message = error.localizedDescription
                failed = true
            }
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

struct PanelSkillDraft: Decodable {
    let servant: String
    let levels: [Int?]
    var goals: [String:Int]
    let locked: [Int]

    static func parse(_ payload: String) throws -> Self {
        let plan = try JSONDecoder().decode(Self.self, from: Data(payload.utf8))
        let rows = Set((1...3).filter { plan.levels.indices.contains($0 - 1) && plan.levels[$0 - 1] != nil })
        guard plan.levels.count == 3, !plan.servant.isEmpty,
              !plan.goals.isEmpty, plan.goals.values.allSatisfy({ (2...10).contains($0) }),
              plan.levels.compactMap({ $0 }).allSatisfy({ (1...10).contains($0) }),
              plan.locked.allSatisfy({ (1...3).contains($0) }), Set(plan.locked).count == plan.locked.count,
              rows.isDisjoint(with: plan.locked),
              Set(rows.union(plan.locked).map(String.init)) == Set(plan.goals.keys)
        else { throw PanelTaskFile.Failure.invalid("スキル一覧と設定の枠が一致しません。") }
        return plan
    }

    mutating func preset(_ level: Int) {
        for (index, current) in levels.enumerated() {
            if let current { goals[String(index+1)] = max(level, current) }
        }
    }
}

private struct SkillTargets: View {
    @Binding var plan: PanelSkillDraft
    let apply: () -> Void
    let cancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("スキル目標 · " + plan.servant).font(.headline)
            HStack {
                Text("一括設定")
                ForEach([6, 9, 10], id: \.self) { value in
                    Button("Lv.\\(value)") { plan.preset(value) }
                }
            }
            ForEach(1...3, id: \.self) { slot in
                if let current = plan.levels[slot-1], let goal = plan.goals[String(slot)] {
                    HStack {
                        Text("枠 \\(slot)　現在 Lv.\\(current)")
                        Picker("目標", selection: Binding(
                            get: { plan.goals[String(slot)] ?? goal },
                            set: { plan.goals[String(slot)] = $0 }
                        )) {
                            ForEach(2...10, id: \.self) { Text("Lv.\\($0)").tag($0) }
                        }.frame(width: 125)
                        if goal <= current { Text("到達済み").foregroundStyle(.secondary) }
                    }
                } else if plan.locked.contains(slot) {
                    Text("枠 \\(slot)　未解放のため設定を維持します。")
                }
            }
            Text("下書きに反映するとYAMLの書式が整い、コメントは消えます。QP・素材の上限とジョブ名は変わりません。実行済みジョブの設定変更は台帳が拒否します。")
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            HStack {
                Button("取り消す", action: cancel)
                Spacer()
                Button("下書きに反映", action: apply).buttonStyle(.borderedProminent)
            }
        }.padding(20).frame(width: 430)
    }
}
