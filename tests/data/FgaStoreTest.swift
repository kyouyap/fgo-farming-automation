import Foundation

@main
enum FgaStoreTest {
    static func main() {
        do {
            try runAll()
            try legacyPrefsKeepEffectiveValues()
            print("FgaStoreTest passed")
        } catch {
            fputs("FgaStoreTest failed: \(error)\n", stderr)
            exit(1)
        }
    }

    static func expect(_ condition: Bool, _ message: String) throws {
        guard condition else {
            throw NSError(domain: "FgaStoreTest", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
        }
    }

    static func runAll() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("fga-store-test-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let store = FgaStore(dirRoot: tmp)

        // Malformed Android card fields must not turn into defaults.
        let invalidFields: [(String, String)] = [
            ("card_priority", "[]"), ("card_priority", "null"),
            ("servant_priority", "{}"), ("chain_priority", "null"),
            ("use_servant_priority", "1"), ("use_chain_priority", "\"true\""),
            ("use_chain_priority", "null"), ("shuffle_cards_wave", "true"),
            ("shuffle_cards_wave", "3.5"), ("shuffle_cards_wave", "\"3\""),
            ("shuffle_cards_wave", "0"), ("shuffle_cards_wave", "256")
        ]
        for (key, raw) in invalidFields {
            let json = "{\"\(key)\":\(raw)}"
            var errorText: String?
            do {
                _ = try store.importAndroidFgaJSON(Data(json.utf8))
            } catch {
                errorText = error.localizedDescription
            }
            try expect(errorText?.contains(key) == true, "expected field-specific rejection for \(json)")
        }
        let emptyCardFields = #"{"card_priority":"","servant_priority":"","chain_priority":"","use_servant_priority":false,"use_chain_priority":true,"shuffle_cards_wave":1}"#
        let emptyDefaults = try store.importAndroidFgaJSON(Data(emptyCardFields.utf8))[0]
        try expect(emptyDefaults.cardPriority == "WB, WA, WQ, B, A, Q, RB, RA, RQ", "missing Android affinity fallback")
        try expect(emptyDefaults.servantPriority == "1,2,3,4,5,6" && emptyDefaults.chainPriority == FgaBattleConfig().chainPriority
                   && !emptyDefaults.useServantPriority && emptyDefaults.useChainPriority
                   && emptyDefaults.shuffleCardsWave == 1, "valid card defaults/typed settings were not retained")

        // 1. All 113 prefs keys round-trip
        var prefs = store.loadPrefs()
        prefs.onboardingCompletedVersion = 2
        prefs.scriptMode = .battle
        prefs.gameServerRaw = "Jp"
        prefs.storySkip = true
        prefs.withdrawEnabled = true
        prefs.stopOnCEGet = true
        prefs.stopOnFirstClearRewards = true
        prefs.useRootForScreenshots = false
        prefs.useShizuku = false
        prefs.recordScreen = true
        prefs.screenshotDrops = true
        prefs.screenshotDropsUnmodified = true
        prefs.screenshotBond = true
        prefs.hidePlayButton = true
        prefs.debugMode = true
        prefs.autoStartService = true
        prefs.checkForUpdates = false
        prefs.hideSQInAPResources = true
        prefs.shouldLimitFP = true
        prefs.limitFP = 50
        prefs.receiveEmbersWhenGiftBoxFull = true
        prefs.supportSwipesPerUpdate = 12
        prefs.supportMaxUpdates = 7
        prefs.fineTune.minSimilarity = 78
        prefs.fineTune.mlbSimilarity = 72
        prefs.fineTune.stageCounterSimilarity = 84
        prefs.fineTune.npCardTypeSimilarity = 75
        prefs.fineTune.npCardDetectionSimilarity = 81
        prefs.fineTune.stageCounterNew = true
        prefs.fineTune.skillDelay = 550
        prefs.fineTune.waitMultiplier = 110
        prefs.fineTune.waitBeforeTurn = 450
        prefs.fineTune.waitBeforeCards = 1900
        prefs.fineTune.waitAfterOrderChange = 1200
        prefs.fineTune.servantDetailsWait = 600
        prefs.fineTune.clickWaitTime = 250
        prefs.fineTune.clickDuration = 60
        prefs.fineTune.clickDelay = 20
        prefs.fineTune.swipeWaitTime = 650
        prefs.fineTune.swipeDuration = 350
        prefs.fineTune.swipeMultiplier = 105
        prefs.fineTune.gameAreaMode = .custom
        prefs.fineTune.gameOffsetLeft = 10
        prefs.fineTune.gameOffsetTop = 12
        prefs.fineTune.gameOffsetRight = 14
        prefs.fineTune.gameOffsetBottom = 16
        prefs.maxGoldEmberSetSize = 4
        prefs.maxGoldEmberTotalCount = 120
        prefs.ceBombTargetRarity = 2
        prefs.stopAfterThisRun = true
        prefs.skipServantFaceCardCheck = true
        prefs.treatSupportLikeOwnServant = true
        prefs.playBtnLocation = FgaPoint(x: 0.92, y: 0.45)
        prefs.dirRoot = tmp.path
        prefs.supportImagesExtractedVersion = 42
        prefs.showGameServer = false
        prefs.servantEnhancement = FgaServantEnhancementPrefs(
            shouldRedirectAscension: true,
            shouldPerformAscension: true,
            shouldRedirectGrail: false
        )
        prefs.panelBindings["friendGacha"] = "/tmp/fp.yaml"
        prefs.activePanelJobs = ["/tmp/panel_jobs/fp-1234abcd.yaml"]
        var jp = prefs.serverPrefs(for: .jp)
        jp.selectedAutoSkillConfig = "cfg-1"
        jp.rainbowAppleCount = 1
        jp.goldAppleCount = 5
        jp.silverAppleCount = 10
        jp.blueAppleCount = 20
        jp.copperAppleCount = 100
        jp.waitAPRegen = true
        jp.selectedApple = .copper
        jp.refill = FgaRefillPrefs(
            resources: [.copper, .silver, .gold],
            shouldLimitRuns: true,
            limitRuns: 30,
            shouldLimitMats: true,
            limitMats: 15,
            shouldLimitCEs: true,
            limitCEs: 2
        )
        prefs.setServerPrefs(jp, for: .jp)
        try store.savePrefs(prefs)

        let loadedPrefs = store.loadPrefs()
        try expect(loadedPrefs == prefs, "FgaPrefs did not round-trip identically")

        // 2. Android FGA 972ff4c3 single .fga import + unknown keys + stringified ints
        let androidFgaJson = """
        {
          "autoskill_name": "クリスマス2026パレード",
          "autoskill_cmd": "a,c,d,e2,4,#,5,#,g,h,6",
          "autoskill_notes": "ロウヒ/モルガン/アース",
          "card_priority": "WB, B, WA, A, WQ, Q, RB, RA, RQ",
          "auto_skill_rearrange_cards": "T,F,T",
          "auto_skill_brave_chains": "None,WithNP,Always",
          "shuffle_cards": "NoEffective",
          "shuffle_cards_wave": 3,
          "use_servant_priority": true,
          "use_servant_priority_per_wave": "T,T,F",
          "servant_priority": "1,2,3\\n2,1,3",
          "use_chain_priority": true,
          "use_chain_priority_per_wave": "F,T,F",
          "chain_priority": "Mighty,Color,Avoid",
          "spam_x": "[{\\"np\\":{\\"spam\\":\\"Spam\\",\\"waves\\":[1,3]},\\"skills\\":[{\\"spam\\":\\"Danger\\",\\"target\\":\\"Self\\",\\"waves\\":[2]}]}]",
          "autoskill_party": "13",
          "battle_config_mat": ["Proof", "Bone"],
          "battle_config_server": "Jp",
          "auto_choose_target": true,
          "add_raid_delay": true,
          "raid_delay_seconds": "5",
          "support_friend_names_list": ["Alice"],
          "support_pref_servant_list": ["Castoria"],
          "support_pref_ce_mlb": true,
          "support_pref_ce_list": ["CTT"],
          "support_friends_only": true,
          "support_mode": "Preferred",
          "support_fallback": "First",
          "autoskill_support_class": "Caster",
          "also_check_all": true,
          "support_max_ascended": true,
          "support_skill_max_1": true,
          "support_skill_max_2": false,
          "support_skill_max_3": true,
          "support_grand_servant": true,
          "support_bond_ce_effect": "Bonus",
          "support_require_both_normal_and_reward_match": true,
          "future_unknown_key": "ignored-safely"
        }
        """
        let imported = try store.importAndroidFgaJSON(Data(androidFgaJson.utf8))
        try expect(imported.count == 1, "expected 1 imported config")
        var cfg = imported[0]
        try expect(cfg.name == "クリスマス2026パレード", "name mismatch")
        try expect(cfg.skillCommand == "a,c,d,e2,4,#,5,#,g,h,6", "cmd mismatch")
        try expect(cfg.party == 13, "stringified party mismatch: \(cfg.party)")
        try expect(cfg.raidTurnDelaySeconds == 5, "stringified raid delay mismatch")
        try expect(cfg.rearrangeCards == [true, false, true], "rearrange mismatch")
        try expect(cfg.braveChains == [.none, .withNP, .always], "braveChains mismatch")
        try expect(cfg.materials == ["Proof", "Bone"], "materials mismatch")
        try expect(cfg.server == .jp, "server mismatch")
        try expect(cfg.support.selectionMode == .preferred, "support mode mismatch")
        try expect(cfg.support.fallbackTo == .first, "support fallback mismatch")
        try expect(cfg.support.supportClass == .caster, "support class mismatch")
        try expect(cfg.support.mlb == true && cfg.support.grandServant == true, "support bools mismatch")
        try expect(cfg.support.bondCEEffect == .bonus, "bondCEEffect mismatch")
        try expect(cfg.support.requireBothNormalAndRewardMatch == true, "both normal+reward mismatch")
        try expect(cfg.spam.count == 6 && cfg.spam[0].np.spam == .spam, "spam decode mismatch")

        // Attach macBinding, save to internal store, export to Android FGA format (macBinding must NOT leak)
        cfg.macBinding = FgaMacBinding(
            baseYamlPath: "/tmp/parade.yaml",
            partyKey: "クリスマス2026 パレード",
            apCost: 40
        )
        try store.saveConfig(cfg)
        let listed = store.listConfigs(server: .jp)
        try expect(listed.count == 1 && listed[0].macBinding?.apCost == 40, "internal store round-trip failed")

        let exportedData = try store.exportAndroidFgaJSON([cfg])
        let exportedObj = try JSONSerialization.jsonObject(with: exportedData) as? [String: Any]
        try expect(exportedObj != nil, "single export should be flat JSON object")
        try expect(exportedObj?["macBinding"] == nil, "macBinding must not appear in Android FGA export")
        try expect(exportedObj?["autoskill_name"] as? String == "クリスマス2026パレード", "export key mismatch")
        try expect(exportedObj?["autoskill_party"] as? String == "13", "autoskill_party must export as string")
        try expect(exportedObj?["auto_skill_rearrange_cards"] as? String == "T,F,T", "rearrange must export as T/F CSV")
        try expect(exportedObj?["support_mode"] as? String == "Preferred", "support_mode export mismatch")

        // Batch array import + internal camelCase import
        let batchData = try store.exportAndroidFgaJSON([cfg, cfg])
        let batchImported = try store.importAndroidFgaJSON(batchData)
        try expect(batchImported.count == 2, "batch array import should return 2 configs")

        let internalData = try JSONEncoder().encode(cfg)
        let internalReimported = try store.importAndroidFgaJSON(internalData)
        try expect(internalReimported.count == 1 && internalReimported[0].name == cfg.name, "camelCase import failed")

        // 3. Legacy .local/*.yaml import
        let sampleYaml = """
        quest: 黒くつした集め 一族総出のクリスマスパレード
        server: jp
        party: クリスマス2026 パレード
        ap_cost: 40
        party_selection: 13
        card_priority: [Buster, Arts, Quick]
        support:
          mode: first
          max_refreshes: 5
        turns:
          - wave: 1
            actions:
              - skill: {servant: 1, slot: 1}
              - skill: {servant: 1, slot: 3}
              - skill: {servant: 2, slot: 1}
              - skill: {servant: 2, slot: 2, target: 2}
              - np: 1
          - wave: 2
            actions:
              - np: 2
          - wave: 3
            actions:
              - skill: {servant: 3, slot: 1}
              - skill: {servant: 3, slot: 2}
              - np: 3
        """
        let yamlURL = tmp.appendingPathComponent("parade.yaml")
        try Data(sampleYaml.utf8).write(to: yamlURL)
        let fromYaml = try store.importLegacyQuestYAML(at: yamlURL)
        try expect(fromYaml.name == "黒くつした集め 一族総出のクリスマスパレード", "yaml quest name mismatch")
        try expect(fromYaml.server == .jp, "yaml server mismatch")
        try expect(fromYaml.party == 13, "yaml party_selection mismatch")
        try expect(fromYaml.cardPriority == "B, A, Q", "yaml cardPriority mismatch: \(fromYaml.cardPriority)")
        try expect(fromYaml.support.selectionMode == .first, "yaml support mode mismatch")
        try expect(fromYaml.skillCommand == "acde24,#,5,#,gh6", "yaml turns->cmd mismatch: \(fromYaml.skillCommand)")
        try expect(fromYaml.macBinding?.baseYamlPath == yamlURL.path, "macBinding.baseYamlPath mismatch")
        try expect(fromYaml.macBinding?.partyKey == "クリスマス2026 パレード", "macBinding.partyKey mismatch")
        try expect(fromYaml.macBinding?.apCost == 40, "macBinding.apCost mismatch")
    }

    /// A prefs.json saved before `contract` keeps what its YAML gave the engine:
    /// the old defaults were never written to the YAML, so they become the
    /// engine default, and every other value was written and stays.
    static func legacyPrefsKeepEffectiveValues() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("fga-legacy-prefs-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }
        let store = FgaStore(dirRoot: tmp)

        // The old defaults, with swipeDuration missing.
        let oldDefaults: [String: Any] = [
            "minSimilarity": 80, "mlbSimilarity": 70, "stageCounterSimilarity": 85,
            "npCardTypeSimilarity": 70, "npCardDetectionSimilarity": 80, "stageCounterNew": false,
            "skillDelay": 500, "waitMultiplier": 100, "waitBeforeTurn": 500, "waitBeforeCards": 2000,
            "waitAfterOrderChange": 1000, "servantDetailsWait": 500, "clickWaitTime": 300,
            "clickDuration": 50, "clickDelay": 10, "swipeWaitTime": 700, "swipeMultiplier": 100,
            "gameAreaMode": "Default", "gameOffsetLeft": 0, "gameOffsetTop": 0,
            "gameOffsetRight": 0, "gameOffsetBottom": 0
        ]
        var changed = oldDefaults
        changed["minSimilarity"] = 90
        changed["waitBeforeTurn"] = 600
        changed["clickWaitTime"] = "fast"
        // The old custom margins never reached the YAML: the base canvas ran.
        changed["gameAreaMode"] = "Custom"
        changed["gameOffsetLeft"] = 76
        changed["gameOffsetTop"] = 32
        changed["gameOffsetRight"] = 80
        changed["gameOffsetBottom"] = 40
        for (fineTune, minimum, beforeTurn, margins) in [
            (oldDefaults, nil as Int?, 450, [0, 0, 0, 0]), (changed, 90, 600, [76, 32, 80, 40])
        ] {
            var other = FgaPrefs()
            other.battleConfigList = ["cfg-1", "cfg-2"]
            other.recordScreen = true
            var json = try JSONSerialization.jsonObject(with: JSONEncoder().encode(other)) as? [String: Any] ?? [:]
            json["fineTune"] = fineTune
            try JSONSerialization.data(withJSONObject: json).write(to: store.prefsURL)

            let loaded = store.loadPrefs()
            let ft = loaded.fineTune
            try expect(loaded.battleConfigList == ["cfg-1", "cfg-2"] && loaded.recordScreen,
                       "legacy Fine-Tune prefs must not reset the other settings")
            try expect(ft.minSimilarity == minimum, "minSimilarity \(String(describing: ft.minSimilarity)) != \(String(describing: minimum))")
            try expect(ft.mlbSimilarity == nil && ft.stageCounterSimilarity == nil && ft.npCardTypeSimilarity == nil
                       && ft.npCardDetectionSimilarity == nil && ft.skillDelay == nil,
                       "old default similarity and skill delay must become the engine default: \(ft)")
            try expect(ft.waitBeforeTurn == beforeTurn && ft.waitBeforeCards == 1600 && ft.waitAfterOrderChange == 450
                       && ft.clickWaitTime == 0 && ft.swipeWaitTime == 0,
                       "old default waits must become the engine default: \(ft)")
            try expect(ft.waitMultiplier == 100 && ft.servantDetailsWait == 500 && ft.clickDuration == 50
                       && ft.clickDelay == 10 && ft.swipeMultiplier == 100,
                       "values that match the engine must stay: \(ft)")
            try expect(ft.gameAreaMode == .default
                       && [ft.gameOffsetLeft, ft.gameOffsetTop, ft.gameOffsetRight, ft.gameOffsetBottom] == margins,
                       "a legacy game area must turn automatic and keep its margins: \(ft)")
            try expect(ft.swipeDuration == FgaFineTunePrefs().swipeDuration, "a missing key must take its default")

            try store.savePrefs(loaded)
            let saved = try String(contentsOf: store.prefsURL, encoding: .utf8)
            try expect(saved.contains("\"contract\" : 2"), "saved prefs must carry the contract version")
            try expect(store.loadPrefs() == loaded, "migrated prefs must not change on reload")
        }

        // In the new format the old default values are explicit choices.
        var explicit = FgaPrefs()
        explicit.fineTune.minSimilarity = 80
        explicit.fineTune.skillDelay = 500
        explicit.fineTune.waitBeforeTurn = 500
        explicit.fineTune.waitBeforeCards = 2000
        explicit.fineTune.clickWaitTime = 300
        explicit.fineTune.gameAreaMode = .custom
        explicit.fineTune.gameOffsetLeft = 76
        try store.savePrefs(explicit)
        try expect(store.loadPrefs().fineTune == explicit.fineTune,
                   "explicit values equal to the old defaults, and a custom area, must not be migrated again")
    }
}
