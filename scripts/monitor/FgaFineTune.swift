import Combine
import Foundation

/// How a Fine-Tune setting reaches the run (spec 4.1). `reference` marks
/// information the run does not use.
enum FgaFineTuneCategory: String {
    case effective, noEffect, compatOnly, osReplaced, unsupported, displayOnly, reference

    var label: String {
        switch self {
        case .effective: return "実行に効く"
        case .noEffect: return "効果なし"
        case .compatOnly: return "互換保存のみ"
        case .osReplaced: return "OS置換"
        case .unsupported: return "非対応"
        case .displayOnly: return "表示のみ"
        case .reference: return "参考"
        }
    }
}

struct FgaFineTuneCaption: Equatable {
    let category: FgaFineTuneCategory
    let text: String
}

/// The `fgo fga-fine-tune` request. A `nil` key is left out, which the
/// adapter reads as null: the engine default.
struct FgaFineTuneRequest: Encodable, Equatable {
    struct Similarity: Encodable, Equatable {
        var minimum: Int?
        var mlb: Int?
        var stageCounter: Int?
        var npCardType: Int?
        var npCardDetection: Int?

        enum CodingKeys: String, CodingKey {
            case minimum, mlb
            case stageCounter = "stage_counter"
            case npCardType = "np_card_type"
            case npCardDetection = "np_card_detection"
        }
    }

    struct Timing: Encodable, Equatable {
        var waitPercent: Int
        var skillMs: Int?
        var beforeTurnMs: Int
        var beforeCardsMs: Int
        var afterSwapMs: Int
        var servantDetailsWaitMs: Int
        var tapMs: Int
        var swipeMs: Int
        var raidTurnDelaySecs: Int

        enum CodingKeys: String, CodingKey {
            case waitPercent = "wait_percent"
            case skillMs = "skill_ms"
            case beforeTurnMs = "before_turn_ms"
            case beforeCardsMs = "before_cards_ms"
            case afterSwapMs = "after_swap_ms"
            case servantDetailsWaitMs = "servant_details_wait_ms"
            case tapMs = "tap_ms"
            case swipeMs = "swipe_ms"
            case raidTurnDelaySecs = "raid_turn_delay_secs"
        }
    }

    struct Margins: Encodable, Equatable {
        var left: Int
        var top: Int
        var right: Int
        var bottom: Int
    }

    var similarity: Similarity
    var timing: Timing
    var gameArea: Margins?
    var recordScreen: Bool
    var baseYaml: String?

    enum CodingKeys: String, CodingKey {
        case similarity, timing
        case gameArea = "game_area"
        case recordScreen = "record_screen"
        case baseYaml = "base_yaml"
    }

    /// Margins go only with a custom game area; the automatic area inherits
    /// the base YAML's canvas.
    init(prefs: FgaPrefs, baseYamlText: String?, raidTurnDelaySecs: Int) {
        let ft = prefs.fineTune
        similarity = Similarity(
            minimum: ft.minSimilarity, mlb: ft.mlbSimilarity, stageCounter: ft.stageCounterSimilarity,
            npCardType: ft.npCardTypeSimilarity, npCardDetection: ft.npCardDetectionSimilarity
        )
        timing = Timing(
            waitPercent: ft.waitMultiplier, skillMs: ft.skillDelay, beforeTurnMs: ft.waitBeforeTurn,
            beforeCardsMs: ft.waitBeforeCards, afterSwapMs: ft.waitAfterOrderChange,
            servantDetailsWaitMs: ft.servantDetailsWait, tapMs: ft.clickWaitTime, swipeMs: ft.swipeWaitTime,
            raidTurnDelaySecs: raidTurnDelaySecs
        )
        gameArea = ft.gameAreaMode == .custom
            ? Margins(left: ft.gameOffsetLeft, top: ft.gameOffsetTop, right: ft.gameOffsetRight, bottom: ft.gameOffsetBottom)
            : nil
        recordScreen = prefs.recordScreen
        baseYaml = baseYamlText
    }
}

extension FgaFineTuneRequest {
    /// The config's base YAML; `nil` when it has none or it cannot be read.
    static func baseYamlText(for config: FgaBattleConfig?) -> String? {
        config?.macBinding?.baseYamlPath.flatMap { try? String(contentsOfFile: $0, encoding: .utf8) }
    }

    /// The compiler's request for `config`, with the base YAML it already read.
    init(prefs: FgaPrefs, config: FgaBattleConfig?, baseYamlText: String?) {
        self.init(
            prefs: prefs,
            baseYamlText: baseYamlText,
            raidTurnDelaySecs: config.map { $0.addRaidTurnDelay ? $0.raidTurnDelaySeconds : 0 } ?? 0
        )
    }

    /// The settings screen's request for `config`, read as the compiler reads it.
    init(prefs: FgaPrefs, config: FgaBattleConfig?) {
        self.init(prefs: prefs, config: config, baseYamlText: Self.baseYamlText(for: config))
    }

    /// The same request without custom margins, whose report shows the base
    /// calibration alone.
    var withoutCustomArea: FgaFineTuneRequest {
        var request = self
        request.gameArea = nil
        return request
    }
}

/// What `fgo fga-fine-tune` read back from its fragment through the engine types.
struct FgaFineTuneReport: Decodable, Equatable {
    struct Rejection: Decodable, Equatable {
        let field: String
        let message: String
    }

    struct Target: Decodable, Equatable {
        let label: String
        let defaultPercent: Double
        let effectivePercent: Double

        enum CodingKeys: String, CodingKey {
            case label
            case defaultPercent = "default_percent"
            case effectivePercent = "effective_percent"
        }
    }

    struct SimilarityRow: Decodable, Equatable {
        let key: String
        let configured: Int?
        let effect: String
        let targets: [Target]
    }

    struct TimingRow: Decodable, Equatable {
        let key: String
        let label: String
        let configuredMs: Int?
        let effectiveMs: Int

        enum CodingKeys: String, CodingKey {
            case key, label
            case configuredMs = "configured_ms"
            case effectiveMs = "effective_ms"
        }
    }

    struct Timing: Decodable, Equatable {
        let waitPercent: Int
        let rows: [TimingRow]

        enum CodingKeys: String, CodingKey {
            case waitPercent = "wait_percent"
            case rows
        }
    }

    struct GameArea: Decodable, Equatable {
        let source: String
        let window: [Int]?
        let crop: [Int]?
        let margins: [Int]?
    }

    struct Recording: Decodable, Equatable {
        let enabled: Bool
        let scope: String
        let window: String
        let diagnosticFrames: Int
        let summary: String

        enum CodingKeys: String, CodingKey {
            case enabled, scope, window, summary
            case diagnosticFrames = "diagnostic_frames"
        }
    }

    let yaml: String
    let rejections: [Rejection]
    let similarity: [SimilarityRow]
    let npColorCheck: Bool
    let timing: Timing
    let gameArea: GameArea
    let recording: Recording

    enum CodingKeys: String, CodingKey {
        case yaml, rejections, similarity, timing, recording
        case npColorCheck = "np_color_check"
        case gameArea = "game_area"
    }
}

enum FgaFineTuneAdapter {
    /// Runs `fgo fga-fine-tune` with the request on stdin, as the compiler
    /// runs `fga-loot-policy`. Throws when fgo is missing or fails.
    static func run(_ request: FgaFineTuneRequest, fgoBinary: URL, workspaceRoot: URL) throws -> FgaFineTuneReport {
        let body = try JSONEncoder().encode(request)
        let proc = Process()
        let input = Pipe()
        let output = Pipe()
        let errors = Pipe()
        proc.executableURL = fgoBinary
        proc.currentDirectoryURL = workspaceRoot
        proc.arguments = ["fga-fine-tune"]
        proc.standardInput = input
        proc.standardOutput = output
        proc.standardError = errors
        try proc.run()
        // Drain both pipes while writing, so neither can fill up and block fgo.
        let outputDrain = PipeDrain(output.fileHandleForReading)
        let errorDrain = PipeDrain(errors.fileHandleForReading)
        // If fgo exits without reading, the write fails instead of killing the monitor.
        _ = fcntl(input.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1)
        var writeError: Error?
        do {
            try input.fileHandleForWriting.write(contentsOf: body)
        } catch {
            writeError = error
        }
        try? input.fileHandleForWriting.close()
        let data = outputDrain.wait()
        let message = String(decoding: errorDrain.wait(), as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        proc.waitUntilExit()
        guard proc.terminationStatus == 0 else {
            throw NSError(domain: "FgaFineTune", code: Int(proc.terminationStatus), userInfo: [
                NSLocalizedDescriptionKey: message.isEmpty
                    ? "fgo fga-fine-tune が終了コード \(proc.terminationStatus) で失敗しました"
                    : message
            ])
        }
        if let writeError = writeError {
            throw writeError
        }
        return try JSONDecoder().decode(FgaFineTuneReport.self, from: data)
    }
}

/// Reads a pipe to its end on a background queue.
private final class PipeDrain: @unchecked Sendable {
    private let done = DispatchGroup()
    private var data = Data()

    init(_ handle: FileHandle) {
        done.enter()
        DispatchQueue.global().async {
            self.data = handle.readDataToEndOfFile()
            self.done.leave()
        }
    }

    func wait() -> Data {
        done.wait()
        return data
    }
}

extension FgaFineTuneReport {
    /// The adapter's reason for leaving `field` out of the YAML.
    func rejection(_ field: String) -> String? {
        rejections.first { $0.field == field }?.message
    }

    /// `key` is a `similarity` key of the adapter, such as `minimum`.
    func similarityCaption(_ key: String) -> FgaFineTuneCaption {
        if let message = rejection("similarity.\(key)") {
            return Self.rejected(message)
        }
        guard let row = similarity.first(where: { $0.key == key }) else {
            return FgaFineTuneSettings.unavailableCaption
        }
        let values = "実効 " + row.targets
            .map { "\(Self.percent($0.effectivePercent))（\($0.label)）" }
            .joined(separator: "、")
        // Setting the NP color floor turns on the color check whatever its value.
        let npColor = key == "np_card_type" && npColorCheck
            ? "宝具色の照合を有効化します（手本 np-N-arts/buster/quick.png が必要）。"
            : ""
        switch row.effect {
        case "default":
            let raised = row.targets.contains { $0.effectivePercent > $0.defaultPercent }
            return FgaFineTuneCaption(
                category: .effective,
                text: "エンジン既定: \(values)" + (raised ? "（基本類似度で下限が上がっています）" : "")
            )
        case "none" where npColor.isEmpty:
            return FgaFineTuneCaption(category: .noEffect, text: "効果なし（この設定を外しても実効値は変わりません）。\(values)")
        case "none":
            return FgaFineTuneCaption(category: .effective, text: npColor + "しきい値はこの設定を外しても変わりません。\(values)")
        case "partial":
            return FgaFineTuneCaption(category: .effective, text: npColor + "この設定で上がるのは一部の判定です。\(values)")
        case "all":
            return FgaFineTuneCaption(category: .effective, text: npColor + values)
        default:
            return FgaFineTuneSettings.unavailableCaption
        }
    }

    /// `key` is a `timing` key of the adapter; `skill_ms` covers the master
    /// and servant skill rows.
    func timingCaption(_ key: String) -> FgaFineTuneCaption {
        let field = key == "tap_ms" || key == "swipe_ms" ? "timing.gestures.\(key)" : "timing.\(key)"
        if let message = rejection(field) {
            return Self.rejected(message)
        }
        let wait = timing.waitPercent
        func row(_ key: String) -> TimingRow? {
            timing.rows.first { $0.key == key }
        }
        switch key {
        case "wait_percent":
            return FgaFineTuneCaption(category: .effective, text: "全体倍率 \(wait)%（レイドの追加待機を除く各待機に掛けます）")
        case "skill_ms":
            guard let master = row("skill_ms_master"), let servant = row("skill_ms_servant") else {
                return FgaFineTuneSettings.unavailableCaption
            }
            guard let configured = master.configuredMs else {
                return FgaFineTuneCaption(
                    category: .effective,
                    text: "エンジン既定（倍率 \(wait)% 込みでマスター \(master.effectiveMs)ms・サーヴァント \(servant.effectiveMs)ms）"
                )
            }
            return FgaFineTuneCaption(
                category: .effective,
                text: "\(configured)ms × \(wait)% = \(master.effectiveMs)ms（マスター・サーヴァント共通）"
            )
        case "raid_turn_delay_secs":
            guard let raid = row(key) else {
                return FgaFineTuneCaption(category: .effective, text: "なし（レイドの追加待機を使いません）")
            }
            return FgaFineTuneCaption(category: .effective, text: "\(raid.effectiveMs / 1000)秒（倍率を掛けない実時間）")
        default:
            guard let row = row(key), let configured = row.configuredMs else {
                return FgaFineTuneSettings.unavailableCaption
            }
            return FgaFineTuneCaption(category: .effective, text: "\(configured)ms × \(wait)% = \(row.effectiveMs)ms")
        }
    }

    /// The reported window, crop and margins, when all three are complete.
    private var areaGeometry: (window: [Int], crop: [Int], margins: String)? {
        guard let window = gameArea.window, window.count == 2,
              let crop = gameArea.crop, crop.count == 4,
              let margins = gameArea.margins, margins.count == 4 else { return nil }
        return (window, crop, "余白 左\(margins[0])・上\(margins[1])・右\(margins[2])・下\(margins[3])")
    }

    func gameAreaCaption() -> FgaFineTuneCaption {
        switch gameArea.source {
        case "custom", "base":
            guard let (window, crop, margins) = areaGeometry else {
                return FgaFineTuneSettings.unavailableCaption
            }
            let origin = gameArea.source == "custom" ? "カスタムの余白" : "ベースYAMLのキャリブレーション"
            return FgaFineTuneCaption(
                category: .effective,
                text: "\(origin): ウインドウ \(window[0])×\(window[1]) の (\(crop[0]), \(crop[1])) から"
                    + " \(crop[2])×\(crop[3]) をゲーム画面として使用（\(margins)）"
            )
        case "none":
            return FgaFineTuneCaption(category: .effective, text: "画像全体を使用（キャリブレーションなし）")
        default:
            return Self.rejected(rejection("game_area") ?? "ゲーム領域を適用できません")
        }
    }

    /// A base calibration that the run does not use: the source of
    /// 「現在のキャリブレーションから読み込む」 beside custom margins.
    var calibrationReference: FgaFineTuneCaption? {
        guard gameArea.source == "base", let (window, crop, margins) = areaGeometry else { return nil }
        return FgaFineTuneCaption(
            category: .reference,
            text: "ベースYAMLのキャリブレーション（「現在のキャリブレーションから読み込む」の読み込み元で、周回には使いません）:"
                + " ウインドウ \(window[0])×\(window[1]) の (\(crop[0]), \(crop[1])) から \(crop[2])×\(crop[3])（\(margins)）"
        )
    }

    var recordingCaption: FgaFineTuneCaption {
        FgaFineTuneCaption(category: .effective, text: recording.enabled ? recording.summary : "録画しません（ファイルを作りません）")
    }

    private static func rejected(_ message: String) -> FgaFineTuneCaption {
        FgaFineTuneCaption(category: .unsupported, text: "適用不可: \(message)")
    }

    private static func percent(_ value: Double) -> String {
        value == value.rounded() ? "\(Int(value))%" : String(format: "%.1f%%", value)
    }
}

/// Settings whose category does not depend on their value.
enum FgaFineTuneSettings {
    static let fixed: [String: FgaFineTuneCaption] = [
        "stageCounterNew": FgaFineTuneCaption(
            category: .compatOnly, text: "Wave・ターンは登録画像で判定するため、保存するだけで実行には使いません"),
        "clickDelay": FgaFineTuneCaption(
            category: .compatOnly, text: "操作種別ごとの待機と送信直前の再照合で代えるため、保存するだけで実行には使いません"),
        "swipeMultiplier": FgaFineTuneCaption(
            category: .compatOnly, text: "スワイプの移動量はスクロールバーの照合から求めるため、保存するだけで実行には使いません"),
        "clickDuration": FgaFineTuneCaption(
            category: .osReplaced, text: "タップは mirroir-mcp の tap で送るため、長さは指定できません"),
        "swipeDuration": FgaFineTuneCaption(
            category: .osReplaced, text: "スワイプは用途ごとに Rust が470msで送るため、時間は指定できません"),
        "debugMode": FgaFineTuneCaption(
            category: .displayOnly, text: "周回中の認識範囲をミラーリング上に枠で表示し、画像・ログの保存は増えません")
    ]

    static let unavailableCaption = FgaFineTuneCaption(
        category: .unsupported, text: "実効値を確認できません（fgo を確認してください）")

    /// The caption key of an adapter field: its last part, such as `tap_ms`
    /// for `timing.gestures.tap_ms`.
    static func key(for field: String) -> String {
        String(field.split(separator: ".").last ?? Substring(field))
    }

    /// The settings screen's name for a rejected adapter field.
    static func title(for field: String) -> String {
        switch field {
        case "similarity.minimum": return "基本類似度 (minSimilarity)"
        case "similarity.mlb": return "凸判定類似度 (mlbSimilarity)"
        case "similarity.stage_counter": return "Wave 表示類似度 (stageCounterSimilarity)"
        case "similarity.np_card_type": return "宝具カード色類似度 (npCardTypeSimilarity)"
        case "similarity.np_card_detection": return "宝具検出類似度 (npCardDetectionSimilarity)"
        case "timing.wait_percent": return "全体待機倍率 (waitMultiplier)"
        case "timing.skill_ms": return "スキル使用後待機 (skillDelay)"
        case "timing.before_turn_ms": return "ターン開始前待機 (waitBeforeTurn)"
        case "timing.before_cards_ms": return "カード選択前待機 (waitBeforeCards)"
        case "timing.after_swap_ms": return "オダチェン後待機 (waitAfterOrderChange)"
        case "timing.servant_details_wait_ms": return "サーヴァント詳細待機 (servantDetailsWait)"
        case "timing.gestures.tap_ms": return "タップ後待機 (clickWaitTime)"
        case "timing.gestures.swipe_ms": return "スワイプ後待機 (swipeWaitTime)"
        case "timing.raid_turn_delay_secs": return "レイドのターン待機 (raidTurnDelaySeconds)"
        case "game_area": return "ゲーム領域 (gameAreaMode)"
        default: return field
        }
    }
}

/// A setting that stays at the engine default until its 「上書き」 toggle is on.
struct FgaFineTuneOverride {
    /// The adapter field, such as `similarity.minimum`.
    let field: String
    let keyPath: WritableKeyPath<FgaFineTunePrefs, Int?>
    /// Where the override starts: the FGA default.
    let fgaValue: Int
    let range: ClosedRange<Int>
    let step: Int
    let unit: String

    static let similarity = [
        FgaFineTuneOverride(field: "similarity.minimum", keyPath: \.minSimilarity, fgaValue: 80,
                            range: 50...99, step: 1, unit: "%"),
        FgaFineTuneOverride(field: "similarity.mlb", keyPath: \.mlbSimilarity, fgaValue: 70,
                            range: 50...99, step: 1, unit: "%"),
        FgaFineTuneOverride(field: "similarity.stage_counter", keyPath: \.stageCounterSimilarity, fgaValue: 85,
                            range: 50...99, step: 1, unit: "%"),
        FgaFineTuneOverride(field: "similarity.np_card_type", keyPath: \.npCardTypeSimilarity, fgaValue: 70,
                            range: 50...99, step: 1, unit: "%"),
        FgaFineTuneOverride(field: "similarity.np_card_detection", keyPath: \.npCardDetectionSimilarity, fgaValue: 80,
                            range: 50...99, step: 1, unit: "%")
    ]

    static let skillDelay = FgaFineTuneOverride(
        field: "timing.skill_ms", keyPath: \.skillDelay, fgaValue: 500, range: 0...5000, step: 50, unit: "ms")

    var title: String { FgaFineTuneSettings.title(for: field) }

    /// On keeps a set value or starts from the FGA value; off is the engine default.
    func set(_ on: Bool, in prefs: inout FgaFineTunePrefs) {
        prefs[keyPath: keyPath] = on ? prefs[keyPath: keyPath] ?? fgaValue : nil
    }

    func caption(in report: FgaFineTuneReport) -> FgaFineTuneCaption {
        let key = FgaFineTuneSettings.key(for: field)
        return field.hasPrefix("similarity.") ? report.similarityCaption(key) : report.timingCaption(key)
    }
}

/// Runs the adapter off the main thread for the settings screen. Call
/// `refresh` on the main queue. At most one fgo runs per preview: a request
/// made meanwhile waits, replacing any older waiting one, and a result is
/// shown only when no newer request waits.
final class FgaFineTunePreviewModel: ObservableObject {
    @Published private(set) var report: FgaFineTuneReport?
    @Published private(set) var failed = false

    private struct Job {
        let request: FgaFineTuneRequest
        let fgoBinary: URL
        let workspaceRoot: URL
    }

    private var running = false
    private var waiting: Job?

    func refresh(request: FgaFineTuneRequest, fgoBinary: URL, workspaceRoot: URL) {
        let job = Job(request: request, fgoBinary: fgoBinary, workspaceRoot: workspaceRoot)
        if running {
            waiting = job
        } else {
            start(job)
        }
    }

    private func start(_ job: Job) {
        running = true
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let report = try? FgaFineTuneAdapter.run(job.request, fgoBinary: job.fgoBinary, workspaceRoot: job.workspaceRoot)
            DispatchQueue.main.async {
                guard let self else { return }
                if let next = self.waiting {
                    self.waiting = nil
                    self.start(next)
                    return
                }
                self.running = false
                self.report = report
                self.failed = report == nil
            }
        }
    }
}

extension FgaFineTunePreviewModel {
    /// Nothing reads as effective until the adapter has answered.
    func caption(_ make: (FgaFineTuneReport) -> FgaFineTuneCaption) -> FgaFineTuneCaption {
        guard !failed, let report else { return FgaFineTuneSettings.unavailableCaption }
        return make(report)
    }

    /// The base calibration's margins, from a preview of a request without
    /// custom margins; `nil` without a valid calibration or a report.
    var calibratedMargins: [Int]? {
        guard !failed, let area = report?.gameArea, area.source == "base",
              let margins = area.margins, margins.count == 4 else { return nil }
        return margins
    }

    /// The base calibration shown beside custom margins, or why they cannot
    /// be entered. The custom crop is what runs, so the base is a reference.
    var calibrationCaption: FgaFineTuneCaption {
        caption { report in
            switch report.gameArea.source {
            case "base":
                return report.calibrationReference ?? FgaFineTuneSettings.unavailableCaption
            case "rejected":
                return report.gameAreaCaption()
            case "none":
                return FgaFineTuneCaption(
                    category: .unsupported,
                    text: "キャリブレーションがないため、余白を入力できません（周回設定のベースYAMLに mirror_canvas が必要です）")
            default:
                return FgaFineTuneSettings.unavailableCaption
            }
        }
    }
}
