import Foundation

enum FgaGameServer: String, Codable, CaseIterable, Identifiable {
    case jp = "Jp"
    case en = "En"
    case tw = "Tw"
    case kr = "Kr"
    case cn = "Cn"

    var id: String { rawValue }

    /// The `server:` value the Rust quest YAML accepts (`config::GameServer`).
    var yamlCode: String {
        switch self {
        case .jp: return "jp"
        case .en: return "en"
        case .tw: return "tw"
        case .kr: return "kr"
        case .cn: return "cn"
        }
    }

    var label: String {
        switch self {
        case .jp: return "JP"
        case .en: return "EN"
        case .tw: return "TW"
        case .kr: return "KR"
        case .cn: return "CN"
        }
    }

    init?(serialized: String) {
        switch serialized.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "jp": self = .jp
        case "en", "na": self = .en
        case "tw": self = .tw
        case "kr": self = .kr
        case "cn": self = .cn
        default: return nil
        }
    }
}

enum FgaScriptMode: String, Codable, CaseIterable, Identifiable {
    case battle = "Battle"
    case friendGacha = "FP"
    case lottery = "Lottery"
    case giftBox = "PresentBox"
    case supportImageMaker = "SupportImageMaker"
    case ceBomb = "CEBomb"
    case skillUpgrade = "Skill"
    case servantEnhancement = "Servant"

    var id: String { rawValue }

    var panelBindingKey: String? {
        switch self {
        case .friendGacha: return "friendGacha"
        case .lottery: return "lottery"
        case .giftBox: return "giftBox"
        case .servantEnhancement: return "servantEnhancement"
        case .skillUpgrade: return "skillUpgrade"
        case .ceBomb: return "ceBomb"
        case .battle, .supportImageMaker: return nil
        }
    }

    var label: String {
        switch self {
        case .battle: return "通常周回 (Battle)"
        case .friendGacha: return "フレンドポイント召喚"
        case .lottery: return "ボックス抽選"
        case .giftBox: return "プレゼントボックス受取"
        case .servantEnhancement: return "サーヴァント強化"
        case .skillUpgrade: return "スキル強化"
        case .ceBomb: return "礼装経験値作成 (CE Bomb)"
        case .supportImageMaker: return "サポート画像切り出し"
        }
    }
}

enum FgaRefillResource: String, Codable, CaseIterable, Identifiable {
    case sq = "SQ"
    case gold = "Gold"
    case silver = "Silver"
    case bronze = "Bronze"
    case copper = "Copper"

    var id: String { rawValue }

    var yamlType: String {
        switch self {
        case .sq: return "quartz"
        case .gold: return "gold"
        case .silver: return "silver"
        case .bronze: return "blue"
        case .copper: return "bronze"
        }
    }

    var label: String {
        switch self {
        case .sq: return "聖晶石"
        case .gold: return "黄金の果実"
        case .silver: return "白銀の果実"
        case .bronze: return "青銅の果実"
        case .copper: return "赤銅の果実"
        }
    }
}

enum FgaBraveChain: String, Codable, CaseIterable, Identifiable {
    case none = "None"
    case withNP = "WithNP"
    case avoidEnding = "AvoidEnding"
    case always = "Always"

    var id: String { rawValue }

    var yamlValue: String {
        switch self {
        case .none: return "none"
        case .withNP: return "with_np"
        case .avoidEnding: return "avoid"
        case .always: return "always"
        }
    }

    var label: String {
        switch self {
        case .none: return "なし"
        case .withNP: return "宝具あり時"
        case .avoidEnding: return "同じ前衛のチェインを回避"
        case .always: return "常に狙う"
        }
    }
}

enum FgaShuffleCards: String, Codable, CaseIterable, Identifiable {
    case none = "None"
    case noEffective = "NoEffective"
    case noMatching = "NoMatching"

    var id: String { rawValue }

    var yamlValue: String? {
        switch self {
        case .none: return nil
        case .noEffective: return "no_effective"
        case .noMatching: return "no_np_matching"
        }
    }

    var label: String {
        switch self {
        case .none: return "使用しない"
        case .noEffective: return "弱点カードなし"
        case .noMatching: return "指定カードなし"
        }
    }
}

enum FgaSupportSelectionMode: String, Codable, CaseIterable, Identifiable {
    case first = "First"
    case manual = "Manual"
    case preferred = "Preferred"

    var id: String { rawValue }

    var yamlValue: String {
        switch self {
        case .first: return "first"
        case .manual: return "manual"
        case .preferred: return "preferred"
        }
    }

    var label: String {
        switch self {
        case .first: return "先頭を選択 (First)"
        case .manual: return "手動選択 (Manual)"
        case .preferred: return "優先条件 (Preferred)"
        }
    }
}

enum FgaSupportFallback: String, Codable, CaseIterable, Identifiable {
    case first = "First"
    case manual = "Manual"
    case none = "None"

    var id: String { rawValue }

    var yamlValue: String {
        switch self {
        case .first: return "first"
        case .manual: return "manual"
        case .none: return "stop"
        }
    }

    var label: String {
        switch self {
        case .first: return "先頭を選択"
        case .manual: return "手動選択で待機"
        case .none: return "停止する"
        }
    }
}

enum FgaSupportClass: String, Codable, CaseIterable, Identifiable {
    case none = "None"
    case all = "All"
    case saber = "Saber"
    case archer = "Archer"
    case lancer = "Lancer"
    case rider = "Rider"
    case caster = "Caster"
    case assassin = "Assassin"
    case berserker = "Berserker"
    case extra = "Extra"
    case mix = "Mix"

    var id: String { rawValue }

    var yamlValue: String? {
        switch self {
        case .none: return nil
        default: return rawValue.lowercased()
        }
    }
}

enum FgaBondCEEffect: String, Codable, CaseIterable, Identifiable {
    case ignore = "Ignore"
    case bonus = "Bonus"
    case np = "NP"

    var id: String { rawValue }

    var yamlValue: String? {
        switch self {
        case .ignore: return nil
        case .bonus: return "bonus"
        case .np: return "np"
        }
    }

    var label: String {
        switch self {
        case .ignore: return "無視"
        case .bonus: return "絆/報酬ボーナス"
        case .np: return "NP50%効果"
        }
    }
}

enum FgaSpamMode: String, Codable, CaseIterable, Identifiable {
    case none = "None"
    case spam = "Spam"
    case danger = "Danger"

    var id: String { rawValue }

    var yamlValue: String? {
        switch self {
        case .none: return nil
        case .spam: return "always"
        case .danger: return "danger"
        }
    }
}

enum FgaSpamTarget: String, Codable, CaseIterable, Identifiable {
    case none = "None"
    case `self` = "Self"
    case slot1 = "Slot1"
    case slot2 = "Slot2"
    case slot3 = "Slot3"
    case left = "Left"
    case right = "Right"

    var id: String { rawValue }

    var yamlValue: String? {
        switch self {
        case .none: return nil
        case .`self`: return "self"
        case .slot1: return "1"
        case .slot2: return "2"
        case .slot3: return "3"
        case .left: return "left"
        case .right: return "right"
        }
    }
}

struct FgaSkillSpamConfig: Codable, Equatable {
    var spam: FgaSpamMode = .none
    var target: FgaSpamTarget = .none
    var waves: [Int] = [1, 2, 3]
}

struct FgaNpSpamConfig: Codable, Equatable {
    var spam: FgaSpamMode = .none
    var waves: [Int] = [1, 2, 3]
}

struct FgaServantSpamConfig: Codable, Equatable {
    var np: FgaNpSpamConfig = FgaNpSpamConfig()
    var skills: [FgaSkillSpamConfig] = [
        FgaSkillSpamConfig(),
        FgaSkillSpamConfig(),
        FgaSkillSpamConfig()
    ]

    static func defaultList() -> [FgaServantSpamConfig] {
        (0..<6).map { _ in FgaServantSpamConfig() }
    }
}

struct FgaSupportPrefs: Codable, Equatable {
    var friendNames: [String] = []
    var preferredServants: [String] = []
    var mlb: Bool = false
    var preferredCEs: [String] = []
    var friendsOnly: Bool = false
    var selectionMode: FgaSupportSelectionMode = .preferred
    var fallbackTo: FgaSupportFallback = .manual
    var supportClass: FgaSupportClass = .none
    var alsoCheckAll: Bool = false
    var maxAscended: Bool = false
    var skill1Max: Bool = false
    var skill2Max: Bool = false
    var skill3Max: Bool = false
    var grandServant: Bool = false
    var bondCEEffect: FgaBondCEEffect = .ignore
    var requireBothNormalAndRewardMatch: Bool = false
}

struct FgaMacBinding: Codable, Equatable {
    var baseYamlPath: String?
    var partyKey: String?
    var apCost: Int?
    var ceIdMap: [String: Int] = [:]
    var actorIdMap: [Int: String] = [:]
}

enum FgaLootSource: String, Codable, CaseIterable, Identifiable {
    case automatic, legacy, gui

    var id: String { rawValue }
    var label: String {
        switch self {
        case .automatic: return "自動（既存設定を保護）"
        case .legacy: return "ベースYAMLの戦利品設定を使う"
        case .gui: return "GUIの戦利品設定で置き換える"
        }
    }
}

/// One value of an Android FGA battle config (`.fga`). The app stores only
/// strings, booleans, numbers and string sets, so those are the only types a
/// `.fga` round trip keeps.
enum FgaWireValue: Equatable {
    case string(String)
    case bool(Bool)
    case int(Int)
    case double(Double)
    case strings([String])

    /// Reads a `JSONSerialization` value the way Android's `BattleConfigFile`
    /// does: array items become their text, and objects or null are not
    /// preferences at all.
    init?(json: Any) {
        if let text = json as? String {
            self = .string(text)
        } else if let number = json as? NSNumber {
            if CFGetTypeID(number) == CFBooleanGetTypeID() {
                self = .bool(number.boolValue)
            } else if CFNumberIsFloatType(number) {
                self = .double(number.doubleValue)
            } else {
                self = .int(number.intValue)
            }
        } else if let items = json as? [Any] {
            var texts: [String] = []
            for item in items {
                guard let value = FgaWireValue(json: item) else { return nil }
                switch value {
                case .string(let text): texts.append(text)
                case .bool(let flag): texts.append(flag ? "true" : "false")
                case .int(let number): texts.append(String(number))
                case .double(let number): texts.append(String(number))
                case .strings: return nil
                }
            }
            self = .strings(texts)
        } else {
            return nil
        }
    }

    var json: Any {
        switch self {
        case .string(let text): return text
        case .bool(let flag): return flag
        case .int(let number): return number
        case .double(let number): return number
        case .strings(let texts): return texts
        }
    }

    /// The value as the Android preference editor would show it.
    var display: String {
        switch self {
        case .string(let text): return "\"\(text)\""
        case .bool(let flag): return flag ? "true" : "false"
        case .int(let number): return String(number)
        case .double(let number): return String(number)
        case .strings(let texts): return "[" + texts.map { "\"\($0)\"" }.joined(separator: ", ") + "]"
        }
    }
}

extension FgaWireValue: Codable {
    private enum CodingKeys: String, CodingKey {
        case string, bool, int, double, strings
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        if let value = try c.decodeIfPresent(String.self, forKey: .string) {
            self = .string(value)
        } else if let value = try c.decodeIfPresent(Bool.self, forKey: .bool) {
            self = .bool(value)
        } else if let value = try c.decodeIfPresent(Int.self, forKey: .int) {
            self = .int(value)
        } else if let value = try c.decodeIfPresent(Double.self, forKey: .double) {
            self = .double(value)
        } else if let value = try c.decodeIfPresent([String].self, forKey: .strings) {
            self = .strings(value)
        } else {
            throw DecodingError.dataCorrupted(.init(codingPath: c.codingPath, debugDescription: "empty FGA value"))
        }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .string(let value): try c.encode(value, forKey: .string)
        case .bool(let value): try c.encode(value, forKey: .bool)
        case .int(let value): try c.encode(value, forKey: .int)
        case .double(let value): try c.encode(value, forKey: .double)
        case .strings(let value): try c.encode(value, forKey: .strings)
        }
    }
}

/// An imported Android value the Mac cannot represent. While the Mac value
/// still exports as `importedAs`, the export writes `raw` back instead.
struct FgaWireOriginal: Codable, Equatable {
    var raw: FgaWireValue
    var importedAs: FgaWireValue
}

struct FgaBattleConfig: Codable, Equatable, Identifiable {
    var id: String = UUID().uuidString
    var name: String = "--"
    var skillCommand: String = ""
    var notes: String = ""
    var cardPriority: String = "B, A, Q"
    var rearrangeCards: [Bool] = []
    var braveChains: [FgaBraveChain] = []
    var shuffleCards: FgaShuffleCards = .none
    var shuffleCardsWave: Int = 3
    var useServantPriority: Bool = false
    var useServantPriorityPerWave: [Bool] = []
    var servantPriority: String = "1,2,3"
    var useChainPriority: Bool = false
    var useChainPriorityPerWave: [Bool] = []
    var chainPriority: String = "Mighty,Buster,Arts,Quick,!Avoid"
    var spam: [FgaServantSpamConfig] = FgaServantSpamConfig.defaultList()
    var party: Int = -1
    var materials: [String] = []
    var lootSource: FgaLootSource? = nil
    var server: FgaGameServer? = nil
    var support: FgaSupportPrefs = FgaSupportPrefs()
    var autoChooseTarget: Bool = false
    var addRaidTurnDelay: Bool = false
    var raidTurnDelaySeconds: Int = 3
    var macBinding: FgaMacBinding? = nil
    /// Android keys the Mac does not use, written back on export.
    var androidExtras: [String: FgaWireValue]? = nil
    /// Android values the Mac read lossily, keyed by Android key.
    var androidOriginals: [String: FgaWireOriginal]? = nil
}

struct FgaRefillPrefs: Codable, Equatable {
    var resources: [FgaRefillResource] = [.copper]
    var shouldLimitRuns: Bool = false
    var limitRuns: Int = 1
    var shouldLimitMats: Bool = false
    var limitMats: Int = 1
    var shouldLimitCEs: Bool = false
    var limitCEs: Int = 1
}

struct FgaServerPrefs: Codable, Equatable {
    var selectedAutoSkillConfig: String = ""
    var rainbowAppleCount: Int = 0
    var goldAppleCount: Int = 0
    var silverAppleCount: Int = 0
    var blueAppleCount: Int = 0
    var copperAppleCount: Int = 0
    var waitAPRegen: Bool = false
    var selectedApple: FgaRefillResource = .copper
    var refill: FgaRefillPrefs = FgaRefillPrefs()

    func count(for resource: FgaRefillResource) -> Int {
        switch resource {
        case .sq: return rainbowAppleCount
        case .gold: return goldAppleCount
        case .silver: return silverAppleCount
        case .bronze: return blueAppleCount
        case .copper: return copperAppleCount
        }
    }

    mutating func setCount(_ value: Int, for resource: FgaRefillResource) {
        let clamped = max(0, value)
        switch resource {
        case .sq: rainbowAppleCount = clamped
        case .gold: goldAppleCount = clamped
        case .silver: silverAppleCount = clamped
        case .bronze: blueAppleCount = clamped
        case .copper: copperAppleCount = clamped
        }
    }
}

struct FgaServantEnhancementPrefs: Codable, Equatable {
    var shouldRedirectAscension: Bool = false
    var shouldPerformAscension: Bool = false
    var shouldRedirectGrail: Bool = false
}

enum FgaGameAreaMode: String, Codable, CaseIterable, Identifiable {
    case `default` = "Default"
    case custom = "Custom"

    var id: String { rawValue }

    var label: String {
        switch self {
        case .`default`: return "自動"
        case .custom: return "カスタム"
        }
    }
}

/// `nil` similarity and skill delay leave the engine default in place. The
/// waits default to the engine's own values.
struct FgaFineTunePrefs: Equatable {
    var minSimilarity: Int? = nil
    var mlbSimilarity: Int? = nil
    var stageCounterSimilarity: Int? = nil
    var npCardTypeSimilarity: Int? = nil
    var npCardDetectionSimilarity: Int? = nil
    var stageCounterNew: Bool = false
    var skillDelay: Int? = nil
    var waitMultiplier: Int = 100
    var waitBeforeTurn: Int = 450
    var waitBeforeCards: Int = 1600
    var waitAfterOrderChange: Int = 450
    var servantDetailsWait: Int = 500
    var clickWaitTime: Int = 0
    var clickDuration: Int = 50
    var clickDelay: Int = 10
    var swipeWaitTime: Int = 0
    var swipeDuration: Int = 300
    var swipeMultiplier: Int = 100
    var gameAreaMode: FgaGameAreaMode = .default
    var gameOffsetLeft: Int = 0
    var gameOffsetTop: Int = 0
    var gameOffsetRight: Int = 0
    var gameOffsetBottom: Int = 0

    static let defaults = FgaFineTunePrefs()
    static let contractVersion = 2
}

extension FgaFineTunePrefs: Codable {
    private enum CodingKeys: String, CodingKey {
        case contract, minSimilarity, mlbSimilarity, stageCounterSimilarity, npCardTypeSimilarity
        case npCardDetectionSimilarity, stageCounterNew, skillDelay, waitMultiplier, waitBeforeTurn
        case waitBeforeCards, waitAfterOrderChange, servantDetailsWait, clickWaitTime, clickDuration
        case clickDelay, swipeWaitTime, swipeDuration, swipeMultiplier, gameAreaMode
        case gameOffsetLeft, gameOffsetTop, gameOffsetRight, gameOffsetBottom
    }

    /// A missing or unreadable key takes its default. Prefs saved without
    /// `contract` never wrote their old defaults to the YAML, so the engine
    /// default ran; those values migrate to the engine default. Their custom
    /// game area never reached the YAML either, so it turns automatic and
    /// keeps its margins. Any other old value was written and stays.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let legacy = !c.contains(.contract)
        func read<T: Decodable>(_ key: CodingKeys, _ fallback: T) -> T {
            ((try? c.decodeIfPresent(T.self, forKey: key)) ?? nil) ?? fallback
        }
        func override(_ key: CodingKeys, legacyDefault: Int) -> Int? {
            let value = (try? c.decodeIfPresent(Int.self, forKey: key)) ?? nil
            return legacy && value == legacyDefault ? nil : value
        }
        func wait(_ key: CodingKeys, legacyDefault: Int, engine engineDefault: Int) -> Int {
            let value = read(key, engineDefault)
            return legacy && value == legacyDefault ? engineDefault : value
        }
        let engine = FgaFineTunePrefs()
        self.init(
            minSimilarity: override(.minSimilarity, legacyDefault: 80),
            mlbSimilarity: override(.mlbSimilarity, legacyDefault: 70),
            stageCounterSimilarity: override(.stageCounterSimilarity, legacyDefault: 85),
            npCardTypeSimilarity: override(.npCardTypeSimilarity, legacyDefault: 70),
            npCardDetectionSimilarity: override(.npCardDetectionSimilarity, legacyDefault: 80),
            stageCounterNew: read(.stageCounterNew, engine.stageCounterNew),
            skillDelay: override(.skillDelay, legacyDefault: 500),
            waitMultiplier: read(.waitMultiplier, engine.waitMultiplier),
            waitBeforeTurn: wait(.waitBeforeTurn, legacyDefault: 500, engine: engine.waitBeforeTurn),
            waitBeforeCards: wait(.waitBeforeCards, legacyDefault: 2000, engine: engine.waitBeforeCards),
            waitAfterOrderChange: wait(.waitAfterOrderChange, legacyDefault: 1000, engine: engine.waitAfterOrderChange),
            servantDetailsWait: read(.servantDetailsWait, engine.servantDetailsWait),
            clickWaitTime: wait(.clickWaitTime, legacyDefault: 300, engine: engine.clickWaitTime),
            clickDuration: read(.clickDuration, engine.clickDuration),
            clickDelay: read(.clickDelay, engine.clickDelay),
            swipeWaitTime: wait(.swipeWaitTime, legacyDefault: 700, engine: engine.swipeWaitTime),
            swipeDuration: read(.swipeDuration, engine.swipeDuration),
            swipeMultiplier: read(.swipeMultiplier, engine.swipeMultiplier),
            gameAreaMode: legacy ? .default : read(.gameAreaMode, engine.gameAreaMode),
            gameOffsetLeft: read(.gameOffsetLeft, engine.gameOffsetLeft),
            gameOffsetTop: read(.gameOffsetTop, engine.gameOffsetTop),
            gameOffsetRight: read(.gameOffsetRight, engine.gameOffsetRight),
            gameOffsetBottom: read(.gameOffsetBottom, engine.gameOffsetBottom)
        )
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(Self.contractVersion, forKey: .contract)
        try c.encodeIfPresent(minSimilarity, forKey: .minSimilarity)
        try c.encodeIfPresent(mlbSimilarity, forKey: .mlbSimilarity)
        try c.encodeIfPresent(stageCounterSimilarity, forKey: .stageCounterSimilarity)
        try c.encodeIfPresent(npCardTypeSimilarity, forKey: .npCardTypeSimilarity)
        try c.encodeIfPresent(npCardDetectionSimilarity, forKey: .npCardDetectionSimilarity)
        try c.encode(stageCounterNew, forKey: .stageCounterNew)
        try c.encodeIfPresent(skillDelay, forKey: .skillDelay)
        try c.encode(waitMultiplier, forKey: .waitMultiplier)
        try c.encode(waitBeforeTurn, forKey: .waitBeforeTurn)
        try c.encode(waitBeforeCards, forKey: .waitBeforeCards)
        try c.encode(waitAfterOrderChange, forKey: .waitAfterOrderChange)
        try c.encode(servantDetailsWait, forKey: .servantDetailsWait)
        try c.encode(clickWaitTime, forKey: .clickWaitTime)
        try c.encode(clickDuration, forKey: .clickDuration)
        try c.encode(clickDelay, forKey: .clickDelay)
        try c.encode(swipeWaitTime, forKey: .swipeWaitTime)
        try c.encode(swipeDuration, forKey: .swipeDuration)
        try c.encode(swipeMultiplier, forKey: .swipeMultiplier)
        try c.encode(gameAreaMode, forKey: .gameAreaMode)
        try c.encode(gameOffsetLeft, forKey: .gameOffsetLeft)
        try c.encode(gameOffsetTop, forKey: .gameOffsetTop)
        try c.encode(gameOffsetRight, forKey: .gameOffsetRight)
        try c.encode(gameOffsetBottom, forKey: .gameOffsetBottom)
    }
}

struct FgaPoint: Codable, Equatable {
    var x: Double
    var y: Double
}

struct FgaPrefs: Codable, Equatable {
    var onboardingCompletedVersion: Int = 0
    var scriptMode: FgaScriptMode = .battle
    var gameServerRaw: String = FgaGameServer.jp.rawValue
    var battleConfigList: [String] = []
    var storySkip: Bool = false
    var withdrawEnabled: Bool = false
    var stopOnCEGet: Bool = false
    var stopOnFirstClearRewards: Bool = false
    var useRootForScreenshots: Bool = false
    var useShizuku: Bool = false
    var recordScreen: Bool = false
    var screenshotDrops: Bool = false
    var screenshotDropsUnmodified: Bool = false
    var screenshotBond: Bool = false
    var hidePlayButton: Bool = false
    var debugMode: Bool = false
    var autoStartService: Bool = false
    var checkForUpdates: Bool = true
    var hideSQInAPResources: Bool = true
    var shouldLimitFP: Bool = false
    var limitFP: Int = 10
    var receiveEmbersWhenGiftBoxFull: Bool = false
    var supportSwipesPerUpdate: Int = 10
    var supportMaxUpdates: Int = 5
    var fineTune: FgaFineTunePrefs = FgaFineTunePrefs()
    var maxGoldEmberSetSize: Int = 2
    var maxGoldEmberTotalCount: Int = 100
    var ceBombTargetRarity: Int = 1
    var stopAfterThisRun: Bool = false
    var skipServantFaceCardCheck: Bool = false
    var treatSupportLikeOwnServant: Bool = false
    var playBtnLocation: FgaPoint = FgaPoint(x: 0.02, y: 0.48)
    var dirRoot: String = ""
    var supportImagesExtractedVersion: Int = 0
    var showGameServer: Bool = true
    var servantEnhancement: FgaServantEnhancementPrefs = FgaServantEnhancementPrefs()
    var perServer: [String: FgaServerPrefs] = [:]
    var panelBindings: [String: String] = [:]
    var activePanelJobs: [String] = []

    var gameServer: FgaGameServer {
        get { FgaGameServer(serialized: gameServerRaw) ?? .jp }
        set { gameServerRaw = newValue.rawValue }
    }

    func serverPrefs(for server: FgaGameServer) -> FgaServerPrefs {
        perServer[server.rawValue] ?? FgaServerPrefs()
    }

    mutating func setServerPrefs(_ value: FgaServerPrefs, for server: FgaGameServer) {
        perServer[server.rawValue] = value
    }
}
