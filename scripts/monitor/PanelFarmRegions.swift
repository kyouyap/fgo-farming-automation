import AppKit
import SwiftUI

struct FarmRecognitionArea: Decodable, Equatable {
    enum Kind: String, Identifiable {
        case canvas, viewport, skills, master, cards

        var id: Self { self }

        var title: String {
            switch self {
            case .canvas: return "照合に使う枠"
            case .viewport: return "ゲーム領域"
            case .skills: return "サーヴァントスキル"
            case .master: return "マスタースキル"
            case .cards: return "中央のゲーム領域"
            }
        }

        var color: Color {
            switch self {
            case .canvas: return .secondary
            case .viewport: return .blue
            case .skills: return .green
            case .master: return .purple
            case .cards: return .orange
            }
        }

        var stroke: StrokeStyle {
            switch self {
            case .canvas: return StrokeStyle(lineWidth: 1)
            case .viewport: return StrokeStyle(lineWidth: 2)
            case .skills: return StrokeStyle(lineWidth: 2, dash: [6, 3])
            case .master: return StrokeStyle(lineWidth: 2, dash: [2, 3])
            case .cards: return StrokeStyle(lineWidth: 2, dash: [7, 3, 2, 3])
            }
        }
    }

    struct Region: Equatable, Identifiable {
        let id: Kind
        let rect: CGRect
    }

    struct Check: Equatable, Identifiable {
        enum Role: String, CaseIterable, Decodable {
            case fruitDialog = "fruit_dialog"
            case refillBottom = "refill_bottom"
            case refillTop = "refill_top"
            case refillList = "refill_list"
            case support, party, refresh, `repeat`, loot, defeat, win, result, hud, cards, attack, start, prompt

            var title: String {
                switch self {
                case .fruitDialog: return "AP回復の確認"
                case .refillBottom: return "AP回復一覧の下部"
                case .refillTop: return "AP回復一覧の上部"
                case .refillList: return "AP回復一覧"
                case .support: return "サポート選択"
                case .party: return "編成確認"
                case .refresh: return "サポート一覧の更新"
                case .repeat: return "連続出撃"
                case .loot: return "戦利品"
                case .defeat: return "敗北"
                case .win: return "勝利"
                case .result: return "リザルト"
                case .hud: return "戦闘中の表示"
                case .cards: return "コマンドカード"
                case .attack: return "攻撃ボタン"
                case .start: return "出撃ボタン"
                case .prompt: return "絆レベルアップの案内"
                }
            }
        }

        fileprivate enum CodingKeys: String, CodingKey {
            case role, rect, matched
        }

        let role: Role
        let rect: CGRect
        let matched: Bool

        var id: Role { role }
    }

    let pixels: CGSize
    let capturedAtMS: Int64
    let regions: [Region]
    let checks: [Check]

    private enum CodingKeys: String, CodingKey {
        case pixels, canvas, viewport, skills, master, cards, checks
        case capturedAtMS = "captured_at_ms"
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        let dimensions = try values.decode([Int].self, forKey: .pixels)
        guard dimensions.count == 2, (1...16_384).contains(dimensions[0]),
              (1...16_384).contains(dimensions[1]) else {
            throw DecodingError.dataCorruptedError(forKey: .pixels, in: values,
                                                   debugDescription: "Invalid farm frame size")
        }
        pixels = CGSize(width: dimensions[0], height: dimensions[1])
        capturedAtMS = try values.decode(Int64.self, forKey: .capturedAtMS)

        func rectangle(_ coordinates: [Int], for key: CodingKeys, within bounds: CGRect) throws -> CGRect {
            if coordinates.count == 4, coordinates.allSatisfy({ (0...16_384).contains($0) }),
               coordinates[2] > 0, coordinates[3] > 0 {
                let rect = CGRect(x: coordinates[0], y: coordinates[1],
                                  width: coordinates[2], height: coordinates[3])
                if bounds.contains(rect) { return rect }
            }
            throw DecodingError.dataCorruptedError(forKey: key, in: values,
                                                   debugDescription: "Farm recognition rectangle exceeds its frame")
        }

        let canvas = try rectangle(values.decode([Int].self, forKey: .canvas),
                                   for: .canvas, within: CGRect(origin: .zero, size: pixels))
        let viewport = try rectangle(values.decode([Int].self, forKey: .viewport), for: .viewport, within: canvas)
        var regions = [Region(id: .canvas, rect: canvas), Region(id: .viewport, rect: viewport)]
        for (kind, key) in [(Kind.skills, CodingKeys.skills), (.master, .master), (.cards, .cards)] {
            if let coordinates = try values.decodeIfPresent([Int].self, forKey: key) {
                let rect = try rectangle(coordinates, for: key, within: canvas)
                guard rect.minY == viewport.minY, rect.size == viewport.size else {
                    throw DecodingError.dataCorruptedError(forKey: key, in: values,
                                                           debugDescription: "Inconsistent farm recognition crop")
                }
                regions.append(Region(id: kind, rect: rect))
            }
        }
        self.regions = regions

        func readChecks() throws -> [Check] {
            var items = try values.nestedUnkeyedContainer(forKey: .checks)
            let limit = Check.Role.allCases.count
            var roles = Set<Check.Role>()
            var checks: [Check] = []
            while !items.isAtEnd {
                guard checks.count < limit else {
                    throw DecodingError.dataCorruptedError(forKey: .checks, in: values,
                                                           debugDescription: "Too many farm recognition checks")
                }
                let item = try items.nestedContainer(keyedBy: Check.CodingKeys.self)
                let role = try item.decode(Check.Role.self, forKey: .role)
                guard roles.insert(role).inserted else {
                    throw DecodingError.dataCorruptedError(forKey: .checks, in: values,
                                                           debugDescription: "Duplicate farm recognition role")
                }
                let rect = try rectangle(item.decode([Int].self, forKey: .rect), for: .checks, within: canvas)
                let matched = try item.decode(Bool.self, forKey: .matched)
                checks.append(Check(role: role, rect: rect, matched: matched))
            }
            return checks
        }
        checks = (try? readChecks()) ?? []
    }

    func check(for role: Check.Role?) -> Check? {
        checks.first { $0.role == role }
    }

    func position(_ rect: CGRect, in frame: CGRect) -> CGRect {
        let scale = frame.width / pixels.width
        return CGRect(x: frame.minX + rect.minX * scale, y: frame.minY + rect.minY * scale,
                      width: rect.width * scale, height: rect.height * scale)
    }
}

// The diagnostic is optional. Invalid coordinates must not disable the main status or stop button.
struct FarmRecognitionPayload: Decodable {
    let area: FarmRecognitionArea?

    init(from decoder: Decoder) {
        area = try? FarmRecognitionArea(from: decoder)
    }
}

enum FarmRecognitionDisplay: Equatable {
    case noProfile, waiting, inactive, missing, expired
    case visible(FarmRecognitionArea, until: ContinuousClock.Instant)

    static func current(_ snapshot: Snapshot?, for selection: Selection,
                        now: Date = .now, instant: ContinuousClock.Instant = .now) -> Self {
        guard let snapshot,
              URL(fileURLWithPath: snapshot.profile).resolvingSymlinksInPath()
                == selection.profile.resolvingSymlinksInPath(),
              selection.run == nil || selection.run == snapshot.runId else { return .missing }
        guard snapshot.state == "実行中" || snapshot.state == "応答確認",
              snapshot.pid > 0, !snapshot.runId.isEmpty else { return .inactive }
        guard let area = snapshot.recognition_area?.area else { return .missing }
        let age = now.timeIntervalSince1970 * 1_000 - Double(area.capturedAtMS)
        guard area.capturedAtMS > 0, 0...4_000 ~= age else { return .expired }
        return .visible(area, until: instant + .seconds((4_000 - age) / 1_000))
    }

    func presented(at instant: ContinuousClock.Instant = .now) -> Self {
        if case .visible(_, let deadline) = self, instant >= deadline { return .expired }
        return self
    }

    var description: String {
        switch self {
        case .noProfile: return "モニターで周回YAMLを選んでください。"
        case .waiting: return "周回状態の更新を待っています。"
        case .inactive: return "周回が実行されている間だけ表示します。"
        case .missing: return "現在の認識範囲を確認できません。周回状態と画面の認識を待っています。"
        case .expired: return "認識範囲の情報が古くなりました。次の更新を待っています。"
        case .visible: return ""
        }
    }
}

@MainActor
final class FarmRegionsWindow: NSObject, ObservableObject, NSWindowDelegate {
    static let contentSize = NSSize(width: 510, height: 470)
    @Published private(set) var display = FarmRecognitionDisplay.noProfile
    private(set) var pollToken: UUID?
    private var window: NSWindow?

    func open(hasProfile: Bool) {
        if window == nil {
            display = hasProfile ? .waiting : .noProfile
            pollToken = UUID()
            let opened = NSWindow(contentViewController: NSHostingController(rootView: FarmRegionsView(source: self)))
            opened.title = "周回中の認識範囲"
            opened.isReleasedWhenClosed = false
            opened.delegate = self
            opened.setContentSize(Self.contentSize)
            opened.center()
            window = opened
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    func reset() {
        guard pollToken != nil else { return }
        pollToken = UUID()
        display = .waiting
    }

    func receive(_ snapshot: Snapshot?, for selection: Selection, token: UUID?) {
        guard let token, token == pollToken else { return }
        display = .current(snapshot, for: selection)
    }

    func windowWillClose(_ notification: Notification) {
        pollToken = nil
        display = .noProfile
        window = nil
    }
}

private struct FarmRegionsView: View {
    @ObservedObject var source: FarmRegionsWindow

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("周回モニターの状態から、認識に使った範囲を図で表示します。")
                .foregroundStyle(.secondary)
            TimelineView(.periodic(from: .now, by: 0.5)) { _ in
                let display = source.display.presented()
                if case .visible(let area, _) = display {
                    FarmRegionsDiagram(area: area).id(source.pollToken)
                } else {
                    Text(display.description).frame(maxWidth: .infinity, minHeight: 220, alignment: .center)
                }
            }
        }
        .padding(18)
        .frame(width: FarmRegionsWindow.contentSize.width, height: FarmRegionsWindow.contentSize.height, alignment: .topLeading)
    }
}

struct FarmRegionsDiagram: View {
    let area: FarmRecognitionArea
    @State private var selectedRole: FarmRecognitionArea.Check.Role?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("画像サイズ \(Int(area.pixels.width))×\(Int(area.pixels.height)) px")
                .font(.caption).foregroundStyle(.secondary)
            Canvas { context, size in
                let fitted = PanelRegionReport.fit(image: area.pixels, in: size)
                context.fill(Path(fitted), with: .color(.secondary.opacity(0.1)))
                for region in area.regions {
                    context.stroke(Path(area.position(region.rect, in: fitted)),
                                   with: .color(region.id.color), style: region.id.stroke)
                }
                if let check = area.check(for: selectedRole) {
                    context.stroke(Path(area.position(check.rect, in: fitted)),
                                   with: .color(checkColor(check.matched)), style: checkStroke(check.matched))
                }
            }
            .frame(height: 220)
            .accessibilityHidden(true)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 130), alignment: .leading)], alignment: .leading) {
                ForEach(area.regions) { region in
                    HStack(spacing: 6) {
                        LegendStroke()
                            .stroke(region.id.color, style: region.id.stroke)
                            .frame(width: 18, height: 8)
                            .accessibilityHidden(true)
                        Text(region.id.title).font(.caption)
                    }
                }
            }
            .accessibilityLabel("認識範囲の凡例")
            if !area.checks.isEmpty {
                Picker("照合項目 \(area.checks.count)件", selection: $selectedRole) {
                    Text("表示しない").tag(nil as FarmRecognitionArea.Check.Role?)
                    ForEach(area.checks) { check in
                        Text("\(check.role.title)（\(checkStatus(check.matched))）").tag(Optional(check.role))
                    }
                }
                .pickerStyle(.menu)
                HStack(spacing: 14) {
                    checkLegend(true)
                    checkLegend(false)
                }
                Text("未一致には手本が未登録の場合も含まれます。")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .onChange(of: area.checks.map(\.role)) {
            if area.check(for: selectedRole) == nil { selectedRole = nil }
        }
    }

    private func checkStatus(_ matched: Bool) -> String { matched ? "一致" : "未一致" }

    private func checkColor(_ matched: Bool) -> Color { matched ? .mint : .red }

    private func checkStroke(_ matched: Bool) -> StrokeStyle {
        StrokeStyle(lineWidth: 3, dash: matched ? [] : [6, 4])
    }

    private func checkLegend(_ matched: Bool) -> some View {
        HStack(spacing: 6) {
            LegendStroke()
                .stroke(checkColor(matched), style: checkStroke(matched))
                .frame(width: 18, height: 8)
                .accessibilityHidden(true)
            Text(checkStatus(matched)).font(.caption)
        }
    }
}

private struct LegendStroke: Shape {
    func path(in rect: CGRect) -> Path {
        Path { path in
            path.move(to: CGPoint(x: rect.minX, y: rect.midY))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
        }
    }
}
