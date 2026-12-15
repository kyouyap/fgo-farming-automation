import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum DetectionSource: String, CaseIterable, Identifiable {
    case savedPNG, live

    var id: Self { self }
    var title: String { self == .savedPNG ? "保存PNG" : "iPhoneミラーリング" }
}

enum DetectionProfiles: String, CaseIterable, Identifiable {
    case quest, panel

    var id: Self { self }
    var title: String { self == .quest ? "周回YAML" : "周回外YAML" }
}

struct ModeSuggestion: Decodable {
    enum Mode: String, Decodable {
        case battle
        case supportImageMaker = "support_image_maker"
        case friendPoints = "friend_points"
        case lottery, gifts
        case servantEnhance = "servant_enhance"
        case skillEnhance = "skill_enhance"
        case craftEssenceEnhance = "craft_essence_enhance"

        var title: String {
            switch self {
            case .battle: return "周回"
            case .supportImageMaker: return "サポート画像の登録"
            case .friendPoints: return "フレンドポイント召喚"
            case .lottery: return "ボックス抽選"
            case .gifts: return "プレゼント受取"
            case .servantEnhance: return "サーヴァント強化"
            case .skillEnhance: return "スキル強化"
            case .craftEssenceEnhance: return "概念礼装強化"
            }
        }

        var profiles: DetectionProfiles {
            self == .battle || self == .supportImageMaker ? .quest : .panel
        }
    }

    let mode: Mode
    let screen: String
    let profile: String
    let recognitionOnly: Bool?

    enum CodingKeys: String, CodingKey {
        case mode, screen, profile
        case recognitionOnly = "recognition_only"
    }

    func nextCheck(for source: DetectionSource) -> String {
        switch mode {
        case .battle:
            return "周回モニターで対象のクエストと、iPhoneに表示した画面から開始または再開できる条件を確認してください。"
        case .supportImageMaker:
            if source == .live {
                return "現在のミラーリング画面を読み取り、登録する行と画像を確認してください。"
            }
            return "判別に使ったPNGを選び直し、登録する行と画像を確認してください。"
        default:
            if recognitionOnly == true {
                return "このYAMLは画面判別用です。「周回外の操作…」で使うには、有効な job を設定し、実行用タスクとして検証してください。"
            }
            return "「周回外の操作…」で一致したYAMLを選び、iPhoneの現在の画面と対象、予算を確認してください。"
        }
    }
}

@MainActor
final class ModeDetectionSession: ObservableObject {
    enum Phase {
        case idle
        case running(Process, stopping: Bool)
        case suggested(ModeSuggestion, readStartedAt: Date?)
        case failed(String)
    }

    @Published private(set) var source = DetectionSource.savedPNG
    @Published private(set) var image: URL?
    @Published private(set) var profiles: [DetectionProfiles: [URL]] = [:]
    @Published private(set) var supportImages = false
    @Published private(set) var phase = Phase.idle

    private let root: URL
    private let registerSupport: (@MainActor (URL) -> Void)?

    init(root: URL, registerSupport: (@MainActor (URL) -> Void)? = nil) {
        self.root = root
        self.registerSupport = registerSupport
    }

    var supportRegistrationProfile: URL? {
        guard registerSupport != nil, case .suggested(let suggestion, _) = phase,
              suggestion.mode == .supportImageMaker else { return nil }
        return profiles[.quest]?.first { $0.path == suggestion.profile }
    }

    func openSupportRegistration(for profile: URL) {
        guard profile == supportRegistrationProfile else { return }
        registerSupport?(profile)
    }

    var busy: Bool {
        if case .running = phase { return true }
        return false
    }

    var canDetect: Bool {
        !busy && (source == .live || image != nil) && profiles.values.contains { !$0.isEmpty }
    }

    func chooseSource(_ source: DetectionSource) {
        guard !busy, source != self.source else { return }
        self.source = source
        phase = .idle
    }

    func chooseImage(_ url: URL) {
        guard !busy, source == .savedPNG else { return }
        image = url.resolvingSymlinksInPath()
        phase = .idle
    }

    func chooseProfiles(_ files: [URL], kind: DetectionProfiles) {
        guard !busy else { return }
        var seen = Set<URL>()
        profiles[kind] = files.map { $0.resolvingSymlinksInPath() }.filter { seen.insert($0).inserted }
        if profiles[.quest]?.isEmpty != false { supportImages = false }
        phase = .idle
    }

    func setSupportImages(_ enabled: Bool) {
        guard !busy, profiles[.quest]?.isEmpty == false else { return }
        supportImages = enabled
        phase = .idle
    }

    func detect() {
        guard canDetect else { return }
        let input: String
        switch source {
        case .savedPNG:
            guard let image else { return }
            input = image.path
        case .live:
            input = "--live"
        }
        let readStartedAt = source == .live ? Date() : nil
        let candidates = profiles
        if !Set(candidates[.quest, default: []]).isDisjoint(with: candidates[.panel, default: []]) {
            phase = .failed("同じYAMLが周回と周回外の両方に指定されています。種類を確認してください。")
            return
        }
        let support = supportImages
        let process = Process()
        let stdout = Pipe()
        let stderr = Pipe()
        process.executableURL = root.appendingPathComponent("target/debug/detect-mode")
        process.currentDirectoryURL = root
        process.arguments = [input] + DetectionProfiles.allCases.flatMap { kind in
            candidates[kind, default: []].flatMap { ["--\(kind.rawValue)", $0.path] }
        } + (support ? ["--support-images"] : [])
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = stdout
        process.standardError = stderr
        do { try process.run() }
        catch {
            phase = .failed("モード判別ツールを起動できません。\(error.localizedDescription)")
            return
        }
        phase = .running(process, stopping: false)

        Task {
            async let output = Self.read(stdout)
            async let diagnostic = Self.read(stderr)
            let exit = Task.detached {
                process.waitUntilExit()
                return process.terminationStatus
            }
            let (data, errors, status) = await (output, diagnostic, exit.value)
            guard case .running(let active, let stopping) = phase, active === process else { return }
            if stopping {
                phase = .failed("判別を停止しました。")
                return
            }
            guard status == 0 else {
                let message = String(decoding: errors, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
                phase = .failed(message.isEmpty ? "モードを判別できませんでした。" : message)
                return
            }
            guard let suggestion = try? JSONDecoder().decode(ModeSuggestion.self, from: data),
                  !suggestion.screen.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  (suggestion.mode != .supportImageMaker || (support && suggestion.screen == "support")),
                  (suggestion.recognitionOnly != true || suggestion.mode.profiles == .panel),
                  candidates[suggestion.mode.profiles, default: []].contains(where: { $0.path == suggestion.profile }) else {
                phase = .failed("判別ツールの応答が、選んだ照合条件と一致しませんでした。")
                return
            }
            phase = .suggested(suggestion, readStartedAt: readStartedAt)
        }
    }

    func stop() {
        guard case .running(let active, false) = phase else { return }
        phase = .running(active, stopping: true)
        if active.isRunning { active.interrupt() }
    }

    func close() {
        if busy {
            stop()
        } else if source == .live {
            phase = .idle
        }
    }

    nonisolated private static func read(_ pipe: Pipe) async -> Data {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .utility).async {
                continuation.resume(returning: (try? pipe.fileHandleForReading.readToEnd()) ?? Data())
            }
        }
    }
}

struct ModeDetector: View {
    @MainActor private static var window: NSWindow?
    @StateObject private var session: ModeDetectionSession

    @MainActor
    static func open(root: URL, registerSupport: @escaping @MainActor (URL) -> Void) {
        if window == nil {
            let detector = ModeDetector(root: root, registerSupport: registerSupport)
            let window = NSWindow(contentViewController: NSHostingController(rootView: detector))
            window.title = "モード判別"
            window.isReleasedWhenClosed = false
            window.setContentSize(NSSize(width: 640, height: 475))
            window.center()
            self.window = window
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    @MainActor
    private init(root: URL, registerSupport: @escaping @MainActor (URL) -> Void) {
        _session = StateObject(wrappedValue: ModeDetectionSession(root: root, registerSupport: registerSupport))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Picker("判別元", selection: Binding(get: { session.source }, set: session.chooseSource)) {
                ForEach(DetectionSource.allCases) { source in
                    Text(source.title).tag(source)
                }
            }
            .pickerStyle(.segmented)
            .disabled(session.busy)
            if session.source == .savedPNG {
                LabeledContent("保存PNG") {
                    HStack {
                        if let image = session.image {
                            Text(image.lastPathComponent).lineLimit(1).truncationMode(.middle).help(image.path)
                        }
                        Button("選ぶ…") { chooseImage() }
                            .accessibilityLabel("保存PNGを選ぶ")
                    }
                }.disabled(session.busy)
            } else {
                Text("iPhoneミラーリングに表示されている画面を読み取り、モードの候補を表示します。")
                    .foregroundStyle(.secondary)
            }
            ForEach(DetectionProfiles.allCases) { kind in
                LabeledContent(kind.title) {
                    let selected = session.profiles[kind, default: []]
                    HStack {
                        if !selected.isEmpty {
                            Text(selected.map(\.lastPathComponent).joined(separator: "、"))
                                .lineLimit(1).truncationMode(.middle).help(selected.map(\.path).joined(separator: "\n"))
                            Button("解除") { session.chooseProfiles([], kind: kind) }
                                .accessibilityLabel("\(kind.title)の選択を解除")
                        }
                        Button("選ぶ…") { chooseProfiles(kind) }.accessibilityLabel("\(kind.title)を選ぶ")
                    }
                }.disabled(session.busy)
            }
            Toggle("サポート一覧では画像登録を提案する", isOn: Binding(
                get: { session.supportImages }, set: session.setSupportImages
            ))
            .disabled(session.busy || session.profiles[.quest]?.isEmpty != false)
            Button(session.source == .live ? "現在の画面を読み取る" : "選んだPNGで判別", action: session.detect)
                .buttonStyle(.borderedProminent)
                .disabled(!session.canDetect)
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    switch session.phase {
                    case .idle:
                        Text(session.source == .live
                             ? "照合したいYAMLを選んでから、画面を読み取ってください。"
                             : "保存PNGと照合したいYAMLを選んでください。")
                            .foregroundStyle(.secondary)
                    case .running(_, let stopping):
                        HStack {
                            ProgressView().controlSize(.small)
                            Text(stopping ? "停止を待っています" : "\(session.source.title)を照合しています")
                            Button("判別を停止", action: session.stop).disabled(stopping)
                        }
                    case .suggested(let suggestion, let readStartedAt):
                        if let readStartedAt {
                            LabeledContent("画面の読取開始", value: readStartedAt.formatted(date: .omitted, time: .standard))
                        }
                        LabeledContent("候補", value: suggestion.mode.title)
                        LabeledContent("一致した画面", value: suggestion.screen)
                        LabeledContent("一致したYAML") {
                            Text(suggestion.profile).textSelection(.enabled)
                        }
                        if let profile = session.supportRegistrationProfile {
                            Button("サポート画像を登録…") { session.openSupportRegistration(for: profile) }
                        }
                        Text(suggestion.nextCheck(for: session.source)).foregroundStyle(.secondary)
                    case .failed(let message):
                        Text(message).foregroundStyle(.red).textSelection(.enabled)
                        Text("照合する画面と選んだYAMLを確認してください。").foregroundStyle(.secondary)
                    }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(20)
        .frame(minWidth: 550, minHeight: 420)
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.willCloseNotification)) { notification in
            if notification.object as? NSWindow === Self.window { session.close() }
        }
    }

    @MainActor
    private func chooseImage() {
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.png]
        picker.directoryURL = session.image?.deletingLastPathComponent()
        if picker.runModal() == .OK, let url = picker.url { session.chooseImage(url) }
    }

    @MainActor
    private func chooseProfiles(_ kind: DetectionProfiles) {
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.yaml]
        picker.allowsMultipleSelection = true
        picker.directoryURL = session.profiles[kind]?.first?.deletingLastPathComponent()
        if picker.runModal() == .OK { session.chooseProfiles(picker.urls, kind: kind) }
    }
}
