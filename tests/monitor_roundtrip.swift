import AppKit
import Foundation
import SwiftUI

@main
@MainActor
struct Roundtrip {
    static func main() async throws {
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        switch CommandLine.arguments.dropFirst().first {
        case "--mock-mirror": try mirrorFixture(root)
        case "--material-preview": try await materialPreview(root)
        case "--panel-preview": try await panelPreview(root)
        case "--import-turns": try importTurns(root)
        case "--confirmation-only": try departureApproval(root)
        case "--pause-only": try pauseControls(root)
        case "--farm-status-pair":
            let data = FileHandle.standardInput.readDataToEndOfFile()
            let snapshots = try JSONDecoder().decode([Snapshot].self, from: data)
            precondition(snapshots.count == 2)
            let live = snapshots[0]
            let profile = URL(fileURLWithPath: live.profile)
            let selection = Selection(profile: profile, run: "area-check")
            guard let epoch = live.recognition_area?.area?.capturedAtMS else { fatalError("Missing sample") }
            let time = Date(timeIntervalSince1970: Double(epoch + 500) / 1000)
            guard case .visible(let diagram, _) = FarmRecognitionDisplay.current(live, for: selection, now: time)
            else { fatalError("Rust status is not visible") }
            precondition(diagram.regions.first { $0.id == .cards }?.rect == CGRect(x: 64, y: 29, width: 522, height: 294))
            precondition(diagram.check(for: .cards)?.matched == true)
            precondition(diagram.check(for: .support)?.matched == false)
            precondition(FarmRecognitionDisplay.current(snapshots[1], for: selection, now: time) == .missing)
            print("Swift showed and cleared the live Rust farm-status regions")
        case "--farm-regions-only": try farmRegions(root)
        case nil:
            try farmRegions(root)
            try importTurns(root)
            try questRoundtrip(root)
            try departureApproval(root)
            try pauseControls(root)
            try await panelEditorAndDetection(root)
        default: fatalError("Unknown smoke test command")
        }
    }

    private static func pauseControls(_ root: URL) throws {
        let profile = root.appendingPathComponent("pause fixture.yaml")
        let target = Selection(profile: profile, run: "fixture")
        var payload: [String: Any] = [
            "state": "実行中", "detail": "", "victory": "", "updated": "", "quest": "周回",
            "runId": "fixture", "pid": 123, "modes": [], "processToken": "stop-fixture",
            "wins": 0, "departures": 1, "refresh": 0, "profile": profile.path, "runs": [],
            "canStart": false, "canCheckResume": false, "events": [],
        ]
        func snapshot() throws -> Snapshot {
            try JSONDecoder().decode(Snapshot.self, from: JSONSerialization.data(withJSONObject: payload))
        }
        let legacy = try snapshot()
        precondition(Monitor.controlArguments("pause", legacy, target) == nil)
        payload["pauseState"] = "available"
        payload["pauseEpoch"] = 5
        let running = try snapshot()
        precondition(Monitor.controlArguments("pause", running, target) == target.arguments + [
            "control", "fixture", "123", "pause", "--process-token", "stop-fixture", "--pause-epoch", "5",
        ])
        precondition(Monitor.controlArguments("continue", running, target) == nil)
        payload["state"] = "一時停止"
        payload["pauseState"] = "display_sleep"
        payload["pauseEpoch"] = 6
        let paused = try snapshot()
        precondition(Monitor.controlArguments("pause", paused, target) == nil)
        precondition(Monitor.controlArguments("continue", paused, target) == target.arguments + [
            "control", "fixture", "123", "continue", "--process-token", "stop-fixture", "--pause-epoch", "6",
        ])
        precondition(Monitor.controlArguments("continue", paused, Selection(profile: profile, run: "other")) == nil)
        precondition(Monitor.controlArguments("stop", paused, target) == target.arguments + [
            "control", "fixture", "123", "stop", "--process-token", "stop-fixture",
        ])
    }

    private static func farmRegions(_ root: URL) throws {
        let profile = root.appendingPathComponent("synthetic profile.yaml")
        let selection = Selection(profile: profile, run: "farm-fixture")
        let epochMS: Int64 = 1_800_000_000_123
        let now = Date(timeIntervalSince1970: Double(epochMS + 1_000) / 1_000)
        let instant = ContinuousClock.now
        var payload: [String: Any] = [
            "state": "実行中", "detail": "", "victory": "", "updated": "", "quest": "周回",
            "runId": "farm-fixture", "pid": 123, "modes": [],
            "wins": 2, "departures": 3, "refresh": 0, "profile": profile.path, "runs": [],
            "canStart": false, "canCheckResume": false, "events": [],
        ]
        let area: [String: Any] = [
            "captured_at_ms": epochMS, "pixels": [868, 440],
            "canvas": [10, 5, 825, 430], "viewport": [98, 39, 697, 392],
            "skills": [70, 39, 697, 392], "master": [80, 39, 697, 392],
            "cards": [100, 39, 697, 392],
        ]
        func read() throws -> Snapshot {
            try JSONDecoder().decode(Snapshot.self, from: JSONSerialization.data(withJSONObject: payload))
        }
        func display(for target: Selection = selection, time: Date = now) throws -> FarmRecognitionDisplay {
            try .current(read(), for: target, now: time, instant: instant)
        }

        let withoutArea = try display()
        precondition(withoutArea == .missing)
        payload["recognition_area"] = NSNull()
        let nullArea = try display()
        precondition(nullArea == .missing)
        payload["recognition_area"] = area
        guard case .visible(let preview, _) = try display() else { fatalError("Valid crop data rejected") }
        precondition(preview.regions.map(\.id) == [.canvas, .viewport, .skills, .master, .cards])
        let fitted = PanelRegionReport.fit(image: preview.pixels, in: CGSize(width: 434, height: 260))
        precondition(fitted == CGRect(x: 0, y: 20, width: 434, height: 220))
        precondition(preview.position(preview.regions[1].rect, in: fitted) == CGRect(x: 49, y: 39.5, width: 348.5, height: 196))
        precondition(preview.position(preview.regions[2].rect, in: fitted).minX == 35)
        precondition(preview.checks.isEmpty)
        let fresh = try display().presented(at: instant + .seconds(2))
        let expired = try display().presented(at: instant + .seconds(4))
        let oldSample = try display(time: now + 5)
        let futureSample = try display(time: now - 2)
        precondition(fresh != .expired && expired == .expired && oldSample == .expired && futureSample == .expired)

        let otherRun = try display(for: Selection(profile: profile, run: "other"))
        let otherProfile = try display(for: Selection(profile: root.appendingPathComponent("other.yaml"),
                                                      run: selection.run))
        precondition(otherRun == .missing && otherProfile == .missing)
        payload["state"] = "停止"
        let stopped = try display()
        precondition(stopped == .inactive)
        payload["state"] = "実行中"
        payload["pid"] = 0
        let inactivePID = try display()
        precondition(inactivePID == .inactive)
        payload["pid"] = 123

        let support: [String: Any] = ["role": "support", "rect": [12, 10, 40, 20], "matched": true]
        let cards: [String: Any] = ["role": "cards", "rect": [720, 365, 70, 40], "matched": false]
        func diagram(with checks: Any) throws -> FarmRecognitionArea {
            payload["recognition_area"] = area.merging(["checks": checks]) { _, new in new }
            let snapshot = try read()
            precondition(snapshot.wins == 2)
            guard case .visible(let result, _) = FarmRecognitionDisplay.current(snapshot, for: selection, now: now) else {
                fatalError("Optional checks hid the recognition diagram")
            }
            precondition(result.regions == preview.regions && result.pixels == preview.pixels)
            return result
        }
        let withChecks = try diagram(with: [support, cards])
        precondition(withChecks.checks.map(\.role) == [.support, .cards])
        precondition(withChecks.check(for: nil) == nil && withChecks.check(for: .attack) == nil)
        let selectedSupport = withChecks.check(for: .support)!
        precondition(selectedSupport.matched)
        precondition(withChecks.check(for: .cards)?.matched == false)
        precondition(withChecks.position(selectedSupport.rect, in: fitted) == CGRect(x: 6, y: 25, width: 20, height: 10))

        let roles = ["fruit_dialog", "refill_bottom", "refill_top", "refill_list", "support", "party",
                     "refresh", "repeat", "loot", "defeat", "win", "result", "hud", "cards", "attack", "start", "prompt"]
        let allChecks = roles.map { support.merging(["role": $0]) { _, new in new } }
        let withEveryCheck = try diagram(with: allChecks)
        let host = NSHostingView(rootView: FarmRegionsDiagram(area: withEveryCheck)
            .frame(width: FarmRegionsWindow.contentSize.width - 36).fixedSize(horizontal: false, vertical: true))
        // Header, spacing and both outer insets must fit even when all roles are present.
        precondition(host.fittingSize.height + 68 <= FarmRegionsWindow.contentSize.height)
        precondition(withEveryCheck.checks.map(\.role.rawValue) == roles)
        for invalid: Any in [
            NSNull(), support, [support, support], allChecks + [cards],
            [cards, support.merging(["role": "unknown"]) { _, new in new }],
            [cards, support.merging(["matched": 1]) { _, new in new }],
            [cards, support.merging(["matched": "true"]) { _, new in new }],
            [cards, support.merging(["rect": [0, 8, 40, 20]]) { _, new in new }],
            [cards, support.merging(["rect": [800, 8, 36, 20]]) { _, new in new }],
            [cards, support.merging(["rect": [Int.max, 10, 0, 20]]) { _, new in new }],
        ] {
            let withoutChecks = try diagram(with: invalid)
            precondition(withoutChecks.checks.isEmpty)
        }

        for changes: [String: Any] in [
            ["pixels": [0, 440]], ["pixels": [868, 440, 22]], ["pixels": [Int.max, 440]],
            ["canvas": [0, 0, 869, 440]], ["viewport": [0, 39, 697, 392]],
            ["master": [0, 39, 697, 392]], ["cards": [100, 30, 697, 392]], ["skills": [Int.max, 0, 1, 1]],
            ["skills": [70, 39, 698, 392]], ["viewport": NSNull()], ["captured_at_ms": "old"],
        ] {
            payload["recognition_area"] = area.merging(changes) { _, new in new }
            let snapshot = try read()
            precondition(snapshot.recognition_area?.area == nil && snapshot.wins == 2)
            let unavailable = try display()
            precondition(unavailable == .missing)
        }

        var gameOnly = area
        ["skills", "master", "cards"].forEach { gameOnly.removeValue(forKey: $0) }
        payload["recognition_area"] = gameOnly
        guard case .visible(let basic, _) = try display() else { fatalError("Optional crops were required") }
        precondition(basic.regions.map(\.id) == [.canvas, .viewport])
        precondition(FarmRecognitionDisplay.current(nil, for: selection) == .missing)
        let closed = FarmRegionsWindow()
        try closed.receive(read(), for: selection, token: UUID())
        precondition(closed.display == .noProfile && closed.pollToken == nil)
        print("Farm status diagram fits screenshot-local crops, limits optional checks, and clears stale observations")
    }

    private static func importTurns(_ root: URL) throws {
        let source = root.appendingPathComponent("source.yaml")
        let original = try Data(contentsOf: source)
        let before = try FileManager.default.contentsOfDirectory(atPath: root.path).sorted()
        let yaml = try QuestFile.importTurns("t2a3n14,0,#,x236", root: root)
        precondition(yaml == """
        turns:
        - wave: 1
          actions:
          - enemy_target: 2
          - skill:
              servant: 1
              slot: 1
              target: 3
          - np: 1
          cards_before_np: 1
        - wave: 1
          actions: []
        - wave: 2
          actions:
          - master_skill:
              slot: 3
              order_change:
                front: 2
                back: 6
          - np: 3

        """, yaml)
        let empty = try QuestFile.importTurns("", root: root)
        precondition(empty == "turns:\n- wave: 1\n  actions: []\n")
        let charge = try QuestFile.importTurns("o25", root: root)
        precondition(charge.contains("command_spell_np: 2") && !charge.contains("limit:"))
        for (command, diagnostic) in [("ao", "skillCommand byte 3: command spell target"), ("--help", "skillCommand byte 1"), ("a\0o", "NUL")] {
            do {
                _ = try QuestFile.importTurns(command, root: root)
                fatalError("Invalid FGA command produced a preview")
            } catch {
                precondition(error.localizedDescription.contains(diagnostic), error.localizedDescription)
            }
        }
        do {
            _ = try QuestFile.importTurns("a", root: root.appendingPathComponent("missing"))
            fatalError("Missing CLI produced a preview")
        } catch {
            precondition(error.localizedDescription.contains("fgo を起動できません"), error.localizedDescription)
        }
        let after = try FileManager.default.contentsOfDirectory(atPath: root.path).sorted()
        let saved = try Data(contentsOf: source)
        precondition(before == after && saved == original)
        print("FGA conversion returned the expected turns, reported input errors, and left the workspace untouched")
    }

    private static func questRoundtrip(_ root: URL) throws {
        let profile = root.appendingPathComponent("settings/別の編成.yaml")
        let bytes = try Data(contentsOf: root.appendingPathComponent("source.yaml"))
        let text = String(decoding: bytes, as: UTF8.self)
        try QuestFile.saveCopy(text, to: profile, root: root)
        let reopened = try Data(contentsOf: profile)
        precondition(reopened == bytes)
        _ = try QuestFile.validate(String(decoding: reopened, as: UTF8.self), root: root)
        do {
            try QuestFile.saveCopy(text + "\n# overwritten", to: profile, root: root)
            fatalError("Overwrote a saved quest")
        } catch {}
        let bad = root.appendingPathComponent("settings/bad.yaml")
        do {
            try QuestFile.saveCopy("version: 1\nquest: Missing", to: bad, root: root)
            fatalError("Accepted incomplete settings")
        } catch {}
        precondition(!FileManager.default.fileExists(atPath: bad.path))
        precondition(Selection.restored(in: root) == nil)
        try Selection(profile: profile, run: "stale").remember(in: root)
        guard let selection = Selection.restored(in: root) else { fatalError("Missing saved profile") }
        precondition(selection.run == nil && selection.profile.path == profile.resolvingSymlinksInPath().path)
        precondition(Selection.restored(in: root.appendingPathComponent("settings")) == nil)
        try Selection(profile: bad).remember(in: root)
        precondition(Selection.restored(in: root) == nil)
        try selection.remember(in: root)
        let snapshot = try JSONDecoder().decode(Snapshot.self, from: Monitor.request(root: root, arguments: selection.arguments))
        precondition(snapshot.runId == "fixture" && snapshot.wins == 3 && snapshot.departures == 3)
        precondition(snapshot.budgets == nil && snapshot.pid == 0 && snapshot.processToken == nil)
        precondition(!snapshot.canStart && snapshot.modes.isEmpty)
        print("Quest editor round-trip and legacy monitor state OK")
    }

    private static func departureApproval(_ root: URL) throws {
        let profile = root.appendingPathComponent("source.yaml")
        let target = Selection(profile: profile, run: "fixture")
        var payload: [String: Any] = [
            "state": "実行中", "detail": "", "victory": "", "updated": "", "quest": "周回",
            "runId": "fixture", "processToken": "stop-test", "pid": 123,
            "modes": [], "wins": 0, "departures": 0, "refresh": 0, "profile": profile.path,
            "runs": [], "canStart": false, "canCheckResume": false, "events": [],
        ]
        func snapshot() throws -> Snapshot {
            try JSONDecoder().decode(Snapshot.self, from: JSONSerialization.data(withJSONObject: payload))
        }
        let before = try snapshot()
        precondition(Monitor.controlArguments("approve-departure", before, target) == nil)
        precondition(Monitor.controlArguments("approve-quartz", before, target) == nil)
        payload["confirmation"] = ["runId": "fixture", "challenge": "ask-current", "kind": "quest_open"]
        let pending = try snapshot()
        precondition(pending.confirmation?.kind == .questOpen)
        for (mode, answer) in [("approve-departure", "approve"), ("reject-departure", "reject")] {
            precondition(Monitor.controlArguments(mode, pending, target) == target.arguments + [
                "departure", "fixture", "123", "--process-token", "stop-test",
                "--challenge", "ask-current", answer,
            ])
        }
        // A run started from the app's start dialog has no run id: its answer is sent
        // only after FgaRunControls.controlRun adopts the prompt's run.
        let unbound = Selection(profile: profile)
        let adopted = Selection(profile: profile, run: FgaRunControls.controlRun(
            selectionRun: nil, selectionProfile: profile.path,
            snapshotRun: pending.runId, snapshotProfile: pending.profile))
        for (mode, answer) in [("approve-departure", "approve"), ("reject-departure", "reject")] {
            precondition(Monitor.controlArguments(mode, pending, unbound) == nil)
            precondition(Monitor.controlArguments(mode, pending, adopted) == target.arguments + [
                "departure", "fixture", "123", "--process-token", "stop-test",
                "--challenge", "ask-current", answer,
            ])
        }
        precondition(Monitor.controlArguments("approve-departure", pending,
                     Selection(profile: profile, run: "old-run")) == nil)
        precondition(Monitor.controlArguments("stop", pending, target) == target.arguments + [
            "control", "fixture", "123", "stop", "--process-token", "stop-test",
        ])
        precondition(Monitor.controlArguments("approve-command-spell", pending, target) == nil)
        precondition(Monitor.controlArguments("approve-quartz", pending, target) == nil)
        for slot in 1...3 {
            payload["confirmation"] = ["runId": "fixture", "challenge": "ask-spell-\(slot)", "kind": "command_spell\(slot)"]
            let spell = try snapshot()
            precondition(spell.confirmation?.kind.commandSpellSlot == slot)
            precondition(spell.confirmation?.kind.title.contains("前衛 \(slot)") == true)
            precondition(Monitor.controlArguments("approve-departure", spell, target) == nil)
            precondition(Monitor.controlArguments("reject-departure", spell, target) == nil)
            precondition(Monitor.controlArguments("approve-quartz", spell, target) == nil)
            for (mode, answer) in [("approve-command-spell", "approve"), ("reject-command-spell", "reject")] {
                precondition(Monitor.controlArguments(mode, spell, target) == target.arguments + [
                    "command-spell", "fixture", "123", "--process-token", "stop-test",
                    "--challenge", "ask-spell-\(slot)", "--slot", String(slot), answer
                ])
            }
        }
        payload["confirmation"] = ["runId": "fixture", "challenge": "ask-quartz", "kind": "quartz"]
        payload["budgets"] = [["kind": "quartz", "left": 2, "limit": 3]]
        let quartz = try snapshot()
        precondition(quartz.confirmation?.kind == .quartz && quartz.confirmation?.kind.commandSpellSlot == nil)
        precondition(quartz.confirmation?.kind.approval.button == "聖晶石を1個使う")
        precondition(quartz.budgets?.first?.label == "聖晶石" && quartz.budgets?.first?.isQuartz == true)
        for (mode, answer) in [("approve-quartz", "approve"), ("reject-quartz", "reject")] {
            precondition(Monitor.controlArguments(mode, quartz, target) == target.arguments + [
                "quartz", "fixture", "123", "--process-token", "stop-test", "--challenge", "ask-quartz", answer,
            ])
        }
        for mode in ["approve-departure", "reject-departure", "approve-command-spell", "reject-command-spell"] {
            precondition(Monitor.controlArguments(mode, quartz, target) == nil)
        }
        precondition(Monitor.controlArguments("approve-quartz", quartz, Selection(profile: profile, run: "other")) == nil)
        precondition(Monitor.controlArguments("approve-quartz", quartz,
                     Selection(profile: root.appendingPathComponent("other.yaml"), run: "fixture")) == nil)
        payload["confirmation"] = ["runId": "old", "challenge": "ask-quartz", "kind": "quartz"]
        let old = try snapshot()
        precondition(Monitor.controlArguments("approve-quartz", old, target) == nil)
        payload["confirmation"] = ["runId": "fixture", "challenge": "", "kind": "quartz"]
        let noChallenge = try snapshot()
        precondition(Monitor.controlArguments("approve-quartz", noChallenge, target) == nil)
        payload["confirmation"] = ["runId": "fixture", "challenge": "different", "kind": "quartz"]
        payload["processToken"] = NSNull()
        let noToken = try snapshot()
        precondition(Monitor.controlArguments("approve-quartz", noToken, target) == nil)
        print("Departure controls require a displayed challenge and preserve the stop action")
        print("Command spell controls bind the displayed front slot to their own challenge and command")
        print("Quartz controls send an isolated one-crystal answer bound to the prompt, run, profile and process")
    }

    private static func panelEditorAndDetection(_ root: URL) async throws {
        let original = root.appendingPathComponent("settings/パネル original.yaml")
        let copy = root.appendingPathComponent("settings/パネルコピー.yaml")
        let draft = try String(contentsOf: original, encoding: .utf8)
        let before = root.appendingPathComponent("settings/受取 確認.png")
        let unknown = root.appendingPathComponent("settings/unknown.png")
        try frame(seed: 1).write(to: before)
        try frame(seed: 2).write(to: root.appendingPathComponent("settings/受取 結果.png"))
        try frame(seed: 3).write(to: unknown)

        let missingAsset = root.appendingPathComponent("settings/未検証.yaml")
        do {
            let invalid = draft.replacingOccurrences(of: #"image: "受取 確認.png""#, with: "image: missing.png")
            try PanelTaskFile.saveCopy(invalid, root: root, original: original, to: missingAsset)
            fatalError("Panel editor saved a copy with a missing reference image")
        } catch PanelTaskFile.Failure.invalid(let reason) {
            precondition(!reason.isEmpty)
        }
        precondition(!FileManager.default.fileExists(atPath: missingAsset.path))
        try PanelTaskFile.saveCopy(draft, root: root, original: original, to: copy)
        let reopened = try String(contentsOf: copy, encoding: .utf8)
        precondition(reopened == draft)
        let source = try String(contentsOf: original, encoding: .utf8)
        precondition(source == draft)

        let detector = ModeDetectionSession(root: root)
        detector.chooseProfiles([copy], kind: .panel)
        detector.chooseImage(before)
        detector.detect()
        try await waitUntilIdle { detector.busy }
        guard case .suggested(let match, nil) = detector.phase else { fatalError("Saved gift PNG was not identified: \(detector.phase)") }
        precondition(match.mode == .gifts && match.screen == "gift")
        precondition(match.profile == copy.resolvingSymlinksInPath().path, match.profile)
        detector.chooseImage(unknown)
        detector.detect()
        try await waitUntilIdle { detector.busy }
        guard case .failed(let reason) = detector.phase, reason.contains("登録済みの画面に一致しません") else {
            fatalError("Expected no matching screen for the unregistered PNG: \(detector.phase)")
        }
        let regions = PanelRegionsSession(root: root)
        regions.chooseTask(copy)
        regions.chooseImage(before)
        regions.read()
        try await waitUntilIdle {
            if case .loading = regions.phase { return true }
            return false
        }
        guard case .ready(_, let overlay) = regions.phase else {
            fatalError("Expected a report for the saved gift screen")
        }
        precondition(overlay.image.width == 320 && overlay.image.height == 180)
        precondition(overlay.report.size == [320, 180])
        let panels = overlay.report.panels
        precondition(panels.count == 2 && panels[0].screen == "gift")
        precondition(panels[0].regions.count == 6 && panels[0].regions.allSatisfy { $0.status == .matched })
        precondition(panels[0].regions[1].rect == [200, 120, 60, 25])
        precondition(panels[1].screen == "gift_result" && panels[1].regions[0].status == .missing)
        print("Region overlay used the saved PNG and distinguished the gift screen from its result")
        print("Panel editor validated relative assets, and detect-mode accepted only the matching PNG")
    }

    private static func materialPreview(_ root: URL) async throws {
        let session = PanelMaterialSession(root: root)
        session.chooseImage(URL(fileURLWithPath: CommandLine.arguments[2]))
        session.chooseDrawable(URL(fileURLWithPath: CommandLine.arguments[3]))
        session.read()
        try await waitUntilIdle {
            if case .loading = session.phase { return true }
            return false
        }
        guard case .ready(let id, let preview) = session.phase,
              let item = preview.candidates.first(where: { $0.key == "ghost_lantern" }) else {
            fatalError("Missing material preview")
        }
        precondition(item.row == 1 && item.column == 2)
        let folder = root.appendingPathComponent("settings")
        let file = try session.save(item.id, from: id, to: folder)
        precondition(file.lastPathComponent == "loot-ghost_lantern-icon.png")
        let image = try Data(contentsOf: file)
        precondition(!image.isEmpty)
        do {
            _ = try session.save(item.id, from: id, to: folder)
            fatalError("Replaced a registered material")
        } catch {
            let after = try Data(contentsOf: file)
            precondition(image == after)
        }
        print("Monitor saved a pinned material candidate once and refused replacement")
    }

    private static func panelPreview(_ root: URL) async throws {
        let task = root.appendingPathComponent("settings/パネルコピー.yaml").resolvingSymlinksInPath()
        let session = PanelSession(root: root) { sendsInput in
            precondition(!sendsInput, "Preview attempted to send input")
            return nil
        }
        session.choose(task)
        var firstToken: String?
        for run in [PanelRun.once, .batch(3)] {
            session.setRun(run)
            session.preview()
            try await waitUntilIdle { session.busy }
            guard case .preview(let preview) = session.phase else { fatalError("No panel offer: \(session.phase)") }
            let offer = preview.offer
            precondition(preview.file == task && offer.run == run)
            precondition(offer.summary.job == "smoke-gifts" && offer.summary.policy.mode == .gifts)
            precondition(offer.confirmation.title == "プレゼント受取" && !offer.opensDialog)
            precondition(offer.confirmation.fields.contains { $0.label == "受取行" && $0.value == "r1" })
            precondition(offer.confirmation.fields.contains { $0.label == "受取対象" && $0.value == "ember" })
            precondition(offer.confirmation.fields.contains { $0.label == "今回受け取る個数" && $0.value == "5" })
            precondition(offer.summary.usage.count == 0 && offer.projected.count == 5)
            let limit = offer.summary.policy.limits.first
            precondition(limit?.maximum == 10 && limit?.used(offer.projected) == 5)
            precondition(offer.token.count == 64 && offer.token != firstToken && session.approval == nil)
            firstToken = offer.token
        }

        let budget = root.appendingPathComponent("settings/予算超過.yaml")
        let draft = try String(contentsOf: task, encoding: .utf8)
        try PanelTaskFile.saveCopy(draft.replacingOccurrences(of: "max_total: 10", with: "max_total: 4"),
                                   root: root, original: task, to: budget)
        session.choose(budget)
        session.preview()
        try await waitUntilIdle { session.busy }
        guard case .failed(let reason, requiresResult: false) = session.phase, reason.contains("累積上限") else {
            fatalError("Expected a budget rejection for the over-budget gift: \(session.phase)")
        }

        let detector = ModeDetectionSession(root: root)
        detector.chooseSource(.live)
        detector.chooseProfiles([task], kind: .panel)
        let log = root.appendingPathComponent("mirror-requests")
        let previous = try String(contentsOf: log, encoding: .utf8)
        detector.detect()
        try await waitUntilIdle { detector.busy }
        guard case .suggested(let match, .some) = detector.phase else {
            fatalError("Expected a timestamped live suggestion: \(detector.phase)")
        }
        precondition(match.mode == .gifts && match.screen == "gift" && match.profile == task.path)
        let fresh = try String(contentsOf: log, encoding: .utf8).dropFirst(previous.count)
        precondition(fresh.split(separator: "\n").filter { $0 == "screenshot" }.count == 2)
        print("Live suggestion used two matching mirror captures with no input")
        let regions = PanelRegionsSession(root: root)
        regions.chooseTask(task)
        regions.readLive()
        try await waitUntilIdle {
            if case .loading = regions.phase { return true }
            return false
        }
        guard case .liveReady(_, let report) = regions.phase else {
            fatalError("No live region diagram")
        }
        precondition(report.live && report.sha256 == nil && report.size == [320,180])
        precondition(report.panels.count == 1 && report.panels[0].screen == "gift")
        precondition(report.panels[0].regions.count == 6 && report.panels[0].regions.allSatisfy { $0.status == .matched })
        print("Live overlay matched one panel and six regions without returning a screenshot")
        let requests = try String(contentsOf: root.appendingPathComponent("mirror-requests"), encoding: .utf8)
        let methods = Set(requests.split(separator: "\n"))
        precondition(methods == ["initialize", "status", "screenshot"], "Unexpected mirror operations: \(methods)")
        print("Real panel previews read gift details and projected usage without sending input")
    }

    private static func waitUntilIdle(_ busy: () -> Bool) async throws {
        for _ in 0..<1000 {
            if !busy() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        fatalError("Native subprocess did not finish")
    }

    private static func frame(seed: UInt32) throws -> Data {
        guard let image = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 320, pixelsHigh: 180,
                                           bitsPerSample: 8, samplesPerPixel: 1, hasAlpha: false, isPlanar: false,
                                           colorSpaceName: .deviceWhite, bytesPerRow: 0, bitsPerPixel: 0),
              let bytes = image.bitmapData else { throw CocoaError(.fileWriteUnknown) }
        var random = seed
        for i in 0..<(image.bytesPerRow * image.pixelsHigh) {
            random = random &* 1664525 &+ 1013904223
            bytes[i] = UInt8(truncatingIfNeeded: random >> 24)
        }
        guard let png = image.representation(using: .png, properties: [:]) else { throw CocoaError(.fileWriteUnknown) }
        return png
    }

    private static func mirrorFixture(_ root: URL) throws {
        let png = try Data(contentsOf: root.appendingPathComponent("settings/受取 確認.png")).base64EncodedString()
        var captures = 0
        let log = try FileHandle(forWritingTo: root.appendingPathComponent("mirror-requests"))
        defer { try? log.close() }
        try log.seekToEnd()
        while let line = readLine() {
            guard let request = try JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any],
                  let method = request["method"] as? String else { fatalError("Malformed mirror request") }
            if method == "notifications/initialized" { continue }
            guard let id = request["id"] as? Int else { fatalError("Mirror request missing ID") }
            let params = request["params"] as? [String: Any]
            let name = method == "tools/call" ? params?["name"] as? String ?? method : method
            try log.write(contentsOf: Data((name + "\n").utf8))
            let result: [String: Any]
            switch name {
            case "initialize":
                result = ["protocolVersion": "2025-11-25"]
            case "status":
                result = ["content": [["text": "Connected — mirroring active (window: 320x180 pt, pos=(20,40), landscape)"]]]
            case "screenshot":
                captures += 1
                let change = captures > 1 && FileManager.default.fileExists(atPath: root.appendingPathComponent("change-frame").path)
                let framePNG = change ? try Data(contentsOf: root.appendingPathComponent("settings/受取 結果.png")).base64EncodedString() : png
                result = ["content": [
                    ["text": "Screenshot: 320x180 px showing the whole 320x180 pt window (1 px per point)."],
                    ["mimeType": "image/png", "data": framePNG],
                ]]
            default:
                fatalError("Unexpected mirror operation: \(name)")
            }
            let reply = try JSONSerialization.data(withJSONObject: ["jsonrpc": "2.0", "id": id, "result": result])
            try FileHandle.standardOutput.write(contentsOf: reply + Data([0x0A]))
        }
    }
}
