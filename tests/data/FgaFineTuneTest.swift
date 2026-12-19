import Foundation

@main
enum FgaFineTuneTest {
    static func main() {
        do {
            guard CommandLine.arguments.count >= 2 else {
                throw NSError(domain: "FgaFineTuneTest", code: 2, userInfo: [
                    NSLocalizedDescriptionKey: "usage: FgaFineTuneTest <fgo-bin>"
                ])
            }
            let fgo = URL(fileURLWithPath: CommandLine.arguments[1])
            try requestCarriesTheMonitorValues()
            try minimumMaximumAndDefaultCaptions(fgo)
            try rejectedValuesAreNeverEffective(fgo)
            try gameAreaAndRecordingCaptions(fgo)
            try savedOnlyItemsAreNeverEffective()
            try unknownEffectIsNeverEffective()
            try missingBinaryShowsNothingAsEffective()
            try failingAdapterExplainsItself()
            try overridesStartAtTheFgaValues(fgo)
            try fieldKeysUseTheLastPart(fgo)
            try requestReadsTheSelectedConfig()
            try previewKeepsOnlyTheLatestResult(fgo)
            try previewRunsOneRequestAtATime(fgo)
            try previewCaptionsFailClosed(fgo)
            print("FgaFineTuneTest passed")
        } catch {
            fputs("FgaFineTuneTest failed: \(error)\n", stderr)
            exit(1)
        }
    }

    static func expect(_ condition: Bool, _ message: String) throws {
        guard condition else {
            throw NSError(domain: "FgaFineTuneTest", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
        }
    }

    static func report(_ prefs: FgaPrefs, base: String? = nil, raid: Int = 0, _ fgo: URL) throws -> FgaFineTuneReport {
        try FgaFineTuneAdapter.run(
            FgaFineTuneRequest(prefs: prefs, baseYamlText: base, raidTurnDelaySecs: raid),
            fgoBinary: fgo, workspaceRoot: FileManager.default.temporaryDirectory
        )
    }

    static func lowest() -> FgaPrefs {
        var prefs = FgaPrefs()
        prefs.fineTune.minSimilarity = 50
        prefs.fineTune.mlbSimilarity = 50
        prefs.fineTune.stageCounterSimilarity = 50
        prefs.fineTune.npCardTypeSimilarity = 50
        prefs.fineTune.npCardDetectionSimilarity = 50
        prefs.fineTune.waitMultiplier = 50
        prefs.fineTune.skillDelay = 0
        prefs.fineTune.waitBeforeTurn = 0
        prefs.fineTune.waitBeforeCards = 0
        prefs.fineTune.waitAfterOrderChange = 0
        prefs.fineTune.servantDetailsWait = 0
        prefs.fineTune.clickWaitTime = 0
        prefs.fineTune.swipeWaitTime = 0
        return prefs
    }

    static func highest() -> FgaPrefs {
        var prefs = FgaPrefs()
        prefs.fineTune.minSimilarity = 100
        prefs.fineTune.mlbSimilarity = 100
        prefs.fineTune.stageCounterSimilarity = 100
        prefs.fineTune.npCardTypeSimilarity = 100
        prefs.fineTune.npCardDetectionSimilarity = 100
        prefs.fineTune.waitMultiplier = 300
        prefs.fineTune.skillDelay = 5000
        prefs.fineTune.waitBeforeTurn = 5000
        prefs.fineTune.waitBeforeCards = 5000
        prefs.fineTune.waitAfterOrderChange = 5000
        prefs.fineTune.servantDetailsWait = 5000
        prefs.fineTune.clickWaitTime = 5000
        prefs.fineTune.swipeWaitTime = 5000
        return prefs
    }

    /// The request uses the adapter's keys and carries margins only for a custom area.
    static func requestCarriesTheMonitorValues() throws {
        func json(_ request: FgaFineTuneRequest) throws -> [String: Any] {
            try JSONSerialization.jsonObject(with: JSONEncoder().encode(request)) as? [String: Any] ?? [:]
        }
        var prefs = FgaPrefs()
        prefs.recordScreen = true
        prefs.fineTune.minSimilarity = 90
        prefs.fineTune.gameOffsetLeft = 76
        let auto = try json(FgaFineTuneRequest(prefs: prefs, baseYamlText: "party: p\n", raidTurnDelaySecs: 3))
        let timing = auto["timing"] as? [String: Any] ?? [:]
        let similarity = auto["similarity"] as? [String: Any] ?? [:]
        try expect(similarity["minimum"] as? Int == 90 && similarity["mlb"] == nil, "similarity keys: \(similarity)")
        try expect(timing["before_turn_ms"] as? Int == 450 && timing["before_cards_ms"] as? Int == 1600
                   && timing["after_swap_ms"] as? Int == 450 && timing["tap_ms"] as? Int == 0
                   && timing["swipe_ms"] as? Int == 0 && timing["wait_percent"] as? Int == 100
                   && timing["servant_details_wait_ms"] as? Int == 500 && timing["raid_turn_delay_secs"] as? Int == 3
                   && timing["skill_ms"] == nil, "timing keys: \(timing)")
        try expect(auto["record_screen"] as? Bool == true && auto["base_yaml"] as? String == "party: p\n"
                   && auto["game_area"] == nil, "automatic area must not send margins: \(auto)")
        prefs.fineTune.gameAreaMode = .custom
        let custom = try json(FgaFineTuneRequest(prefs: prefs, baseYamlText: nil, raidTurnDelaySecs: 0))
        let margins = custom["game_area"] as? [String: Int] ?? [:]
        try expect(margins == ["left": 76, "top": 0, "right": 0, "bottom": 0], "custom margins: \(custom)")
    }

    static func minimumMaximumAndDefaultCaptions(_ fgo: URL) throws {
        let high = try report(highest(), raid: 60, fgo)
        try expect(high.rejections.isEmpty, "highest values must be accepted: \(high.rejections)")
        let highMinimum = high.similarityCaption("minimum")
        try expect(highMinimum.category == .effective && highMinimum.text.contains("100%"), "highest minimum: \(highMinimum)")
        let highTurn = high.timingCaption("before_turn_ms")
        try expect(highTurn.category == .effective && highTurn.text.contains("5000ms × 300% = 15000ms"), "highest turn: \(highTurn)")
        let highSkill = high.timingCaption("skill_ms")
        try expect(highSkill.category == .effective && highSkill.text.contains("15000ms"), "highest skill: \(highSkill)")
        try expect(high.timingCaption("raid_turn_delay_secs").text.contains("60秒"), "raid delay must be shown")

        let low = try report(lowest(), fgo)
        try expect(low.rejections.isEmpty, "lowest values must be accepted: \(low.rejections)")
        let lowMinimum = low.similarityCaption("minimum")
        try expect(lowMinimum.category == .noEffect && lowMinimum.text.contains("98%"), "lowest minimum: \(lowMinimum)")
        try expect(low.similarityCaption("mlb").category == .noEffect, "lowest mlb must have no effect")
        try expect(low.timingCaption("before_turn_ms").text.contains("0ms × 50% = 0ms"), "lowest turn")

        let plain = try report(FgaPrefs(), fgo)
        let plainMinimum = plain.similarityCaption("minimum")
        try expect(plainMinimum.category == .effective && plainMinimum.text.hasPrefix("エンジン既定")
                   && plainMinimum.text.contains("98%"), "default minimum: \(plainMinimum)")
        let plainSkill = plain.timingCaption("skill_ms")
        try expect(plainSkill.category == .effective && plainSkill.text.hasPrefix("エンジン既定")
                   && plainSkill.text.contains("2300ms") && plainSkill.text.contains("100ms"), "default skill: \(plainSkill)")
        try expect(plain.timingCaption("before_turn_ms").text.contains("450ms × 100% = 450ms"), "default turn")
        try expect(!plain.similarityCaption("np_card_type").text.contains("np-N"), "unset NP color needs no template")

        // Spec 5: minimum 99 raises the support image check; 300% of 450ms is 1350ms.
        var mid = FgaPrefs()
        mid.fineTune.minSimilarity = 99
        mid.fineTune.waitMultiplier = 300
        mid.fineTune.npCardTypeSimilarity = 71
        let raised = try report(mid, fgo)
        try expect(raised.similarityCaption("minimum").text.contains("99%（登録済みサポート画像）"), "minimum 99")
        try expect(raised.timingCaption("before_turn_ms").text.contains("1350ms"), "300% of 450ms")
        let mlb = raised.similarityCaption("mlb")
        try expect(mlb.category == .effective && mlb.text.hasPrefix("エンジン既定") && mlb.text.contains("99%")
                   && mlb.text.contains("基本類似度で下限が上がっています"), "unset key raised by minimum: \(mlb)")
        let npType = raised.similarityCaption("np_card_type")
        try expect(raised.npColorCheck && npType.category == .effective && npType.text.contains("宝具色の照合を有効化")
                   && npType.text.contains("np-N-arts/buster/quick.png が必要"), "NP color check: \(npType)")
    }

    static func rejectedValuesAreNeverEffective(_ fgo: URL) throws {
        var prefs = FgaPrefs()
        prefs.fineTune.waitMultiplier = 10
        prefs.fineTune.minSimilarity = 0
        prefs.fineTune.waitBeforeCards = 5001
        prefs.fineTune.clickWaitTime = -1
        let rejected = try report(prefs, raid: 61, fgo)
        try expect(!rejected.yaml.contains("wait_percent") && !rejected.yaml.contains("minimum"),
                   "rejected values must stay out of the YAML: \(rejected.yaml)")
        for (field, caption) in [
            ("timing.wait_percent", rejected.timingCaption("wait_percent")),
            ("similarity.minimum", rejected.similarityCaption("minimum")),
            ("timing.before_cards_ms", rejected.timingCaption("before_cards_ms")),
            ("timing.gestures.tap_ms", rejected.timingCaption("tap_ms")),
            ("timing.raid_turn_delay_secs", rejected.timingCaption("raid_turn_delay_secs"))
        ] {
            guard let message = rejected.rejection(field) else {
                try expect(false, "\(field) must be rejected: \(rejected.rejections)")
                return
            }
            try expect(caption.category == .unsupported && caption.text.contains(message), "\(field): \(caption)")
        }
        try expect(rejected.rejection("timing.before_turn_ms") == nil, "an accepted wait is not rejected")
        try expect(rejected.timingCaption("before_turn_ms").category == .effective, "an accepted wait stays effective")
    }

    static func gameAreaAndRecordingCaptions(_ fgo: URL) throws {
        let base = "mirror_canvas: {window: [1024, 512], crop: [0, 0, 868, 440]}\n"
        var prefs = FgaPrefs()
        let none = try report(prefs, fgo).gameAreaCaption()
        try expect(none == FgaFineTuneCaption(category: .effective, text: "画像全体を使用（キャリブレーションなし）"), "no base: \(none)")
        let inherited = try report(prefs, base: base, fgo).gameAreaCaption()
        try expect(inherited.category == .effective && inherited.text.contains("1024×512")
                   && inherited.text.contains("868×440"), "base canvas: \(inherited)")
        prefs.fineTune.gameAreaMode = .custom
        prefs.fineTune.gameOffsetLeft = 76
        prefs.fineTune.gameOffsetTop = 32
        prefs.fineTune.gameOffsetRight = 80
        prefs.fineTune.gameOffsetBottom = 40
        let custom = try report(prefs, base: base, fgo)
        let area = custom.gameAreaCaption()
        try expect(custom.yaml.contains("crop: [76, 32, 868, 440]") && area.category == .effective
                   && area.text.contains("左76") && area.text.contains("下40"), "custom area: \(area)")
        let missing = try report(prefs, fgo)
        let rejectedArea = missing.gameAreaCaption()
        try expect(rejectedArea.category == .unsupported && missing.rejection("game_area").map { rejectedArea.text.contains($0) } == true,
                   "custom area without a calibration: \(rejectedArea)")
        prefs.fineTune.gameAreaMode = .default
        let unreadable = try report(prefs, base: "mirror_canvas: {window: [1024, 512], crop: [0, 0, 2000, 440]}\n", fgo)
        try expect(unreadable.gameAreaCaption().category == .unsupported && unreadable.rejection("game_area") != nil,
                   "an invalid base canvas is rejected in the automatic mode too")

        try expect(report(prefs, fgo).recordingCaption
                   == FgaFineTuneCaption(category: .effective, text: "録画しません（ファイルを作りません）"), "recording off")
        prefs.recordScreen = true
        let recording = try report(prefs, fgo)
        try expect(recording.recordingCaption == FgaFineTuneCaption(category: .effective, text: recording.recording.summary)
                   && recording.recording.summary.contains(".apng"), "recording on: \(recording.recording)")
    }

    static func savedOnlyItemsAreNeverEffective() throws {
        let expected: [String: FgaFineTuneCategory] = [
            "stageCounterNew": .compatOnly, "clickDelay": .compatOnly, "swipeMultiplier": .compatOnly,
            "clickDuration": .osReplaced, "swipeDuration": .osReplaced, "debugMode": .displayOnly
        ]
        try expect(FgaFineTuneSettings.fixed.mapValues(\.category) == expected, "fixed categories: \(FgaFineTuneSettings.fixed)")
        for (key, caption) in FgaFineTuneSettings.fixed {
            try expect(caption.category != .effective && !caption.text.isEmpty, "\(key) must explain why it is not effective")
        }
        let labels = [FgaFineTuneCategory.effective, .noEffect, .compatOnly, .osReplaced, .unsupported, .displayOnly, .reference]
            .map(\.label)
        try expect(labels == ["実行に効く", "効果なし", "互換保存のみ", "OS置換", "非対応", "表示のみ", "参考"], "labels: \(labels)")
    }

    /// An effect this monitor does not know is never shown as effective.
    static func unknownEffectIsNeverEffective() throws {
        let json = """
        {"yaml": "similarity:\\n  minimum: 90\\n", "rejections": [],
         "similarity": [{"key": "minimum", "configured": 90, "effect": "future",
                         "targets": [{"label": "登録済みサポート画像", "default_percent": 98.0, "effective_percent": 98.0}]}],
         "np_color_check": false,
         "timing": {"wait_percent": 100, "rows": []},
         "game_area": {"source": "none", "window": null, "crop": null, "margins": null},
         "recording": {"enabled": false, "scope": "battle", "window": "first", "diagnostic_frames": 0, "summary": ""}}
        """
        let report = try JSONDecoder().decode(FgaFineTuneReport.self, from: Data(json.utf8))
        try expect(report.similarityCaption("minimum") == FgaFineTuneSettings.unavailableCaption,
                   "unknown effect: \(report.similarityCaption("minimum"))")
    }

    /// A failing fgo is reported with a non-empty reason, and a long error
    /// output does not block the monitor.
    static func failingAdapterExplainsItself() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("fga-fake-fgo-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        func fake(_ name: String, _ script: String) throws -> URL {
            let url = dir.appendingPathComponent(name)
            try ("#!/bin/sh\n" + script + "\n").write(to: url, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
            return url
        }
        func failure(_ fgo: URL) throws -> NSError? {
            do {
                _ = try report(FgaPrefs(), fgo)
                return nil
            } catch let error as NSError {
                return error
            }
        }
        // Exits without reading the request or writing a reason.
        let silent = try failure(fake("silent", "exit 3"))
        try expect(silent?.localizedDescription.contains("3") == true, "silent failure: \(String(describing: silent))")
        // Writes more than a pipe buffer to stderr while stdout stays open.
        let noisy = try failure(fake("noisy", "cat >/dev/null\nhead -c 200000 /dev/zero | tr '\\0' x >&2\nexit 1"))
        try expect((noisy?.localizedDescription.count ?? 0) >= 200000, "long error output must be read in full")
    }

    static func missingBinaryShowsNothingAsEffective() throws {
        let missing = FileManager.default.temporaryDirectory.appendingPathComponent("missing-\(UUID().uuidString)/fgo")
        var threw = false
        do {
            _ = try report(FgaPrefs(), missing)
        } catch {
            threw = true
        }
        try expect(threw, "a missing fgo must not produce a report")
        let caption = FgaFineTuneSettings.unavailableCaption
        try expect(caption.category == .unsupported && caption.text == "実効値を確認できません（fgo を確認してください）",
                   "unavailable caption: \(caption)")
    }

    /// Switching an override on starts from the FGA value unless one is set;
    /// off returns to the engine default. The stepper's ends are accepted.
    static func overridesStartAtTheFgaValues(_ fgo: URL) throws {
        let rows = FgaFineTuneOverride.similarity + [FgaFineTuneOverride.skillDelay]
        try expect(rows.map(\.field) == ["similarity.minimum", "similarity.mlb", "similarity.stage_counter",
                                         "similarity.np_card_type", "similarity.np_card_detection", "timing.skill_ms"],
                   "override fields: \(rows.map(\.field))")
        try expect(rows.map(\.fgaValue) == [80, 70, 85, 70, 80, 500], "FGA values: \(rows.map(\.fgaValue))")
        for row in rows {
            try expect(row.title == FgaFineTuneSettings.title(for: row.field) && row.title != row.field, "title of \(row.field)")
            var prefs = FgaFineTunePrefs()
            row.set(true, in: &prefs)
            try expect(prefs[keyPath: row.keyPath] == row.fgaValue, "\(row.field) starts at the FGA value")
            row.set(false, in: &prefs)
            try expect(prefs[keyPath: row.keyPath] == nil, "\(row.field) off is the engine default")
            prefs[keyPath: row.keyPath] = row.range.lowerBound
            row.set(true, in: &prefs)
            try expect(prefs[keyPath: row.keyPath] == row.range.lowerBound, "\(row.field) keeps a set value")
        }
        for end in [\ClosedRange<Int>.lowerBound, \.upperBound] {
            var prefs = FgaPrefs()
            for row in rows {
                prefs.fineTune[keyPath: row.keyPath] = row.range[keyPath: end]
            }
            let ends = try report(prefs, fgo)
            try expect(ends.rejections.isEmpty, "the stepper's ends must be accepted: \(ends.rejections)")
            for row in rows {
                let caption = row.caption(in: ends)
                try expect(caption != FgaFineTuneSettings.unavailableCaption && caption.category != .unsupported,
                           "\(row.field) at its end: \(caption)")
            }
        }
        let unset = try report(FgaPrefs(), fgo)
        try expect(FgaFineTuneOverride.similarity[0].caption(in: unset) == unset.similarityCaption("minimum")
                   && FgaFineTuneOverride.skillDelay.caption(in: unset) == unset.timingCaption("skill_ms"),
                   "override captions come from the report")
    }

    /// Runs the main queue until `condition` holds or the timeout passes.
    static func wait(seconds: TimeInterval = 20, until condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while !condition() && Date() < deadline {
            RunLoop.main.run(until: Date().addingTimeInterval(0.02))
        }
        return condition()
    }

    static func previewKeepsOnlyTheLatestResult(_ fgo: URL) throws {
        let request = FgaFineTuneRequest(prefs: FgaPrefs(), baseYamlText: nil, raidTurnDelaySecs: 0)
        let root = FileManager.default.temporaryDirectory
        let preview = FgaFineTunePreviewModel()
        try expect(preview.report == nil && !preview.failed, "nothing before the first refresh")

        let missing = root.appendingPathComponent("missing-\(UUID().uuidString)/fgo")
        preview.refresh(request: request, fgoBinary: missing, workspaceRoot: root)
        try expect(wait { preview.failed }, "a missing fgo marks the preview failed")
        try expect(preview.report == nil, "a failed preview has no report")

        preview.refresh(request: request, fgoBinary: fgo, workspaceRoot: root)
        try expect(wait { preview.report != nil }, "a working fgo fills the report")
        let direct = try report(FgaPrefs(), fgo)
        try expect(!preview.failed && preview.report == direct, "the report is the adapter's")

        // An older request that ends later must not replace the newer result.
        let dir = root.appendingPathComponent("fga-slow-fgo-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let slow = dir.appendingPathComponent("fgo")
        try "#!/bin/sh\ncat >/dev/null\nsleep 1\nexit 1\n".write(to: slow, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: slow.path)
        var recorded = FgaPrefs()
        recorded.recordScreen = true
        let newer = FgaFineTuneRequest(prefs: recorded, baseYamlText: nil, raidTurnDelaySecs: 0)
        preview.refresh(request: request, fgoBinary: slow, workspaceRoot: root)
        preview.refresh(request: newer, fgoBinary: fgo, workspaceRoot: root)
        try expect(wait { preview.report?.recording.enabled == true }, "the newer request's report is shown")
        try expect(!preview.failed && preview.report?.recording.enabled == true,
                   "the older, slower failure must not replace it: failed=\(preview.failed)")
    }

    /// Captions find their adapter key the same way for every field.
    static func fieldKeysUseTheLastPart(_ fgo: URL) throws {
        let keys = ["similarity.minimum", "similarity.np_card_type", "timing.skill_ms",
                    "timing.gestures.tap_ms", "timing.gestures.swipe_ms", "game_area"].map(FgaFineTuneSettings.key(for:))
        try expect(keys == ["minimum", "np_card_type", "skill_ms", "tap_ms", "swipe_ms", "game_area"], "keys: \(keys)")
        var prefs = FgaPrefs()
        prefs.fineTune.clickWaitTime = 5001
        let rejected = try report(prefs, fgo)
        let message = rejected.rejection("timing.gestures.tap_ms")
        let caption = rejected.timingCaption(FgaFineTuneSettings.key(for: "timing.gestures.tap_ms"))
        try expect(message != nil && caption.category == .unsupported && caption.text.contains(message ?? "-"),
                   "a rejected tap wait reaches its row: \(caption)")
    }

    /// The settings screen and the compiler build the request alike.
    static func requestReadsTheSelectedConfig() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("fga-request-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let base = dir.appendingPathComponent("base.yaml")
        let text = "party: p\nmirror_canvas: {window: [1024, 512], crop: [76, 32, 868, 440]}\n"
        try text.write(to: base, atomically: true, encoding: .utf8)
        var config = FgaBattleConfig()
        config.macBinding = FgaMacBinding(baseYamlPath: base.path, partyKey: "p", apCost: nil)
        config.addRaidTurnDelay = true
        config.raidTurnDelaySeconds = 7
        var prefs = FgaPrefs()
        prefs.fineTune.gameAreaMode = .custom
        let request = FgaFineTuneRequest(prefs: prefs, config: config)
        try expect(FgaFineTuneRequest.baseYamlText(for: config) == text && request.baseYaml == text,
                   "the base YAML is read from the config: \(String(describing: request.baseYaml))")
        try expect(request.timing.raidTurnDelaySecs == 7, "the raid wait follows the config")
        try expect(request == FgaFineTuneRequest(prefs: prefs, baseYamlText: text, raidTurnDelaySecs: 7), "same as the explicit request")
        try expect(request.gameArea != nil && request.withoutCustomArea.gameArea == nil
                   && request.withoutCustomArea.baseYaml == text, "the calibration request drops only the margins")
        config.addRaidTurnDelay = false
        try expect(FgaFineTuneRequest(prefs: prefs, config: config).timing.raidTurnDelaySecs == 0, "raid wait off")
        config.macBinding?.baseYamlPath = dir.appendingPathComponent("missing.yaml").path
        try expect(FgaFineTuneRequest.baseYamlText(for: config) == nil, "an unreadable base YAML reads as none")
        let none = FgaFineTuneRequest(prefs: prefs, config: nil)
        try expect(none.baseYaml == nil && none.timing.raidTurnDelaySecs == 0, "no config, no base and no raid wait")
    }

    /// Rapid refreshes run fgo one at a time; the waiting request is only the
    /// latest, and the first published report is the last request's.
    static func previewRunsOneRequestAtATime(_ fgo: URL) throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("fga-wrapped-fgo-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let lock = dir.appendingPathComponent("lock").path
        let runs = dir.appendingPathComponent("runs")
        let overlaps = dir.appendingPathComponent("overlaps")
        let wrapper = dir.appendingPathComponent("fgo")
        try """
        #!/bin/sh
        mkdir '\(lock)' 2>/dev/null || echo overlap >> '\(overlaps.path)'
        echo run >> '\(runs.path)'
        sleep 0.3
        '\(fgo.absoluteURL.path)' "$@"
        status=$?
        rmdir '\(lock)' 2>/dev/null
        exit $status

        """.write(to: wrapper, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: wrapper.path)

        let preview = FgaFineTunePreviewModel()
        for percent in [100, 150, 200, 250, 300] {
            var prefs = FgaPrefs()
            prefs.fineTune.waitMultiplier = percent
            preview.refresh(request: FgaFineTuneRequest(prefs: prefs, baseYamlText: nil, raidTurnDelaySecs: 0),
                            fgoBinary: wrapper, workspaceRoot: dir)
        }
        try expect(wait { preview.report != nil || preview.failed }, "the preview must settle")
        try expect(!preview.failed && preview.report?.timing.waitPercent == 300,
                   "the first published report is the last request's: \(String(describing: preview.report?.timing.waitPercent))")
        _ = wait(seconds: 1) { false }
        let started = (try? String(contentsOf: runs, encoding: .utf8))?.split(separator: "\n").count ?? 0
        try expect(started == 2, "the first request and only the latest waiting one run: \(started) runs")
        try expect(!FileManager.default.fileExists(atPath: overlaps.path), "no two fgo runs overlap")
        try expect(preview.report?.timing.waitPercent == 300, "nothing later replaces the latest result")
    }

    /// Nothing reads as effective, and no margins load, until the adapter has
    /// answered with a calibrated base YAML.
    static func previewCaptionsFailClosed(_ fgo: URL) throws {
        let root = FileManager.default.temporaryDirectory
        let calibrated = "mirror_canvas: {window: [1024, 512], crop: [76, 32, 868, 440]}\n"
        let effective = FgaFineTuneCaption(category: .effective, text: "x")
        func settled(_ prefs: FgaPrefs = FgaPrefs(), base: String? = nil, _ binary: URL = fgo) throws -> FgaFineTunePreviewModel {
            let preview = FgaFineTunePreviewModel()
            preview.refresh(request: FgaFineTuneRequest(prefs: prefs, baseYamlText: base, raidTurnDelaySecs: 0),
                            fgoBinary: binary, workspaceRoot: root)
            try expect(wait { preview.report != nil || preview.failed }, "the preview must settle")
            return preview
        }

        let pending = FgaFineTunePreviewModel()
        try expect(pending.caption { _ in effective } == FgaFineTuneSettings.unavailableCaption
                   && pending.calibratedMargins == nil && pending.calibrationCaption == FgaFineTuneSettings.unavailableCaption,
                   "no report yet")
        let failed = try settled(base: calibrated, root.appendingPathComponent("missing-\(UUID().uuidString)/fgo"))
        try expect(failed.caption { _ in effective } == FgaFineTuneSettings.unavailableCaption
                   && failed.calibratedMargins == nil && failed.calibrationCaption == FgaFineTuneSettings.unavailableCaption,
                   "a failed preview")

        let base = try settled(base: calibrated)
        guard let baseReport = base.report else {
            throw NSError(domain: "FgaFineTuneTest", code: 1, userInfo: [NSLocalizedDescriptionKey: "no base report"])
        }
        try expect(base.caption { $0.recordingCaption } == baseReport.recordingCaption, "a report passes through")
        try expect(base.calibratedMargins == [76, 32, 80, 40], "base margins: \(String(describing: base.calibratedMargins))")
        // Beside custom margins the base calibration is only where they load from.
        let reference = base.calibrationCaption
        try expect(reference.category == .reference && reference.text.contains("ベースYAMLのキャリブレーション")
                   && reference.text.contains("現在のキャリブレーションから読み込む") && reference.text.contains("周回には使いません")
                   && reference.text.contains("1024×512") && reference.text.contains("(76, 32)") && reference.text.contains("868×440")
                   && reference.text.contains("左76・上32・右80・下40") && !reference.text.contains("使用"),
                   "base calibration as reference: \(reference)")
        // In the automatic area the same base crop is what runs.
        let automatic = baseReport.gameAreaCaption()
        try expect(automatic.category == .effective && automatic.text.contains("ゲーム画面として使用"),
                   "automatic area: \(automatic)")

        let none = try settled()
        try expect(none.calibratedMargins == nil && none.calibrationCaption.category == .unsupported
                   && none.calibrationCaption.text.contains("キャリブレーションがない"), "no calibration: \(none.calibrationCaption)")
        let invalid = try settled(base: "mirror_canvas: {window: [1024, 512], crop: [0, 0, 2000, 440]}\n")
        try expect(invalid.calibratedMargins == nil && invalid.calibrationCaption.category == .unsupported
                   && invalid.report?.rejection("game_area").map { invalid.calibrationCaption.text.contains($0) } == true,
                   "a rejected calibration: \(invalid.calibrationCaption)")
        var custom = FgaPrefs()
        custom.fineTune.gameAreaMode = .custom
        custom.fineTune.gameOffsetLeft = 76
        custom.fineTune.gameOffsetTop = 32
        custom.fineTune.gameOffsetRight = 80
        custom.fineTune.gameOffsetBottom = 40
        let customArea = try settled(custom, base: calibrated)
        try expect(customArea.report?.gameArea.source == "custom" && customArea.calibratedMargins == nil
                   && customArea.calibrationCaption == FgaFineTuneSettings.unavailableCaption,
                   "a custom area is not a calibration: \(customArea.calibrationCaption)")
    }
}
