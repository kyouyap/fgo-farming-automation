import Foundation

struct PanelField {
    let label: String
    let value: String
}

private enum PanelKey: String, CodingKey {
    case screen, mode, pool, draws, points, cost, freeSlots, event, boxNumber, currency, giftSlots
    case remaining, resetAvailable, row, item, quantity, target, current, after, levelCap, qp, selected
    case maxDraws, maxPoints, firstBox, maxBoxes, maxCurrency, maxStack, maxTotal, goal, maxQp, materials
    case allowDailyFree, free
}

private typealias PanelValues = KeyedDecodingContainer<PanelKey>

private extension PanelValues {
    func field(_ key: PanelKey, _ label: String, _ type: String.Type) throws -> PanelField {
        PanelField(label: label, value: try decode(type, forKey: key))
    }

    func field(_ key: PanelKey, _ label: String, _ type: UInt32.Type) throws -> PanelField {
        PanelField(label: label, value: try decode(type, forKey: key).formatted())
    }

    func field(_ key: PanelKey, _ label: String, _ type: Bool.Type) throws -> PanelField {
        PanelField(label: label, value: try decode(type, forKey: key) ? "はい" : "いいえ")
    }
}

private struct PanelTarget: Decodable {
    private enum Kind: String, Decodable { case servant, skill, craftEssence = "craft_essence" }
    private enum CodingKeys: String, CodingKey { case kind, id, slot }

    let fields: [PanelField]

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        let id = try values.decode(String.self, forKey: .id)
        switch try values.decode(Kind.self, forKey: .kind) {
        case .servant:
            fields = [PanelField(label: "サーヴァント", value: id)]
        case .skill:
            let slot = try values.decode(UInt8.self, forKey: .slot)
            guard (1...3).contains(slot) else {
                throw DecodingError.dataCorruptedError(forKey: .slot, in: values, debugDescription: "スキル枠が範囲外")
            }
            fields = [PanelField(label: "サーヴァント", value: id), PanelField(label: "スキル枠", value: String(slot))]
        case .craftEssence:
            fields = [PanelField(label: "概念礼装", value: id)]
        }
    }
}

struct PanelMaterial: Decodable {
    let item: String
    let quantity, stock: UInt32
    let protected, equipped: Bool
}

struct PanelConfirmation: Decodable {
    private enum Screen: String, Decodable {
        case friendPoints = "friend_points", dailyFree = "daily_free", lottery, reset, gift, enhance
    }

    let mode: PanelPolicy.Mode
    let title: String
    let fields: [PanelField]
    let materials: [PanelMaterial]

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: PanelKey.self)
        let screen = try values.decode(Screen.self, forKey: .screen)
        switch screen {
        case .friendPoints:
            mode = .friendPoints
            title = "フレンドポイント召喚"
            fields = try [values.field(.pool, "召喚先", String.self),
                          values.field(.draws, "召喚回数", UInt32.self),
                          values.field(.cost, "今回消費するフレンドポイント", UInt32.self),
                          values.field(.points, "フレンドポイント残高", UInt32.self),
                          values.field(.freeSlots, "空き枠", UInt32.self)]
        case .dailyFree:
            mode = .friendPoints
            title = "毎日無料のフレンドポイント召喚"
            guard try values.decode(Bool.self, forKey: .free) else {
                throw DecodingError.dataCorruptedError(forKey: .free, in: values, debugDescription: "無料召喚の条件が不一致")
            }
            fields = try [values.field(.pool, "召喚先", String.self),
                          values.field(.draws, "召喚回数", UInt32.self),
                          values.field(.freeSlots, "空き枠", UInt32.self),
                          PanelField(label: "今回消費するフレンドポイント", value: "0")]
        case .lottery:
            mode = .lottery
            title = "ボックス抽選"
            fields = try [values.field(.event, "イベント", String.self),
                          values.field(.boxNumber, "箱番号", UInt32.self),
                          values.field(.draws, "抽選回数", UInt32.self),
                          values.field(.cost, "今回消費する通貨", UInt32.self),
                          values.field(.currency, "通貨残高", UInt32.self),
                          values.field(.giftSlots, "プレゼントの空き枠", UInt32.self)]
        case .reset:
            mode = .lottery
            title = "ボックス切替"
            fields = try [values.field(.event, "イベント", String.self),
                          values.field(.boxNumber, "切替前の箱番号", UInt32.self),
                          values.field(.remaining, "箱の残りの景品数", UInt32.self),
                          values.field(.resetAvailable, "切替可能", Bool.self)]
        case .gift:
            mode = .gifts
            title = "プレゼント受取"
            fields = try [values.field(.row, "受取行", String.self),
                          values.field(.item, "受取対象", String.self),
                          values.field(.quantity, "今回受け取る個数", UInt32.self),
                          values.field(.freeSlots, "空き枠", UInt32.self)]
        case .enhance:
            mode = .enhance
            title = "強化"
            fields = try values.decode(PanelTarget.self, forKey: .target).fields
                + [values.field(.current, "現在のレベル", UInt32.self),
                   values.field(.after, "強化後のレベル", UInt32.self),
                   values.field(.levelCap, "レベル上限", UInt32.self),
                   values.field(.cost, "今回消費するQP", UInt32.self),
                   values.field(.qp, "QP残高", UInt32.self)]
        }
        materials = screen == .enhance ? try values.decode([PanelMaterial].self, forKey: .selected) : []
    }
}

struct PanelUsage: Decodable {
    let count, spent, resets: UInt32
    let level: UInt32?
    let materials: [String: UInt32]
    let dailyFree: Bool?
}

struct PanelLimit {
    let label: String
    let maximum: UInt32
    let used: (PanelUsage) -> UInt32
}

struct PanelPolicy: Decodable {
    enum Mode: String, Decodable { case friendPoints = "friend_points", lottery, gifts, enhance }

    let mode: Mode
    let limits: [PanelLimit]
    let fields: [PanelField]

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: PanelKey.self)
        mode = try values.decode(Mode.self, forKey: .mode)

        func limit(_ key: PanelKey, _ label: String, _ usage: KeyPath<PanelUsage, UInt32>) throws -> PanelLimit {
            PanelLimit(label: label, maximum: try values.decode(UInt32.self, forKey: key), used: { $0[keyPath: usage] })
        }

        switch mode {
        case .friendPoints:
            let paid = try [limit(.maxDraws, "ポイントを使う召喚回数", \.count),
                            limit(.maxPoints, "フレンドポイント", \.spent)]
            let allowsFree = try values.decodeIfPresent(Bool.self, forKey: .allowDailyFree) ?? false
            limits = paid + [PanelLimit(label: "無料召喚の利用回数", maximum: allowsFree ? 1 : 0,
                                         used: { $0.dailyFree == true ? 1 : 0 })]
            fields = []
        case .lottery:
            let boxes = try values.decode(UInt32.self, forKey: .maxBoxes)
            limits = try [limit(.maxDraws, "抽選回数", \.count),
                          limit(.maxCurrency, "イベント通貨", \.spent),
                          PanelLimit(label: "箱切替の回数", maximum: boxes > 0 ? boxes - 1 : 0, used: { $0.resets })]
            fields = try [values.field(.firstBox, "開始時の箱番号", UInt32.self),
                          values.field(.maxBoxes, "対象にする箱の上限", UInt32.self)]
        case .gifts:
            limits = try [limit(.maxTotal, "受取個数", \.count)]
            fields = try [values.field(.maxStack, "1回の受取上限", UInt32.self)]
        case .enhance:
            let materialLimits = try values.decode([String: UInt32].self, forKey: .materials)
            limits = try [limit(.maxQp, "QP", \.spent)] + materialLimits.sorted { $0.key < $1.key }.map { item, maximum in
                PanelLimit(label: "素材 \(item)", maximum: maximum, used: { $0.materials[item, default: 0] })
            }
            fields = try [values.field(.goal, "目標レベル", UInt32.self)]
        }
    }
}

struct PanelSummary {
    let job: String
    let policy: PanelPolicy
    let usage: PanelUsage
}

struct PanelOffer {
    let summary: PanelSummary
    let confirmation: PanelConfirmation
    let projected: PanelUsage
    let token: String
}

enum PanelResponse: Decodable {
    case offer(PanelOffer)
    case confirmed(PanelSummary, sent: Bool)

    private enum CodingKeys: String, CodingKey {
        case job, policy, usage, confirmation, projected, approveOnce, sent, confirmed
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        let job = try values.decode(String.self, forKey: .job)
        let policy = try values.decode(PanelPolicy.self, forKey: .policy)
        let usage = try values.decode(PanelUsage.self, forKey: .usage)
        let summary = PanelSummary(job: job, policy: policy, usage: usage)
        let sent = try values.decode(Bool.self, forKey: .sent)
        if try values.decodeIfPresent(Bool.self, forKey: .confirmed) == true {
            guard !values.contains(.approveOnce), !values.contains(.confirmation), !values.contains(.projected) else {
                throw DecodingError.dataCorruptedError(forKey: .confirmed, in: values, debugDescription: "結果と承認用データが混在")
            }
            self = .confirmed(summary, sent: sent)
            return
        }
        let confirmation = try values.decode(PanelConfirmation.self, forKey: .confirmation)
        let token = try values.decode(String.self, forKey: .approveOnce)
        guard !sent, confirmation.mode == policy.mode, token.utf8.count == 64,
              token.utf8.allSatisfy({ (48...57).contains($0) || (97...102).contains($0) }) else {
            throw DecodingError.dataCorruptedError(forKey: .approveOnce, in: values, debugDescription: "承認用データが不正")
        }
        self = .offer(try PanelOffer(summary: summary, confirmation: confirmation,
                                     projected: values.decode(PanelUsage.self, forKey: .projected), token: token))
    }
}
