import Foundation

struct PanelField: Equatable {
    let label: String
    let value: String
}

private enum PanelKey: String, CodingKey {
    case material, pickMaterials, rows, maxScrolls, gift, giftPlan, previousGifts, maxGiftRows, selectGifts, maxPickMaterials, selection, slot
    case nextPage, levels, screen, mode, pool, draws, points, cost, freeSlots, event, boxNumber, currency, giftSlots
    case resetWhen, prizeClaimed, remaining, resetAvailable, nextDraw, row, item, quantity, target, current, after, levelCap, qp, selected, selectedTotal
    case maxDraws, maxPoints, firstBox, maxBoxes, maxCurrency, maxStack, maxTotal, goal, maxQp, materials
    case allowDailyFree, maxSummons, free, exp, gain
    case onFull, full, items
    case stage, nextCap, redirect, destination, ascendTo
    case ceBomb, rarity, maxBases, baseRarity, duplicateRarity, duplicateLevel, duplicateId
    case base, baseSlot, selectBase, baseIds, level, projection, servant, skillGoals
    case skipMaterialShortages, shortage, skipLockedSkills
    case emberSelection, maxEmbers, allowMinimum, choice, requiredQp, confirmation
}

private typealias PanelValues = KeyedDecodingContainer<PanelKey>

private extension PanelValues {
    func scrollLimit() throws -> UInt32? {
        guard let maximum = try decodeIfPresent(UInt32.self, forKey: .maxScrolls) else { return nil }
        guard (1...100).contains(maximum) else {
            throw DecodingError.dataCorruptedError(forKey: .maxScrolls, in: self, debugDescription: "スクロール上限が範囲外")
        }
        return maximum
    }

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

struct PanelTarget: Decodable, Equatable {
    private enum Kind: String, Decodable { case servant, skill, craftEssence = "craft_essence" }
    private enum CodingKeys: String, CodingKey { case kind, id, slot }

    let fields: [PanelField]
    let id: String
    let skillSlot: Int?
    private let kind: Kind
    var isCraftEssence: Bool { kind == .craftEssence }
    var isServant: Bool { kind == .servant }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decode(String.self, forKey: .id)
        kind = try values.decode(Kind.self, forKey: .kind)
        switch kind {
        case .servant:
            skillSlot = nil
            fields = [PanelField(label: "サーヴァント", value: id)]
        case .skill:
            let slot = try values.decode(Int.self, forKey: .slot)
            guard (1...3).contains(slot) else {
                throw DecodingError.dataCorruptedError(forKey: .slot, in: values, debugDescription: "スキル枠が範囲外")
            }
            skillSlot = slot
            fields = [PanelField(label: "サーヴァント", value: id), PanelField(label: "スキル枠", value: String(slot))]
        case .craftEssence:
            skillSlot = nil
            fields = [PanelField(label: "概念礼装", value: id)]
        }
    }
}

struct PanelMaterialCopy: Decodable, Equatable {
    let slotId: String
    let level: UInt32
    let rarity: UInt8
}

struct PanelMaterial: Decodable, Equatable {
    let item: String
    let quantity, stock: UInt32
    let protected, equipped: Bool
    let copy: PanelMaterialCopy?

    var canSelect: Bool { quantity == 1 && stock >= quantity && !protected && !equipped }
}

struct PanelMaterialSelection: Decodable, Equatable {
    let current, levelCap: UInt32
    let material: PanelMaterial

    init(from decoder: Decoder) throws {
        try self.init(values: decoder.container(keyedBy: PanelKey.self))
    }

    fileprivate init(values: PanelValues) throws {
        current = try values.decode(UInt32.self, forKey: .current)
        levelCap = try values.decode(UInt32.self, forKey: .levelCap)
        material = try values.decode(PanelMaterial.self, forKey: .material)
        guard current > 0, current < levelCap, material.canSelect else {
            throw DecodingError.dataCorruptedError(forKey: .material, in: values, debugDescription: "選択素材の条件が不正")
        }
    }
}

struct PanelCEBase: Decodable, Equatable {
    let slot, duplicateSlot, item: String
    let level: UInt32
    let rarity: UInt8

    var valid: Bool {
        level == 1 && (1...2).contains(rarity) && slot != duplicateSlot
            && [slot, duplicateSlot, item].allSatisfy { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }

    var fields: [PanelField] {
        [PanelField(label: "ベース礼装", value: item), PanelField(label: "レアリティ / レベル", value: "★\(rarity) / Lv.\(level)"),
         PanelField(label: "ベースの枠", value: slot), PanelField(label: "同名素材の枠", value: duplicateSlot)]
    }
}

struct PanelCEBaseStage: Decodable, Equatable {
    let base: PanelCEBase
    let materialsOpen: Bool
}

struct PanelMaterialInventory: Decodable, Equatable {
    let baseSlot: String?
    var page: Int?
    private(set) var returning: Bool?
    let target: PanelTarget
    let current, levelCap: UInt32
    var selected: [String: PanelMaterial]

    var valid: Bool {
        current > 0 && current < levelCap && selected.keys.allSatisfy { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
            && (page.map { (1...20).contains($0) } ?? true)
            && (returning != true || (page != nil && baseSlot != nil))
            && selected.values.allSatisfy(\.canSelect) && Set(selected.values.map(\.item)).count == selected.count
    }

    func adding(slot: String, material: PanelMaterial) -> Self? {
        guard selected[slot] == nil else { return nil }
        var next = self
        next.selected[slot] = material
        return next.valid ? next : nil
    }

    func advancing(to destination: Int) -> Self? {
        guard let page, (1...20).contains(destination) else { return nil }
        let forward = returning != true && destination == page + 1
        let backward = baseSlot != nil && destination == page - 1
        guard forward || backward else { return nil }
        var next = self
        next.page = destination
        if backward { next.returning = true }
        return next
    }

    func matchesMaterials(_ materials: [PanelMaterial]) -> Bool {
        selected.count == materials.count && selected.values.allSatisfy(materials.contains)
    }
}

enum PanelDestination: String, Decodable {
    case ascension, grail
    var label: String { self == .ascension ? "霊基再臨" : "聖杯転臨" }
}

struct PanelGiftRow: Decodable, Equatable {
    let row, item: String
    let quantity: UInt32

    var valid: Bool {
        !row.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !item.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && quantity > 0
    }
}

struct PanelGiftScroll {
    let rows: [PanelGiftRow]
    let freeSlots: UInt32

    fileprivate init(values: PanelValues) throws {
        rows = try values.decode([PanelGiftRow].self, forKey: .rows)
        freeSlots = try values.decode(UInt32.self, forKey: .freeSlots)
        guard rows.count >= 2, freeSlots > 0, Set(rows.map(\.row)).count == rows.count,
              rows.allSatisfy(\.valid) else {
            throw DecodingError.dataCorruptedError(forKey: .rows, in: values, debugDescription: "プレゼント一覧の行・空き枠が不正")
        }
    }

    var fields: [PanelField] {
        [PanelField(label: "空き枠", value: freeSlots.formatted())] + rows.map { row in
            PanelField(label: "表示中の行 \(row.row)", value: "\(row.item) ×\(row.quantity.formatted())")
        }
    }
}

/// The planner's own account of one gift page, shown before approval. It is
/// display only, but must agree with itself and with the approved plan.
struct PanelGiftReview: Decodable, Equatable {
    struct Excluded: Decodable, Equatable {
        let row, item: String
        let quantity: UInt32
        let reason: String
    }

    struct ItemBudget: Decodable, Equatable {
        let item: String
        let minStack, maxStack, received, planned, maxTotal: UInt32
    }

    struct TotalBudget: Decodable, Equatable {
        let received, planned, maxTotal: UInt32
    }

    let freeSlots, plannedTotal, remainingSlots, unregistered: UInt32
    let planned: [PanelGiftRow]
    let excluded: [Excluded]
    let limits: [ItemBudget]
    let total: TotalBudget

    private func fits(_ received: UInt32, _ planned: UInt32, _ maximum: UInt32) -> Bool {
        UInt64(received) + UInt64(planned) <= UInt64(maximum)
    }

    func agrees(with plan: [PanelGiftRow], freeSlots shown: UInt32?) -> Bool {
        let sum = planned.reduce(UInt64(0)) { $0 + UInt64($1.quantity) }
        return planned.allSatisfy(\.valid) && Set(planned.map(\.row)).count == planned.count
            && excluded.allSatisfy { !$0.row.isEmpty && !$0.item.isEmpty && $0.quantity > 0 && !$0.reason.isEmpty }
            && sum == UInt64(plannedTotal) && plannedTotal <= freeSlots && remainingSlots == freeSlots - plannedTotal
            && total.planned == plannedTotal && fits(total.received, total.planned, total.maxTotal)
            && limits.allSatisfy { limit in
                limit.minStack > 0 && limit.minStack <= limit.maxStack && fits(limit.received, limit.planned, limit.maxTotal)
                    && UInt64(limit.planned) == planned.filter { $0.item == limit.item }
                        .reduce(UInt64(0)) { $0 + UInt64($1.quantity) }
            }
            && (plan.isEmpty || plan == planned) && shown == freeSlots
    }

    var fields: [PanelField] {
        planned.map { PanelField(label: "この頁の受取予定 \($0.row)", value: "\($0.item) ×\($0.quantity)") }
            + [PanelField(label: "この頁の受取予定の合計", value: "\(plannedTotal)個"),
               PanelField(label: "この頁を受け取った後の空き枠", value: "\(remainingSlots) / 現在 \(freeSlots)")]
            + limits.map { limit in
                PanelField(label: "\(limit.item) の受取数",
                           value: "受取済み \(limit.received) + この頁の予定 \(limit.planned) / 上限 \(limit.maxTotal)（1行 \(limit.minStack)〜\(limit.maxStack)個）")
            }
            + [PanelField(label: "合計の受取数",
                          value: "受取済み \(total.received) + この頁の予定 \(total.planned) / 上限 \(total.maxTotal)")]
            + excluded.map { PanelField(label: "対象外 \($0.row)", value: "\($0.item) ×\($0.quantity)：\($0.reason)") }
            + (unregistered > 0 ? [PanelField(label: "未登録の品の行", value: "\(unregistered)行（受け取りません）")] : [])
    }
}

private struct PanelLotteryDraw: Decodable {
    let draws, currency, cost, giftSlots: UInt32

    var fitsStockAndBalance: Bool {
        draws > 0 && draws <= giftSlots && cost > 0 && cost <= currency
    }
}

struct PanelEmberChoice: Decodable, Equatable {
    enum Mode: String, Decodable {
        case autoFill = "auto_fill", checkLowQP = "check_low_qp", minimum

        var title: String {
            switch self {
            case .autoFill: return "種火を自動選択"
            case .checkLowQP: return "QP不足の確認画面を開く"
            case .minimum: return "最小数の種火を選択"
            }
        }
    }

    let target: PanelTarget
    let current, levelCap, qp: UInt32
    let mode: Mode
    let requiredQp: UInt32?

    var valid: Bool {
        target.isServant && !target.id.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && (1..<max(levelCap, 1)).contains(current) && qp > 0
            && (mode == .autoFill ? requiredQp == nil : (requiredQp ?? 0) > qp)
    }

    var fields: [PanelField] {
        target.fields + [
            PanelField(label: "現在のレベル / 上限", value: "\(current) / \(levelCap)"),
            PanelField(label: "QP残高", value: qp.formatted()),
        ] + (requiredQp.map { [PanelField(label: "不足時の必要QP", value: $0.formatted())] } ?? [])
    }

    func matches(_ stage: PanelEmberStage) -> Bool {
        switch stage {
        case .lowQpCheck(let next):
            return mode == .autoFill && sameTarget(as: next)
        case .lowQp(let next):
            return (mode == .autoFill || (mode == .checkLowQP && requiredQp == next.requiredQp)) && sameTarget(as: next)
        case .selected(let projection):
            return mode != .checkLowQP && target == projection.target && current == projection.current
                && levelCap == projection.levelCap && qp == projection.qp
                && (mode != .minimum || projection.selectedTotal == 1)
        case .awaitingSelection:
            return false
        }
    }

    private func sameTarget(as other: Self) -> Bool {
        target == other.target && current == other.current && levelCap == other.levelCap && qp == other.qp
    }
}

struct PanelEmberProjection: Decodable, Equatable {
    struct Exp: Decodable, Equatable {
        let remaining, gain: UInt32
    }

    let target: PanelTarget
    let current, after, levelCap, qp, cost, selectedTotal: UInt32
    let selected: [PanelMaterial]
    let exp: Exp?

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: PanelKey.self)
        guard try values.decode(String.self, forKey: .screen) == "enhance", !values.contains(.ceBomb) else {
            throw DecodingError.dataCorruptedError(forKey: .screen, in: values, debugDescription: "種火での強化画面が不正")
        }
        target = try values.decode(PanelTarget.self, forKey: .target)
        current = try values.decode(UInt32.self, forKey: .current)
        after = try values.decode(UInt32.self, forKey: .after)
        levelCap = try values.decode(UInt32.self, forKey: .levelCap)
        qp = try values.decode(UInt32.self, forKey: .qp)
        cost = try values.decode(UInt32.self, forKey: .cost)
        selectedTotal = try values.decode(UInt32.self, forKey: .selectedTotal)
        selected = try values.decode([PanelMaterial].self, forKey: .selected)
        exp = try values.decodeIfPresent(Exp.self, forKey: .exp)
    }

    var valid: Bool {
        target.isServant && current > 0 && current < levelCap && after >= current && after <= levelCap
            && cost > 0 && cost <= qp && (1...20).contains(selectedTotal) && selected.count <= Int(selectedTotal)
            && Set(selected.map(\.item)).count == selected.count
            && selected.reduce(UInt64(0), { $0 + UInt64($1.quantity) }) == UInt64(selectedTotal)
            && selected.allSatisfy { material in
                !material.item.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && material.item != target.id
                    && material.quantity > 0 && material.quantity <= material.stock
                    && !material.protected && !material.equipped && material.copy == nil
            }
            && (exp.map { $0.gain > 0 && $0.remaining > 0 && ($0.gain < $0.remaining) == (after == current) }
                ?? (after > current))
    }
}

enum PanelEmberStage: Decodable, Equatable {
    case awaitingSelection(PanelEmberChoice)
    case lowQpCheck(PanelEmberChoice)
    case lowQp(PanelEmberChoice)
    case selected(PanelEmberProjection)

    private enum Name: String, Decodable {
        case awaitingSelection = "awaiting_selection", lowQpCheck = "low_qp_check", lowQp = "low_qp", selected
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: PanelKey.self)
        let name = try values.decode(Name.self, forKey: .stage)
        if name == .selected, !values.contains(.choice) {
            self = .selected(try values.decode(PanelEmberProjection.self, forKey: .confirmation))
            return
        }
        guard !values.contains(.confirmation) else {
            throw DecodingError.dataCorruptedError(forKey: .stage, in: values, debugDescription: "種火選択の段階が混在")
        }
        let choice = try values.decode(PanelEmberChoice.self, forKey: .choice)
        switch name {
        case .awaitingSelection where choice.valid: self = .awaitingSelection(choice)
        case .lowQpCheck where choice.valid && choice.mode == .checkLowQP: self = .lowQpCheck(choice)
        case .lowQp where choice.valid && choice.mode == .minimum: self = .lowQp(choice)
        default:
            throw DecodingError.dataCorruptedError(forKey: .stage, in: values, debugDescription: "種火選択の段階が不正")
        }
    }

    var status: String {
        switch self {
        case .awaitingSelection: return "結果を照合中"
        case .lowQpCheck: return "QP不足の確認画面を開けます"
        case .lowQp: return "QP不足のため最小数を選択できます"
        case .selected: return "選択済み。強化の承認待ち"
        }
    }
}

struct PanelConfirmation: Decodable {
    private enum Screen: String, Decodable {
        case friendPoints = "friend_points", dailyFree = "daily_free", lottery, lotteryFull = "lottery_full", reset, gift, enhance, redirect, ascend
        case openSkill = "open_skill", skipSkillShortage = "skip_skill_shortage"
        case pickMaterial = "pick_material", scrollGifts = "scroll_gifts"
        case selectGift = "select_gift", receiveGift = "receive_gift"
        case selectMaterial = "select_material", reviewMaterials = "review_materials"
        case advanceMaterialPage = "advance_material_page"
        case selectCEBase = "select_ce_base", openCEMaterials = "open_ce_materials"
        case chooseEmbers = "choose_embers"
    }

    private struct EnhancementIdentity {
        let target: PanelTarget
        let current, levelCap: UInt32
        let baseSlot: String?
        let skillStep: PanelSkillStep?

        init(values: PanelValues) throws {
            baseSlot = values.contains(.ceBomb)
                ? try values.nestedContainer(keyedBy: PanelKey.self, forKey: .ceBomb).decodeIfPresent(String.self, forKey: .baseSlot)
                : nil
            target = try values.decode(PanelTarget.self, forKey: .target)
            current = try values.decode(UInt32.self, forKey: .current)
            levelCap = try values.decode(UInt32.self, forKey: .levelCap)
            if let slot = target.skillSlot, levelCap == 10, !values.contains(.ceBomb), !values.contains(.exp) {
                let after = try values.decode(UInt32.self, forKey: .after)
                let cost = try values.decode(UInt32.self, forKey: .cost)
                let qp = try values.decode(UInt32.self, forKey: .qp)
                let total = try values.decode(UInt32.self, forKey: .selectedTotal)
                skillStep = (1...9).contains(current) && after == current + 1 && cost > 0 && cost <= qp
                    ? PanelSkillStep(servant: target.id, slot: slot, current: current, after: after, cost: cost, selectedTotal: total)
                    : nil
            } else {
                skillStep = nil
            }
        }
    }

    private let screen: Screen
    private let enhancementIdentity: EnhancementIdentity?
    let mode: PanelPolicy.Mode
    let title: String
    let fields: [PanelField]
    let materials: [PanelMaterial]
    let materialSelection: PanelMaterialSelection?
    let materialInventory: PanelMaterialInventory?
    let plannedInventory: PanelMaterialInventory?
    let ceBase: PanelCEBase?
    let emberChoice: PanelEmberChoice?
    let emberProjection: PanelEmberProjection?
    private let openBaseSlot: String?
    private let openBaseItem: String?
    private let openBaseRarity: UInt8?

    var opensCEMaterials: Bool { screen == .openCEMaterials }
    var selectsMaterial: Bool { screen == .pickMaterial || screen == .selectMaterial }
    var movesMaterialPage: Bool { screen == .advanceMaterialPage }
    let giftScroll: PanelGiftScroll?
    let checkboxGift: PanelGiftRow?
    /// Free slots shown on a gift list action, to compare with its review.
    let giftCapacity: UInt32?
    let giftPlan: [PanelGiftRow]
    let previousGifts: [PanelGiftRow]
    var giftRows: [PanelGiftRow] { previousGifts + [checkboxGift].compactMap { $0 } }

    var selectsGift: Bool { screen == .selectGift }
    var isLegacyGift: Bool { screen == .gift }

    let skillMenu: PanelSkillMenu?
    let skillSkip: PanelSkillSkip?
    var isEnhancement: Bool { screen == .enhance }
    var skillStep: PanelSkillStep? { enhancementIdentity?.skillStep }
    var isLotteryFull: Bool { screen == .lotteryFull }
    var resetsLottery: Bool { screen == .reset }
    fileprivate let nextLotteryDraw: PanelLotteryDraw?
    var isGiftScroll: Bool { giftScroll != nil }
    var hasPendingState: Bool {
        skillMenu != nil || skillSkip != nil || isLotteryFull || isGiftScroll || checkboxGift != nil || materialSelection != nil || materialInventory != nil
            || ceBase != nil || opensCEMaterials
    }

    func matchesOpenCE(_ base: PanelCEBase) -> Bool {
        opensCEMaterials && openBaseSlot == base.slot && openBaseItem == base.item && openBaseRarity == base.rarity
    }

    func matchesInventory(_ inventory: PanelMaterialInventory) -> Bool {
        guard let identity = enhancementIdentity else { return false }
        return identity.target == inventory.target && identity.current == inventory.current
            && identity.levelCap == inventory.levelCap && identity.baseSlot == inventory.baseSlot && inventory.matchesMaterials(materials)
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: PanelKey.self)
        screen = try values.decode(Screen.self, forKey: .screen)
        nextLotteryDraw = screen == .reset ? try values.decodeIfPresent(PanelLotteryDraw.self, forKey: .nextDraw) : nil
        skillMenu = screen == .openSkill ? try PanelSkillMenu(from: decoder) : nil
        skillSkip = screen == .skipSkillShortage ? try PanelSkillSkip(from: decoder) : nil
        enhancementIdentity = screen == .enhance ? try EnhancementIdentity(values: values) : nil
        emberChoice = screen == .chooseEmbers ? try values.decode(PanelEmberChoice.self, forKey: .choice) : nil
        emberProjection = screen == .enhance ? try? PanelEmberProjection(from: decoder) : nil
        if screen == .selectCEBase {
            let base = try values.decode(PanelCEBase.self, forKey: .base)
            guard base.valid else {
                throw DecodingError.dataCorruptedError(forKey: .base, in: values, debugDescription: "別枠の同名礼装を確認できません")
            }
            ceBase = base
        } else {
            ceBase = nil
        }
        if screen == .openCEMaterials {
            let target = try values.decode(PanelTarget.self, forKey: .target)
            let level = try values.decode(UInt32.self, forKey: .level)
            let selected = try values.decode(UInt32.self, forKey: .selectedTotal)
            guard target.isCraftEssence, level == 1, selected == 0 else {
                throw DecodingError.dataCorruptedError(forKey: .target, in: values, debugDescription: "素材一覧を開く前のベース礼装が不正")
            }
            openBaseSlot = try values.decode(String.self, forKey: .baseSlot)
            openBaseItem = target.id
            openBaseRarity = try values.decode(UInt8.self, forKey: .rarity)
        } else {
            openBaseSlot = nil
            openBaseItem = nil
            openBaseRarity = nil
        }
        materialSelection = screen == .pickMaterial ? try PanelMaterialSelection(values: values) : nil
        if screen == .selectMaterial || screen == .reviewMaterials || screen == .advanceMaterialPage {
            let inventory = try values.decode(PanelMaterialInventory.self, forKey: .selection)
            guard inventory.valid else {
                throw DecodingError.dataCorruptedError(forKey: .selection, in: values, debugDescription: "選択済み素材が不正")
            }
            materialInventory = inventory
            if screen == .selectMaterial {
                let slot = try values.decode(String.self, forKey: .slot)
                let material = try values.decode(PanelMaterial.self, forKey: .material)
                guard let planned = inventory.adding(slot: slot, material: material) else {
                    throw DecodingError.dataCorruptedError(forKey: .selection, in: values, debugDescription: "追加する素材が不正")
                }
                plannedInventory = planned
            } else if screen == .advanceMaterialPage {
                let destination = try values.decode(Int.self, forKey: .nextPage)
                guard let planned = inventory.advancing(to: destination) else {
                    throw DecodingError.dataCorruptedError(forKey: .nextPage, in: values, debugDescription: "移動先の素材ページが不正")
                }
                plannedInventory = planned
            } else {
                plannedInventory = inventory
            }
        } else {
            materialInventory = nil
            plannedInventory = nil
        }
        giftScroll = screen == .scrollGifts ? try PanelGiftScroll(values: values) : nil
        giftPlan = try values.decodeIfPresent([PanelGiftRow].self, forKey: .giftPlan) ?? []
        previousGifts = try values.decodeIfPresent([PanelGiftRow].self, forKey: .previousGifts) ?? []
        if screen == .selectGift || screen == .receiveGift {
            let row = try values.decode(PanelGiftRow.self, forKey: .gift)
            let capacity = try values.decode(UInt32.self, forKey: .freeSlots)
            let count = try values.decode(UInt32.self, forKey: .selectedTotal)
            let rows = previousGifts + [row]
            guard giftPlan.isEmpty || (giftPlan.count <= 99 && giftPlan.starts(with: rows)
                      && (screen == .selectGift || giftPlan == rows)
                      && giftPlan.reduce(UInt64(0), { $0 + UInt64($1.quantity) }) <= UInt64(capacity)),
                  rows.count <= 99, rows.allSatisfy(\.valid), Set(rows.map(\.row)).count == rows.count,
                  rows.reduce(UInt64(0), { $0 + UInt64($1.quantity) }) <= UInt64(capacity),
                  count == previousGifts.count + (screen == .selectGift ? 0 : 1) else {
                throw DecodingError.dataCorruptedError(forKey: .gift, in: values, debugDescription: "受取行・選択数・空き枠が不一致")
            }
            checkboxGift = row
            giftCapacity = capacity
        } else {
            guard previousGifts.isEmpty else {
                throw DecodingError.dataCorruptedError(forKey: .previousGifts, in: values, debugDescription: "選択済み行が不正")
            }
            checkboxGift = nil
            giftCapacity = screen == .gift ? try values.decodeIfPresent(UInt32.self, forKey: .freeSlots) : giftScroll?.freeSlots
        }
        switch screen {
        case .friendPoints:
            mode = .friendPoints
            title = "フレンドポイント召喚"
            fields = try [values.field(.pool, "召喚先", String.self),
                          values.field(.draws, "今回の召喚枚数", UInt32.self),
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
                          values.field(.draws, "今回の召喚枚数", UInt32.self),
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
        case .lotteryFull:
            mode = .lottery
            title = "満杯のプレゼントボックスへ移動"
            guard try values.decode(Bool.self, forKey: .full),
                  try values.decode(UInt32.self, forKey: .giftSlots) == 0 else {
                throw DecodingError.dataCorruptedError(forKey: .full, in: values, debugDescription: "満杯表示と空き枠が不一致")
            }
            fields = try [values.field(.event, "イベント", String.self),
                          values.field(.boxNumber, "箱番号", UInt32.self),
                          values.field(.giftSlots, "プレゼントの空き枠", UInt32.self),
                          values.field(.full, "満杯表示", Bool.self)]
        case .reset:
            mode = .lottery
            title = "ボックス切替"
            var details = try [values.field(.event, "イベント", String.self),
                               values.field(.boxNumber, "切替前の箱番号", UInt32.self),
                               values.field(.remaining, "箱の残りの景品数", UInt32.self),
                               values.field(.resetAvailable, "切替可能", Bool.self)]
            if values.contains(.prizeClaimed) {
                details.append(try values.field(.prizeClaimed, "当たり景品を取得済み", Bool.self))
            }
            if let draw = nextLotteryDraw {
                details += [
                    PanelField(label: "切替後の抽選回数", value: draw.draws.formatted()),
                    PanelField(label: "切替後の抽選費用", value: draw.cost.formatted()),
                    PanelField(label: "イベント通貨残高", value: draw.currency.formatted()),
                    PanelField(label: "プレゼントの空き枠", value: draw.giftSlots.formatted()),
                ]
            }
            fields = details
        case .gift:
            mode = .gifts
            title = "プレゼント受取"
            fields = try [values.field(.row, "受取行", String.self),
                          values.field(.item, "受取対象", String.self),
                          values.field(.quantity, "今回受け取る個数", UInt32.self),
                          values.field(.freeSlots, "空き枠", UInt32.self)]
        case .selectGift, .receiveGift:
            mode = .gifts
            title = screen == .selectGift ? "プレゼント1行を選択" : "選択したプレゼントを受取"
            guard let gift = checkboxGift else {
                throw DecodingError.dataCorruptedError(forKey: .gift, in: values, debugDescription: "選択する行が不明")
            }
            fields = try previousGifts.map { PanelField(label: "選択済み " + $0.row, value: $0.item + " ×" + $0.quantity.formatted()) }
                + [PanelField(label: "対象行", value: gift.row),
                          PanelField(label: "品目", value: gift.item),
                          PanelField(label: "個数", value: gift.quantity.formatted()),
                          values.field(.freeSlots, "空き枠", UInt32.self)]
        case .scrollGifts:
            mode = .gifts
            title = "プレゼント一覧をスクロール"
            fields = giftScroll?.fields ?? []
        case .openSkill:
            guard let menu = skillMenu else {
                throw DecodingError.dataCorruptedError(forKey: .levels, in: values, debugDescription: "強化するスキルが不明")
            }
            mode = .skillUpgrade
            title = "強化するスキルを選択"
            fields = [PanelField(label: "サーヴァント", value: menu.servant),
                      PanelField(label: "開くスキル枠", value: String(menu.slot))]
                + menu.levels.enumerated().compactMap { index, level in
                    level.map { PanelField(label: "枠 " + String(index + 1), value: "Lv." + String($0)) }
                }
        case .skipSkillShortage:
            guard let skip = skillSkip, skip.shortage.verified else {
                throw DecodingError.dataCorruptedError(forKey: .shortage, in: values, debugDescription: "必要数と在庫から素材不足を確認できません")
            }
            mode = .skillUpgrade
            title = "素材不足のスキル枠を見送る"
            fields = [PanelField(label: "サーヴァント", value: skip.servant),
                      PanelField(label: "見送るスキル枠", value: "\(skip.slot)（Lv.\(skip.current)）"),
                      PanelField(label: "不足する素材", value: skip.shortage.material),
                      PanelField(label: "必要数と在庫", value: "\(skip.shortage.required) / \(skip.shortage.stock)")]
        case .chooseEmbers:
            guard let emberChoice, emberChoice.valid else {
                throw DecodingError.dataCorruptedError(forKey: .choice, in: values, debugDescription: "種火選択の表示が不正")
            }
            mode = .enhance
            title = emberChoice.mode.title
            fields = emberChoice.fields
        case .pickMaterial:
            mode = .enhance
            title = "強化素材を選択"
            guard try values.decode(UInt32.self, forKey: .selectedTotal) == 0 else {
                throw DecodingError.dataCorruptedError(forKey: .selectedTotal, in: values, debugDescription: "選択済みの素材があります")
            }
            fields = try values.decode(PanelTarget.self, forKey: .target).fields
                + [values.field(.current, "現在のレベル", UInt32.self),
                   values.field(.levelCap, "レベル上限", UInt32.self)]
        case .selectCEBase, .openCEMaterials:
            mode = .enhance
            if let ceBase {
                title = "ベース礼装を1枚選択"
                fields = ceBase.fields
            } else {
                title = "ベース礼装の素材一覧へ移動"
                fields = try values.decode(PanelTarget.self, forKey: .target).fields
                    + [values.field(.baseSlot, "ベースの枠", String.self)]
            }
        case .selectMaterial, .reviewMaterials, .advanceMaterialPage:
            mode = .enhance
            switch screen {
            case .selectMaterial: title = "強化素材を1件追加"
            case .advanceMaterialPage: title = "素材一覧のページを移動"
            default: title = "素材一覧から強化確認へ"
            }
            guard let inventory = materialInventory else {
                throw DecodingError.dataCorruptedError(forKey: .selection, in: values, debugDescription: "選択済みの素材が不明")
            }
            var projectedFields: [PanelField] = []
            if let page = inventory.page {
                projectedFields.append(PanelField(label: "素材ページ", value: String(page)))
            }
            if screen == .advanceMaterialPage, let page = plannedInventory?.page {
                projectedFields.append(PanelField(label: "移動先のページ", value: String(page)))
            }
            if values.contains(.projection) {
                let projection = try values.nestedContainer(keyedBy: PanelKey.self, forKey: .projection)
                projectedFields += try [projection.field(.level, "選択済み素材での強化予定レベル", UInt32.self),
                                       projection.field(.qp, "選択済み素材での消費見込みQP", UInt32.self)]
            }
            fields = inventory.target.fields + [
                PanelField(label: "現在のレベル / 上限", value: "\(inventory.current) / \(inventory.levelCap)"),
                PanelField(label: "選択済みの素材数", value: inventory.selected.count.formatted()),
            ] + projectedFields
        case .redirect, .ascend:
            mode = .enhance
            let current = try values.decode(PanelTarget.self, forKey: .target).fields
                + [values.field(.current, "現在のレベル", UInt32.self),
                   values.field(.levelCap, "レベル上限", UInt32.self),
                   values.field(.stage, "現在の再臨段階", UInt32.self)]
            if screen == .redirect {
                let dest = try values.decode(PanelDestination.self, forKey: .destination)
                title = dest.label + "画面へ移動"
                fields = current + [PanelField(label: "操作", value: "移動後に停止。素材・聖杯の消費なし")]
            } else {
                title = "霊基再臨を実行"
                fields = try current + [values.field(.nextCap, "再臨後のレベル上限", UInt32.self),
                                        values.field(.selectedTotal, "選択素材の総数", UInt32.self),
                                        values.field(.cost, "今回消費するQP", UInt32.self),
                                        values.field(.qp, "QP残高", UInt32.self)]
            }
        case .enhance:
            mode = .enhance
            title = "強化"
            var progress: [PanelField] = []
            if values.contains(.ceBomb) {
                let bomb = try values.nestedContainer(keyedBy: PanelKey.self, forKey: .ceBomb)
                progress = try [bomb.field(.baseRarity, "ベースの星", UInt32.self),
                                bomb.field(.duplicateId, "消費する同名礼装", String.self),
                                bomb.field(.duplicateRarity, "同名礼装の星", UInt32.self),
                                bomb.field(.duplicateLevel, "同名礼装のレベル", UInt32.self)]
            }
            if values.contains(.exp) {
                let exp = try values.nestedContainer(keyedBy: PanelKey.self, forKey: .exp)
                progress += try [exp.field(.remaining, "次のレベルまでの経験値", UInt32.self),
                                exp.field(.gain, "獲得予定の経験値", UInt32.self)]
            }
            fields = try values.decode(PanelTarget.self, forKey: .target).fields
                + [values.field(.current, "現在のレベル", UInt32.self),
                   values.field(.after, "強化後のレベル", UInt32.self),
                   values.field(.levelCap, "レベル上限", UInt32.self),
                   values.field(.selectedTotal, "選択素材の総数", UInt32.self),
                   values.field(.cost, "今回消費するQP", UInt32.self),
                   values.field(.qp, "QP残高", UInt32.self)] + progress
        }
        if let materialSelection {
            materials = [materialSelection.material]
        } else if screen == .selectMaterial {
            materials = [try values.decode(PanelMaterial.self, forKey: .material)]
        } else {
            materials = (screen == .enhance || screen == .ascend) ? try values.decode([PanelMaterial].self, forKey: .selected) : []
        }
    }
}

struct PanelSkillMenu: Decodable {
    let servant: String
    let slot: Int
    let levels: [UInt32?]
    private let lockedSkills: [Int]?
    var locked: Set<Int> { Set(lockedSkills ?? []) }

    func progress(_ plan: PanelPolicy.SkillPlan, usage: PanelUsage) -> [Int:UInt32]? {
        guard servant == plan.servant, levels.count == 3, plan.goals[slot] != nil,
              (plan.skipLockedSkills || locked.isEmpty), !locked.contains(slot),
              locked.count == (lockedSkills ?? []).count, usage.locked.isSubset(of: locked),
              locked.allSatisfy({ plan.goals[$0] != nil && usage.skillProgress[$0] == nil && usage.shortages[$0] == nil })
        else { return nil }
        var observed: [Int:UInt32] = [:]
        for index in 1...3 {
            guard let goal = plan.goals[index] else {
                if levels[index - 1] != nil { return nil }
                continue
            }
            if locked.contains(index) {
                if levels[index - 1] != nil { return nil }
                continue
            }
            guard let level = levels[index - 1], (1...10).contains(level) else { return nil }
            let skipped = usage.shortages[index] != nil
            if index <= slot {
                guard (index == slot) == (level < goal && !skipped) else { return nil }
            }
            if index == slot || level >= goal || skipped { observed[index] = level }
        }
        return observed
    }
}

struct PanelSkillShortage: Decodable, Equatable {
    let material: String
    let required, stock: UInt32

    var verified: Bool { !material.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && stock < required }
}

struct PanelSkillSkip: Decodable {
    let servant: String
    let slot: Int
    let current: UInt32
    let shortage: PanelSkillShortage
}

struct PanelSkillStep {
    let servant: String
    let slot: Int
    let current, after, cost, selectedTotal: UInt32

    func materialCosts(_ materials: [PanelMaterial]) -> [String: UInt32]? {
        var costs: [String: UInt32] = [:]
        for material in materials {
            guard !material.item.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  material.item != servant, material.quantity > 0, material.quantity <= material.stock,
                  !material.equipped, !material.protected, costs[material.item] == nil else { return nil }
            costs[material.item] = material.quantity
        }
        guard !costs.isEmpty, costs.values.reduce(UInt64(0), { $0 + UInt64($1) }) == UInt64(selectedTotal) else { return nil }
        return costs
    }
}

struct PanelUsage: Decodable, Equatable {
    private(set) var count: UInt32
    private(set) var spent: UInt32
    private(set) var resets: UInt32
    let level: UInt32?
    private var skillLevels: [Int: UInt32]?
    var skillProgress: [Int: UInt32] { skillLevels ?? [:] }
    private var skillShortages: [Int: PanelSkillShortage]?
    var shortages: [Int: PanelSkillShortage] { skillShortages ?? [:] }
    fileprivate var lockedSkills: [Int]?
    var locked: Set<Int> { Set(lockedSkills ?? []) }
    let remainingExp: UInt32?
    let stage, cap: UInt32?
    let redirected: PanelDestination?
    private(set) var materials: [String: UInt32]
    let dailyFree: Bool?
    private(set) var received: UInt32?
    private var receivedItems: [String: UInt32]?
    var giftItemCounts: [String: UInt32] { receivedItems ?? [:] }
    let staged: PanelMaterialSelection?
    let materialInventory: PanelMaterialInventory?
    private(set) var emberStage: PanelEmberStage?
    let ceBase: PanelCEBaseStage?
    let usedCeSlots: [String]?
    let selectedGift: PanelGiftRow?
    let previousGifts: [PanelGiftRow]?
    var giftRows: [PanelGiftRow] { (previousGifts ?? []) + [selectedGift].compactMap { $0 } }
    private let scrolls, summons: UInt32?

    var scrollCount: UInt32 { scrolls ?? 0 }
    var summonCount: UInt32 { summons ?? 0 }

    func matchesEmberStage(_ stage: PanelEmberStage, from before: PanelUsage) -> Bool {
        var projected = before
        projected.emberStage = stage
        return self == projected
    }

    fileprivate func debitingEmbers(_ plan: PanelEmberProjection) -> PanelUsage? {
        var projected = self
        let (spent, overflow) = spent.addingReportingOverflow(plan.cost)
        guard !overflow else { return nil }
        projected.spent = spent
        for row in plan.selected {
            let (quantity, overflow) = materials[row.item, default: 0].addingReportingOverflow(row.quantity)
            guard !overflow else { return nil }
            projected.materials[row.item] = quantity
        }
        projected.emberStage = nil
        return projected
    }

    func matchesLotteryReset(from before: PanelUsage) -> Bool {
        let (next, overflow) = before.resets.addingReportingOverflow(1)
        guard !overflow else { return false }
        var expected = before
        expected.resets = next
        return self == expected
    }

    fileprivate func afterDraw(_ draw: PanelLotteryDraw) -> Self? {
        let (count, countOverflow) = self.count.addingReportingOverflow(draw.draws)
        let (spent, spentOverflow) = self.spent.addingReportingOverflow(draw.cost)
        guard !countOverflow, !spentOverflow else { return nil }
        var usage = self
        usage.count = count
        usage.spent = spent
        return usage
    }

    func matchesSummons(from before: PanelUsage, rounds: Int) -> Bool {
        UInt64(summonCount) == UInt64(before.summonCount) + UInt64(rounds)
    }

    func matchesGift(_ rows: [PanelGiftRow], from prior: PanelUsage, selecting: Bool, mixed: Bool, steps: Int = 1) -> Bool {
        let added = steps - (selecting ? 0 : 1)
        guard (0...rows.count).contains(added), prior.giftRows == Array(rows.dropLast(added)) else { return false }
        var expected = prior
        if selecting {
            return giftRows == rows && sameCounters(as: prior)
                && staged == prior.staged && scrollCount == prior.scrollCount
        }
        guard giftRows.isEmpty,
              let amount = UInt32(exactly: rows.reduce(UInt64(0), { $0 + UInt64($1.quantity) })) else { return false }
        if let received = prior.received {
            let (updated, overflow) = received.addingReportingOverflow(amount)
            guard !overflow else { return false }
            expected.received = updated
        } else {
            let (updated, overflow) = prior.count.addingReportingOverflow(amount)
            guard !overflow else { return false }
            expected.count = updated
        }
        if mixed {
            var items = prior.giftItemCounts
            for row in rows {
                let (updated, overflow) = items[row.item, default: 0].addingReportingOverflow(row.quantity)
                guard !overflow else { return false }
                items[row.item] = updated
            }
            expected.receivedItems = items
        }
        return sameCounters(as: expected) && staged == prior.staged && scrollCount == prior.scrollCount
    }

    func matchesCEBase(_ expected: PanelCEBaseStage, from prior: PanelUsage) -> Bool {
        ceBase == expected && materialInventory == nil && staged == prior.staged
            && selectedGift == prior.selectedGift && scrollCount == prior.scrollCount && sameCounters(as: prior)
    }

    func matchesInventory(_ planned: PanelMaterialInventory, from prior: PanelUsage) -> Bool {
        materialInventory == planned && ceBase == prior.ceBase && staged == prior.staged && selectedGift == prior.selectedGift
            && scrollCount == prior.scrollCount && sameCounters(as: prior)
    }

    func matchesSelection(_ selection: PanelMaterialSelection, before: PanelUsage) -> Bool {
        staged == selection && selectedGift == before.selectedGift && scrollCount == before.scrollCount && sameCounters(as: before)
    }

    func matchesScroll(from before: PanelUsage) -> Bool {
        UInt64(scrollCount) == UInt64(before.scrollCount) + 1 && staged == before.staged
            && selectedGift == before.selectedGift && sameCounters(as: before)
    }

    func matchesSkillSelection(_ progress: [Int:UInt32], locked: Set<Int>, from prior: PanelUsage) -> Bool {
        var expected = prior
        expected.skillLevels = progress
        expected.lockedSkills = locked.isEmpty ? nil : locked.sorted()
        return self == expected
    }

    func matchesSkillSkip(_ skip: PanelSkillSkip, from prior: PanelUsage) -> Bool {
        var expected = prior
        expected.skillLevels = prior.skillProgress.merging([skip.slot: skip.current]) { _, new in new }
        expected.skillShortages = prior.shortages.merging([skip.slot: skip.shortage]) { _, new in new }
        return self == expected
    }

    func matchesSkillProjection(_ step: PanelSkillStep, costs: [String: UInt32], from prior: PanelUsage) -> Bool {
        var expected = prior
        expected.skillLevels = prior.skillProgress.merging([step.slot: step.after]) { _, new in new }
        let (spent, overflow) = prior.spent.addingReportingOverflow(step.cost)
        guard !overflow else { return false }
        expected.spent = spent
        for (item, cost) in costs {
            let (quantity, overflow) = expected.materials[item, default: 0].addingReportingOverflow(cost)
            guard !overflow else { return false }
            expected.materials[item] = quantity
        }
        return self == expected
    }

    private func sameCounters(as before: PanelUsage) -> Bool {
        count == before.count && spent == before.spent && resets == before.resets
            && level == before.level && remainingExp == before.remainingExp && stage == before.stage && cap == before.cap
            && redirected == before.redirected && materials == before.materials && dailyFree == before.dailyFree
            && received == before.received && giftItemCounts == before.giftItemCounts && skillProgress == before.skillProgress && shortages == before.shortages && locked == before.locked
            && usedCeSlots == before.usedCeSlots
    }
}

struct PanelProgress: Decodable {
    enum Stage: String, Decodable {
        case checking, opening, dispatching, verifying, confirmed, advancing

        var title: String {
            switch self {
            case .checking: return "確認画面と予算を照合中"
            case .opening: return "操作の画面を開いています"
            case .dispatching: return "決定操作の送信を確認中"
            case .verifying: return "予算を予約済み・結果を照合中"
            case .confirmed: return "結果を確認済み"
            case .advancing: return "次の画面に移動中"
            }
        }
    }

    let round, limit: Int
    let phase: Stage
    let usage: PanelUsage

    var hasReservation: Bool { phase == .verifying }
}

struct PanelLimit {
    let label: String
    let maximum: UInt32
    let used: (PanelUsage) -> UInt32
}

struct PanelPolicy: Decodable {
    enum Mode: String, Decodable { case friendPoints = "friend_points", lottery, gifts, enhance, skillUpgrade = "skill_upgrade" }

    struct SkillPlan: Equatable {
        let servant: String
        let goals: [Int: UInt32]
        let maxQP: UInt32
        let materials: [String: UInt32]
        let skipMaterialShortages: Bool
        let skipLockedSkills: Bool

        func nextSlot(_ usage: PanelUsage) -> Int? {
            goals.keys.sorted().first { !resolved($0, usage: usage) }
        }

        private func resolved(_ slot: Int, usage: PanelUsage) -> Bool {
            usage.locked.contains(slot) || usage.shortages[slot] != nil || usage.skillProgress[slot, default: 0] >= goals[slot, default: 0]
        }

        func accepts(_ usage: PanelUsage) -> Bool {
            let next = nextSlot(usage)
            return usage.level == nil && usage.stage == nil && usage.cap == nil && usage.remainingExp == nil
                && usage.redirected == nil && usage.received == nil && usage.count == 0 && usage.resets == 0
                && usage.dailyFree != true && usage.spent <= maxQP
                && usage.materials.allSatisfy { item, used in materials[item].map { used > 0 && used <= $0 } == true }
                && (skipMaterialShortages || usage.shortages.isEmpty)
                && (skipLockedSkills || usage.locked.isEmpty)
                && usage.locked.count == (usage.lockedSkills ?? []).count
                && usage.locked.allSatisfy { goals[$0] != nil && usage.skillProgress[$0] == nil && usage.shortages[$0] == nil }
                && usage.shortages.allSatisfy { slot, shortage in
                    guard let goal = goals[slot], let level = usage.skillProgress[slot] else { return false }
                    return (1..<goal).contains(level) && shortage.verified
                }
                && usage.skillProgress.allSatisfy { slot, level in
                    guard goals[slot] != nil, (1...10).contains(level) else { return false }
                    return resolved(slot, usage: usage) || slot == next
                }
        }

        func accepts(_ action: PanelConfirmation, usage: PanelUsage, reserved: Bool) -> Bool {
            if let menu = action.skillMenu {
                guard let progress = menu.progress(self, usage: usage), usage.spent < maxQP else { return false }
                return reserved ? usage.skillProgress == progress && usage.locked == menu.locked :
                    usage.skillProgress.allSatisfy { progress[$0.key] == $0.value }
            }
            if let skip = action.skillSkip {
                guard skipMaterialShortages, skip.servant == servant, let goal = goals[skip.slot],
                      (1..<goal).contains(skip.current), skip.shortage.verified, usage.spent < maxQP else { return false }
                if reserved {
                    return usage.shortages[skip.slot] == skip.shortage && usage.skillProgress[skip.slot] == skip.current
                        && goals.keys.filter { $0 < skip.slot }.allSatisfy { resolved($0, usage: usage) }
                }
                return nextSlot(usage) == skip.slot && (usage.skillProgress[skip.slot] ?? skip.current) == skip.current
            }
            guard let step = action.skillStep, step.servant == servant, let goal = goals[step.slot], step.after <= goal,
                  let costs = step.materialCosts(action.materials) else { return false }
            if reserved {
                return !usage.locked.contains(step.slot) && usage.shortages[step.slot] == nil && usage.skillProgress[step.slot] == step.after
                    && goals.keys.allSatisfy { slot in
                        if slot == step.slot { return true }
                        if slot < step.slot { return resolved(slot, usage: usage) }
                        return usage.shortages[slot] == nil
                            && (usage.skillProgress[slot].map { $0 >= goals[slot, default: 0] } ?? true)
                    }
                    && usage.spent >= step.cost
                    && costs.allSatisfy { usage.materials[$0.key, default: 0] >= $0.value }
            }
            return nextSlot(usage) == step.slot && (usage.skillProgress[step.slot] ?? step.current) == step.current
        }
    }

    struct EmberPlan: Equatable {
        let target: PanelTarget
        let maxEmbers, goal: UInt32
        let allowMinimum: Bool

        func accepts(_ choice: PanelEmberChoice) -> Bool {
            choice.valid && choice.target == target && choice.current < goal
        }

        func accepts(_ projection: PanelEmberProjection) -> Bool {
            projection.valid && projection.target == target && projection.selectedTotal <= maxEmbers
                && projection.current < goal && projection.after <= goal
        }
    }

    let emberPlan: EmberPlan?
    let mode: Mode
    let skillPlan: SkillPlan?
    let pickMaterials: Bool
    let maxPickMaterials: UInt32?
    let maxSummons: UInt32?
    let ascendTo: UInt32?
    private let ceBaseItem: String?
    let ceBaseIDs: [String]?
    private let ceBaseRarity: UInt8?
    var selectsCEBase: Bool { ceBaseItem != nil }

    struct GiftPlan: Decodable, Equatable {
        struct ItemLimit: Decodable, Equatable {
            let item: String
            let minStack: UInt32?
            let maxStack: UInt32
            let maxTotal: UInt32?

            var minimum: UInt32 { minStack ?? 1 }
        }

        let items: [ItemLimit]
        let maxTotal: UInt32
        let maxScrolls: UInt32?
        let selectGifts: Bool
        let maxGiftRows: UInt32
        var mixed: Bool { items.count > 1 }

        init(from decoder: Decoder) throws {
            try self.init(values: decoder.container(keyedBy: PanelKey.self))
        }

        fileprivate init(values: PanelValues) throws {
            maxTotal = try values.decode(UInt32.self, forKey: .maxTotal)
            maxScrolls = try values.scrollLimit()
            let rows = try values.decodeIfPresent(UInt32.self, forKey: .maxGiftRows) ?? 1
            maxGiftRows = max(1, rows)
            selectGifts = try values.decodeIfPresent(Bool.self, forKey: .selectGifts) ?? false
            if let mixed = try values.decodeIfPresent([ItemLimit].self, forKey: .items) {
                guard selectGifts, !values.contains(.item), !values.contains(.maxStack), mixed.count >= 2,
                      Set(mixed.map(\.item)).count == mixed.count,
                      (1...99).contains(maxGiftRows) else {
                    throw DecodingError.dataCorruptedError(forKey: .items, in: values, debugDescription: "複数品目の受取条件が不正")
                }
                items = mixed
            } else {
                items = [ItemLimit(item: try values.decode(String.self, forKey: .item), minStack: nil,
                                   maxStack: try values.decode(UInt32.self, forKey: .maxStack), maxTotal: nil)]
            }
            guard maxTotal > 0,
                  items.allSatisfy({ !$0.item.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                      && $0.minimum > 0 && $0.minimum <= min($0.maxStack, maxTotal, $0.maxTotal ?? maxTotal) }) else {
                throw DecodingError.dataCorruptedError(forKey: .maxTotal, in: values, debugDescription: "受取対象や上限が不正")
            }
        }

        func rule(for item: String) -> ItemLimit? { items.first { $0.item == item } }

        func permits(_ rule: ItemLimit, quantity: UInt32, available: UInt32, consumed: [String: UInt32]) -> Bool {
            let maximum = rule.maxTotal ?? maxTotal
            let used = consumed[rule.item, default: 0]
            return used <= maximum && quantity >= rule.minimum && quantity <= min(rule.maxStack, available, maximum - used)
        }

        var itemTotals: [PanelLimit] {
            items.compactMap { rule in
                rule.maxTotal.map { maximum in
                    PanelLimit(label: "受取個数 \(rule.item)", maximum: maximum, used: { $0.giftItemCounts[rule.item, default: 0] })
                }
            }
        }

        func fields(showLegacyItem: Bool) -> [PanelField] {
            let bounds = items.flatMap { rule -> [PanelField] in
                if mixed {
                    return [PanelField(label: "\(rule.item) の1行の個数", value: "\(rule.minimum)〜\(rule.maxStack)")]
                }
                let item = showLegacyItem ? [PanelField(label: "満杯時の受取対象", value: rule.item)] : []
                return item + [PanelField(label: "1行の受取上限", value: rule.maxStack.formatted())]
            }
            return bounds + [PanelField(label: "一度に受け取る行数の上限", value: maxGiftRows.formatted())]
        }
    }
    let onFull: GiftPlan?
    private let gifts: GiftPlan?
    var maxScrolls: UInt32? { (gifts ?? onFull)?.maxScrolls }
    var selectsGifts: Bool { (gifts ?? onFull)?.selectGifts == true }

    var usesMixedGifts: Bool { (gifts ?? onFull)?.mixed == true }

    func matchesGiftPolicy(_ other: PanelPolicy) -> Bool { (gifts ?? onFull) == (other.gifts ?? other.onFull) }

    private func acceptsGiftCounts(_ usage: PanelUsage) -> Bool {
        guard let plan = gifts ?? onFull, plan.mixed else { return usage.giftItemCounts.isEmpty }
        let used = mode == .gifts ? usage.count : usage.received ?? 0
        return used <= plan.maxTotal
            && usage.giftItemCounts.values.reduce(UInt64(0), { $0 + UInt64($1) }) == UInt64(used)
            && usage.giftItemCounts.allSatisfy { item, quantity in
                guard let rule = plan.rule(for: item) else { return false }
                return quantity > 0 && quantity <= (rule.maxTotal ?? plan.maxTotal)
            }
    }

    func acceptsUsage(_ usage: PanelUsage) -> Bool {
        (skillPlan?.accepts(usage) ?? (usage.skillProgress.isEmpty && usage.shortages.isEmpty && usage.locked.isEmpty))
            && (usage.staged == nil || (pickMaterials && maxPickMaterials == nil))
            && (usage.ceBase.map { acceptsCEBase($0.base, usage: usage) } ?? true)
            && (ceBaseIDs != nil
                ? Set(usage.usedCeSlots ?? []).count == (usage.usedCeSlots ?? []).count
                    && (usage.usedCeSlots ?? []).count == Int(usage.count) * 2
                : (usage.usedCeSlots ?? []).isEmpty)
            && (usage.materialInventory.map { inventory in
                return inventory.valid && maxPickMaterials != nil && (!inventory.selected.isEmpty || inventory.page != nil)
                    && inventory.selected.count <= Int(maxPickMaterials ?? 0)
                    && inventory.baseSlot == usage.ceBase?.base.slot
                    && (!selectsCEBase || (usage.ceBase?.materialsOpen == true
                        && inventory.target.isCraftEssence && inventory.target.id == usage.ceBase?.base.item))
            } ?? true)
            && usage.scrollCount <= (maxScrolls ?? 0) && acceptsGiftCounts(usage)
            && (usage.giftRows.isEmpty || (usage.selectedGift != nil && acceptsCheckbox(usage.giftRows, usage: usage)))
            && usage.summonCount <= (maxSummons ?? 0)
            && (maxSummons == nil || (usage.summonCount <= usage.count && (usage.summonCount > 0 || usage.count == 0)))
            && (mode != .lottery || usage.received != nil || usage.scrollCount == 0)
    }

    private func acceptsCEBase(_ base: PanelCEBase, usage: PanelUsage) -> Bool {
        let used = Set(usage.usedCeSlots ?? [])
        return base.valid && (ceBaseIDs?.contains(base.item) ?? (base.item == ceBaseItem))
            && base.rarity == ceBaseRarity && !used.contains(base.slot) && !used.contains(base.duplicateSlot)
    }

    func acceptsGiftPlan(_ action: PanelConfirmation, usage: PanelUsage, run: PanelRun) -> Bool {
        if action.checkboxGift != nil, run != .once {
            return !action.giftPlan.isEmpty && acceptsCheckbox(action.giftPlan, usage: usage)
        }
        return action.giftPlan.isEmpty
    }

    func acceptsPreview(_ action: PanelConfirmation, usage: PanelUsage) -> Bool {
        if let choice = action.emberChoice {
            guard let plan = emberPlan, plan.accepts(choice) else { return false }
            switch choice.mode {
            case .autoFill: return usage.emberStage == nil
            case .checkLowQP: return plan.allowMinimum && usage.emberStage == .lowQpCheck(choice)
            case .minimum: return plan.allowMinimum && usage.emberStage == .lowQp(choice)
            }
        }
        if let plan = emberPlan, action.isEnhancement {
            guard let projection = action.emberProjection else { return false }
            return plan.accepts(projection) && usage.emberStage == .selected(projection)
        }
        if usage.emberStage != nil { return false }

        if let skillPlan { return skillPlan.accepts(action, usage: usage, reserved: false) }
        if let base = action.ceBase { return acceptsCEBase(base, usage: usage) && usage.ceBase == nil }
        if action.opensCEMaterials {
            guard let stage = usage.ceBase, !stage.materialsOpen else { return false }
            return acceptsCEBase(stage.base, usage: usage) && action.matchesOpenCE(stage.base)
        }
        if selectsCEBase {
            guard let stage = usage.ceBase, stage.materialsOpen else { return false }
            guard let inventory = action.plannedInventory ?? usage.materialInventory,
                  inventory.baseSlot == stage.base.slot && inventory.selected[stage.base.slot] == nil,
                  inventory.selected.allSatisfy({ slot, material in
                      let duplicate = slot == stage.base.duplicateSlot
                      return duplicate == (material.item == stage.base.item) && material.copy?.slotId == slot
                          && (!duplicate || (material.copy?.level == stage.base.level && material.copy?.rarity == stage.base.rarity))
                          && !(usage.usedCeSlots ?? []).contains(slot)
                          && (duplicate || !(ceBaseIDs ?? []).contains(material.item))
                  }) else { return false }
            if action.isEnhancement {
                guard inventory.selected[stage.base.duplicateSlot] != nil, action.matchesInventory(inventory) else { return false }
            } else if action.plannedInventory == nil {
                return false
            } else if inventory.page != nil,
                      (!action.movesMaterialPage || inventory.returning == true),
                      inventory.selected[stage.base.duplicateSlot] == nil {
                return false
            }
        }
        if let maxSummons, usage.summonCount >= maxSummons { return false }
        if action.checkboxGift != nil {
            guard acceptsCheckbox(action.giftRows, usage: usage) else { return false }
            return usage.giftRows == (action.selectsGift ? action.previousGifts : action.giftRows)
        }
        if usage.selectedGift != nil || (selectsGifts && action.isLegacyGift) { return false }
        if action.isLotteryFull { return mode == .lottery && onFull != nil && usage.received == nil }
        if let inventory = action.materialInventory {
            guard mode == .enhance, let maximum = maxPickMaterials, let planned = action.plannedInventory,
                  planned.selected.count <= Int(maximum),
                  action.movesMaterialPage ? planned.selected.count < Int(maximum) : !planned.selected.isEmpty else { return false }
            return usage.materialInventory.map { $0 == inventory }
                ?? (inventory.selected.isEmpty && (inventory.page == nil || inventory.page == 1))
        }
        if action.materialSelection != nil { return mode == .enhance && pickMaterials && maxPickMaterials == nil && usage.staged == nil }
        if let scroll = action.giftScroll {
            return usage.scrollCount < (maxScrolls ?? 0) && acceptsScroll(scroll, usage: usage)
        }
        return acceptsMode(of: action, usage: usage)
    }

    func acceptsRelocation(_ action: PanelConfirmation, usage: PanelUsage) -> Bool {
        if let choice = action.emberChoice {
            return emberPlan?.accepts(choice) == true && usage.emberStage == .awaitingSelection(choice)
        }
        if let plan = emberPlan, action.isEnhancement {
            return action.emberProjection.map(plan.accepts) == true && usage.emberStage == nil
        }

        if let skillPlan { return skillPlan.accepts(action, usage: usage, reserved: true) }
        if let base = action.ceBase { return acceptsCEBase(base, usage: usage) && usage.ceBase == PanelCEBaseStage(base: base, materialsOpen: false) }
        if action.opensCEMaterials {
            guard let stage = usage.ceBase, stage.materialsOpen else { return false }
            return acceptsCEBase(stage.base, usage: usage) && action.matchesOpenCE(stage.base)
        }
        if action.checkboxGift != nil {
            if action.selectsGift { return usage.giftRows == action.giftRows && acceptsCheckbox(action.giftRows, usage: usage) }
            return usage.giftRows.isEmpty && acceptsCheckbox(action.giftRows, usage: usage, received: true)
        }
        if usage.selectedGift != nil || (selectsGifts && action.isLegacyGift) { return false }
        if action.isLotteryFull { return mode == .lottery && onFull != nil && usage.received == 0 && usage.scrollCount == 0 }
        if let inventory = action.plannedInventory { return mode == .enhance && maxPickMaterials != nil && usage.materialInventory == inventory }
        if let selection = action.materialSelection { return mode == .enhance && pickMaterials && usage.staged == selection }
        if let scroll = action.giftScroll {
            return usage.scrollCount > 0 && acceptsScroll(scroll, usage: usage)
        }
        return acceptsMode(of: action, usage: usage)
    }

    private func acceptsCheckbox(_ rows: [PanelGiftRow], usage: PanelUsage, received: Bool = false) -> Bool {
        guard let plan = gifts ?? onFull, plan.selectGifts, (1...99).contains(plan.maxGiftRows),
              rows.count <= plan.maxGiftRows, Set(rows.map(\.row)).count == rows.count,
              rows.allSatisfy({ row in
                  guard let rule = plan.rule(for: row.item) else { return false }
                  return row.valid && row.quantity >= rule.minimum && row.quantity <= rule.maxStack
              }),
              let used = mode == .gifts ? usage.count : usage.received, used <= plan.maxTotal,
              rows.reduce(UInt64(0), { $0 + UInt64($1.quantity) }) <= UInt64(received ? used : plan.maxTotal - used) else { return false }
        guard plan.mixed else { return true }
        return Dictionary(grouping: rows, by: \.item).allSatisfy { item, entries in
            guard let rule = plan.rule(for: item) else { return false }
            let maximum = rule.maxTotal ?? plan.maxTotal
            let spent = usage.giftItemCounts[item, default: 0]
            guard spent <= maximum else { return false }
            let quantity = entries.reduce(UInt64(0)) { $0 + UInt64($1.quantity) }
            return quantity <= UInt64(received ? spent : maximum - spent)
        }
    }

    private func acceptsScroll(_ scroll: PanelGiftScroll, usage: PanelUsage) -> Bool {
        guard let plan = gifts ?? onFull,
              let received = mode == .gifts ? usage.count : usage.received,
              received < plan.maxTotal else { return false }
        let available = min(plan.maxTotal - received, scroll.freeSlots)
        return plan.items.contains { plan.permits($0, quantity: $0.minimum, available: available, consumed: usage.giftItemCounts) }
            && scroll.rows.allSatisfy { row in
                guard let rule = plan.rule(for: row.item) else { return true }
                return !plan.permits(rule, quantity: row.quantity, available: available, consumed: usage.giftItemCounts)
            }
    }

    private func acceptsMode(of action: PanelConfirmation, usage: PanelUsage) -> Bool {
        if mode == .lottery && usage.received != nil { return onFull != nil && action.mode == .gifts }
        return action.mode == mode
    }

    let limits: [PanelLimit]
    let fields: [PanelField]

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: PanelKey.self)
        mode = try values.decode(Mode.self, forKey: .mode)
        if values.contains(.emberSelection) {
            let config = try values.nestedContainer(keyedBy: PanelKey.self, forKey: .emberSelection)
            let target = try values.decode(PanelTarget.self, forKey: .target)
            let maximum = try config.decode(UInt32.self, forKey: .maxEmbers)
            guard mode == .enhance, target.isServant, (1...20).contains(maximum),
                  try values.decodeIfPresent(Bool.self, forKey: .pickMaterials) != true,
                  !values.contains(.ceBomb) else {
                throw DecodingError.dataCorruptedError(forKey: .emberSelection, in: values, debugDescription: "種火設定が不正")
            }
            emberPlan = EmberPlan(target: target, maxEmbers: maximum,
                                  goal: try values.decode(UInt32.self, forKey: .goal),
                                  allowMinimum: try config.decodeIfPresent(Bool.self, forKey: .allowMinimum) ?? false)
        } else {
            emberPlan = nil
        }
        ascendTo = try values.decodeIfPresent(UInt32.self, forKey: .ascendTo)
        if let ascendTo {
            guard mode == .enhance, (1...4).contains(ascendTo),
                  try values.decode(PanelTarget.self, forKey: .target).isServant else {
                throw DecodingError.dataCorruptedError(forKey: .ascendTo, in: values, debugDescription: "再臨対象または上限が不正")
            }
        }
        if mode == .skillUpgrade {
            let servant = try values.decode(String.self, forKey: .servant)
            let goals = try values.decode([Int: UInt32].self, forKey: .skillGoals)
            let qp = try values.decode(UInt32.self, forKey: .maxQp)
            let materials = try values.decode([String: UInt32].self, forKey: .materials)
            guard !servant.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !goals.isEmpty,
                  goals.allSatisfy({ (1...3).contains($0.key) && (2...10).contains($0.value) }),
                  qp > 0, !materials.isEmpty, materials.allSatisfy({ !$0.key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && $0.value > 0 }),
                  ![.ceBomb, .pickMaterials, .maxPickMaterials, .goal, .target, .redirect, .ascendTo].contains(where: values.contains) else {
                throw DecodingError.dataCorruptedError(forKey: .skillGoals, in: values, debugDescription: "スキル目標または共有予算が不正")
            }
            let skipShortages = try values.decodeIfPresent(Bool.self, forKey: .skipMaterialShortages) ?? false
            let skipLocked = try values.decodeIfPresent(Bool.self, forKey: .skipLockedSkills) ?? false
            skillPlan = SkillPlan(servant: servant, goals: goals, maxQP: qp, materials: materials,
                                  skipMaterialShortages: skipShortages, skipLockedSkills: skipLocked)
        } else {
            guard !values.contains(.skillGoals), !values.contains(.servant), !values.contains(.skipMaterialShortages),
                  !values.contains(.skipLockedSkills) else {
                throw DecodingError.dataCorruptedError(forKey: .skillGoals, in: values, debugDescription: "スキル目標はスキル強化に指定できます")
            }
            skillPlan = nil
        }
        let maxSummons = try values.decodeIfPresent(UInt32.self, forKey: .maxSummons)
        guard mode == .friendPoints || maxSummons == nil else {
            throw DecodingError.dataCorruptedError(forKey: .maxSummons, in: values, debugDescription: "召喚操作の上限を設定できるのはフレンドポイント召喚です")
        }
        self.maxSummons = maxSummons
        if values.contains(.ceBomb) {
            let bomb = try values.nestedContainer(keyedBy: PanelKey.self, forKey: .ceBomb)
            let ids = try bomb.decodeIfPresent([String].self, forKey: .baseIds)
            if try bomb.decodeIfPresent(Bool.self, forKey: .selectBase) == true {
                let target = try values.decode(PanelTarget.self, forKey: .target)
                let rarity = try bomb.decode(UInt8.self, forKey: .rarity)
                guard mode == .enhance, target.isCraftEssence, (1...2).contains(rarity) else {
                    throw DecodingError.dataCorruptedError(forKey: .ceBomb, in: values, debugDescription: "ベース礼装の設定が不正")
                }
                if let ids {
                    let budgets = try values.decode([String: UInt32].self, forKey: .materials)
                    guard ids.first == target.id, (1...20).contains(ids.count), Set(ids).count == ids.count,
                          ids.allSatisfy({ !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && (budgets[$0] ?? 0) > 0 }) else {
                        throw DecodingError.dataCorruptedError(forKey: .baseIds, in: bomb, debugDescription: "ベース礼装の許可一覧が不正")
                    }
                }
                ceBaseIDs = ids
                ceBaseItem = target.id
                ceBaseRarity = rarity
            } else {
                guard ids == nil else {
                    throw DecodingError.dataCorruptedError(forKey: .baseIds, in: bomb, debugDescription: "ベース礼装の自動選択が必要です")
                }
                ceBaseIDs = nil
                ceBaseItem = nil
                ceBaseRarity = nil
            }
        } else {
            ceBaseIDs = nil
            ceBaseItem = nil
            ceBaseRarity = nil
        }
        pickMaterials = try values.decodeIfPresent(Bool.self, forKey: .pickMaterials) ?? false
        maxPickMaterials = try values.decodeIfPresent(UInt32.self, forKey: .maxPickMaterials)
        let validMaterialLimit: Bool
        if let maximum = maxPickMaterials {
            validMaterialLimit = pickMaterials && (2...20).contains(maximum)
        } else {
            validMaterialLimit = ceBaseItem == nil
        }
        guard validMaterialLimit else {
            throw DecodingError.dataCorruptedError(forKey: .maxPickMaterials, in: values, debugDescription: "複数素材の選択上限が不正")
        }
        guard mode == .enhance || !pickMaterials else {
            throw DecodingError.dataCorruptedError(forKey: .pickMaterials, in: values, debugDescription: "素材選択を許可できるのは強化です")
        }
        onFull = mode == .lottery ? try values.decodeIfPresent(GiftPlan.self, forKey: .onFull) : nil
        let gifts = mode == .gifts ? try GiftPlan(values: values) : nil
        self.gifts = gifts
        let scrolling = (gifts ?? onFull)?.maxScrolls.map { maximum in
            [PanelLimit(label: "プレゼント一覧のスクロール回数", maximum: maximum, used: { $0.scrollCount })]
        } ?? []

        func limit(_ key: PanelKey, _ label: String, _ usage: KeyPath<PanelUsage, UInt32>) throws -> PanelLimit {
            PanelLimit(label: label, maximum: try values.decode(UInt32.self, forKey: key), used: { $0[keyPath: usage] })
        }

        switch mode {
        case .friendPoints:
            var budget = try [limit(.maxDraws, "召喚枚数（無料枠を含む）", \.count),
                              limit(.maxPoints, "フレンドポイント", \.spent)]
            if let maxSummons {
                budget.append(PanelLimit(label: "召喚操作の回数（無料枠を含む）", maximum: maxSummons, used: { $0.summonCount }))
            }
            let allowsFree = try values.decodeIfPresent(Bool.self, forKey: .allowDailyFree) ?? false
            budget.append(PanelLimit(label: "無料召喚の利用回数", maximum: allowsFree ? 1 : 0,
                                     used: { $0.dailyFree == true ? 1 : 0 }))
            limits = budget
            fields = []
        case .lottery:
            let rule = try values.decodeIfPresent(String.self, forKey: .resetWhen) ?? "empty"
            let condition: String
            switch rule {
            case "empty": condition = "空箱のみ"
            case "prize_claimed": condition = "当たり取得後（残り景品を放棄）"
            case "never": condition = "切替なし"
            default: throw DecodingError.dataCorruptedError(forKey: .resetWhen, in: values, debugDescription: "箱切替条件が不正")
            }
            let boxes = try values.decode(UInt32.self, forKey: .maxBoxes)
            let giftLimits = onFull.map { plan in
                [PanelLimit(label: "満杯後の受取個数", maximum: plan.maxTotal, used: { $0.received ?? 0 })] + plan.itemTotals
            } ?? []
            let giftFields = onFull?.fields(showLegacyItem: true) ?? []
            limits = try [limit(.maxDraws, "抽選回数", \.count),
                          limit(.maxCurrency, "イベント通貨", \.spent),
                          PanelLimit(label: "箱切替の回数", maximum: rule != "never" && boxes > 0 ? boxes - 1 : 0, used: { $0.resets })] + giftLimits + scrolling
            fields = try [values.field(.firstBox, "開始時の箱番号", UInt32.self),
                          values.field(.maxBoxes, "対象にする箱の上限", UInt32.self),
                          PanelField(label: "箱切替条件", value: condition)] + giftFields
        case .gifts:
            limits = try [limit(.maxTotal, "受取個数", \.count)] + (gifts?.itemTotals ?? []) + scrolling
            fields = gifts?.fields(showLegacyItem: false) ?? []
        case .enhance, .skillUpgrade:
            let materialLimits = try values.decode([String: UInt32].self, forKey: .materials)
            var bases: [PanelLimit] = []
            var bombFields: [PanelField] = []
            if values.contains(.ceBomb) {
                let bomb = try values.nestedContainer(keyedBy: PanelKey.self, forKey: .ceBomb)
                let count = try bomb.decode(UInt32.self, forKey: .maxBases)
                bases = [PanelLimit(label: "経験値礼装の作成数", maximum: count, used: { $0.count })]
                bombFields = try [bomb.field(.rarity, "作成する礼装の星", UInt32.self)]
            }
            if let destination = try values.decodeIfPresent(PanelDestination.self, forKey: .redirect) {
                bombFields.append(PanelField(label: "上限時の移動先", value: destination.label))
            }
            if values.contains(.ascendTo) {
                bombFields.append(try values.field(.ascendTo, "素材消費を許可する再臨段階の上限", UInt32.self))
            }
            limits = try bases + [limit(.maxQp, "QP", \.spent)] + materialLimits.sorted { $0.key < $1.key }.map { item, maximum in
                PanelLimit(label: "素材 \(item)", maximum: maximum, used: { $0.materials[item, default: 0] })
            }
            if let maximum = maxPickMaterials {
                bombFields.append(PanelField(label: "1回の強化で選択できる素材数", value: maximum.formatted()))
            } else if pickMaterials {
                bombFields.append(PanelField(label: "素材の自動選択", value: "許可"))
            }
            if let skillPlan {
                fields = [PanelField(label: "サーヴァント", value: skillPlan.servant)]
                    + (skillPlan.skipMaterialShortages ? [PanelField(label: "素材不足の枠", value: "承認後に見送る")] : [])
                    + (skillPlan.skipLockedSkills ? [PanelField(label: "未解放の枠", value: "表示を照合して見送る")] : [])
            } else {
                fields = try bombFields + [values.field(.goal, "目標レベル", UInt32.self)]
            }
        }
    }
}

struct PanelSummary {
    let job: String
    let policy: PanelPolicy
    let usage: PanelUsage
    var ceBaseListUnverified = false
    var ascensionReturnUnverified = false
}

enum PanelRun: Equatable {
    static let batchLimits = 2...100

    case once
    case batch(Int)

    var batchLimit: Int? {
        if case .batch(let limit) = self { return limit }
        return nil
    }

    var previewArguments: [String] {
        guard let batchLimit else { return [] }
        return ["--batch-limit", String(batchLimit)]
    }

    func executionArguments(token: String) -> [String] {
        previewArguments + [self == .once ? "--approve-once" : "--approve-batch", token]
    }

    func confirmedCount(_ completed: Int?) -> Int? {
        switch self {
        case .once:
            return completed == nil || completed == 1 ? 1 : nil
        case .batch(let limit):
            guard let completed, (1...limit).contains(completed) else { return nil }
            return completed
        }
    }
}

struct PanelOffer {
    let summary: PanelSummary
    let confirmation: PanelConfirmation
    let projected: PanelUsage
    let run: PanelRun
    let token: String
    let opensDialog: Bool
    var giftReview: PanelGiftReview? = nil

    var selectsMaterialOnly: Bool { run == .once && confirmation.selectsMaterial }
    var scrollsOnly: Bool { run == .once && confirmation.isGiftScroll }
    var selectsGiftOnly: Bool { run == .once && confirmation.selectsGift }

    func matchesSkillOutcome(_ result: PanelSummary, rounds: Int) -> Bool {
        guard result.usage.shortages == projected.shortages, result.usage.locked == projected.locked else { return false }
        if confirmation.skillSkip != nil {
            return rounds == 1 && result.usage == projected && result.policy.skillPlan == summary.policy.skillPlan
        }
        if let menu = confirmation.skillMenu {
            guard let plan = summary.policy.skillPlan, result.policy.skillPlan == plan, rounds >= 1,
                  let initial = projected.skillProgress[menu.slot], let goal = plan.goals[menu.slot],
                  let after = result.usage.skillProgress[menu.slot], after <= goal,
                  UInt64(after) == UInt64(initial) + UInt64(rounds - 1) else { return false }
            if rounds == 1 { return result.usage == projected }
            return result.usage.skillProgress.filter { $0.key != menu.slot } == projected.skillProgress.filter { $0.key != menu.slot }
                && result.usage.spent > projected.spent
                && projected.materials.allSatisfy { result.usage.materials[$0.key, default: 0] >= $0.value }
        }
        guard let plan = summary.policy.skillPlan, result.policy.skillPlan == plan, let step = confirmation.skillStep,
              let level = result.usage.skillProgress[step.slot], let goal = plan.goals[step.slot],
              level <= goal && UInt64(level) == UInt64(step.current) + UInt64(rounds) else { return false }
        if rounds == 1 { return result.usage == projected }
        return result.usage.skillProgress.filter { $0.key != step.slot } == projected.skillProgress.filter { $0.key != step.slot }
            && result.usage.spent > projected.spent
            && projected.materials.allSatisfy { result.usage.materials[$0.key, default: 0] >= $0.value }
    }
}

struct PanelWindowGeometry: Decodable, Equatable {
    let window: UInt32
    let origin: [Int32]
    let pointsSize, pixels, rect: [UInt32]

    private enum CodingKeys: String, CodingKey { case window, origin, pointsSize, pixels, rect }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        window = try values.decode(UInt32.self, forKey: .window)
        origin = try values.decode([Int32].self, forKey: .origin)
        pointsSize = try values.decode([UInt32].self, forKey: .pointsSize)
        pixels = try values.decode([UInt32].self, forKey: .pixels)
        rect = try values.decode([UInt32].self, forKey: .rect)
        guard window > 0, origin.count == 2, pointsSize.count == 2, pixels.count == 2, rect.count == 4,
              pointsSize[0] > pointsSize[1], pointsSize[1] > 0, pixels[0] > pixels[1], pixels[1] > 0,
              rect[2] > 0, rect[3] > 0,
              UInt64(rect[0]) + UInt64(rect[2]) <= UInt64(pixels[0]),
              UInt64(rect[1]) + UInt64(rect[3]) <= UInt64(pixels[1]) else {
            throw DecodingError.dataCorruptedError(forKey: .window, in: values, debugDescription: "ウィンドウ情報が不正")
        }
    }
}

struct PanelRelocation: Decodable {
    let token: String
    let previous, current: PanelWindowGeometry
    let action: PanelConfirmation
}

struct PanelPending: Decodable {
    let receipt: String
    let action: PanelConfirmation
}

enum PanelResponse: Decodable {
    case offer(PanelOffer)
    case settled(PanelSummary, UInt64)
    case reconciled(PanelSummary)
    case reviewBlocked(PanelSummary)
    case relocation(PanelSummary, PanelRelocation)
    case pending(PanelSummary, PanelPending)
    case closedByHand(PanelSummary)
    case sent(PanelSummary, completed: Int?)

    private enum CodingKeys: String, CodingKey {
        case opensDialog, settledCount, job, policy, usage, confirmation, projected, approveOnce, approveBatch, batchLimit, sent, confirmed, completed
        case giftReview
        case relocation, reviewBlocked, ceBaseListUnverified, ascensionReturnUnverified
        case pending, closedByHand
    }

    private static func validToken(_ token: String) -> Bool {
        token.utf8.count == 64
            && token.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }

    init(from decoder: Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        let job = try values.decode(String.self, forKey: .job)
        let policy = try values.decode(PanelPolicy.self, forKey: .policy)
        let usage = try values.decode(PanelUsage.self, forKey: .usage)
        guard policy.acceptsUsage(usage) else {
            throw DecodingError.dataCorruptedError(forKey: .usage, in: values, debugDescription: "利用状況と設定が不一致")
        }
        let sent = try values.decode(Bool.self, forKey: .sent)
        let unverifiedReturn = try values.decodeIfPresent(Bool.self, forKey: .ceBaseListUnverified) ?? false
        let confirmed = try values.decodeIfPresent(Bool.self, forKey: .confirmed)
        guard !unverifiedReturn || (sent && confirmed == true
                                    && policy.ceBaseIDs != nil && values.contains(.completed) && usage.ceBase == nil) else {
            throw DecodingError.dataCorruptedError(forKey: .ceBaseListUnverified, in: values, debugDescription: "礼装一覧への復帰情報が不正")
        }
        let unverifiedAscension = try values.decodeIfPresent(Bool.self, forKey: .ascensionReturnUnverified) ?? false
        if unverifiedAscension {
            guard sent, confirmed == true, values.contains(.completed), !unverifiedReturn,
                  let limit = policy.ascendTo, let stage = usage.stage, (1...limit).contains(stage),
                  let level = usage.level, let cap = usage.cap, level > 0, level < cap else {
                throw DecodingError.dataCorruptedError(forKey: .ascensionReturnUnverified, in: values, debugDescription: "再臨後の復帰情報が不正")
            }
        }
        let summary = PanelSummary(job: job, policy: policy, usage: usage, ceBaseListUnverified: unverifiedReturn,
                                   ascensionReturnUnverified: unverifiedAscension)
        if values.contains(.pending) || values.contains(.closedByHand) {
            let expected: Set<CodingKeys> = values.contains(.pending)
                ? [.job, .policy, .usage, .sent, .pending] : [.job, .policy, .usage, .sent, .confirmed, .closedByHand]
            guard !sent, Set(values.allKeys) == expected else {
                throw DecodingError.dataCorruptedError(forKey: .sent, in: values, debugDescription: "未確定の記録の応答が不正")
            }
            if values.contains(.pending) {
                let pending = try values.decode(PanelPending.self, forKey: .pending)
                guard Self.validToken(pending.receipt) else {
                    throw DecodingError.dataCorruptedError(forKey: .pending, in: values, debugDescription: "記録IDが不正")
                }
                self = .pending(summary, pending)
            } else {
                guard confirmed == true, try values.decode(Bool.self, forKey: .closedByHand) else {
                    throw DecodingError.dataCorruptedError(forKey: .closedByHand, in: values, debugDescription: "記録を閉じた応答が不正")
                }
                self = .closedByHand(summary)
            }
            return
        }
        if values.contains(.reviewBlocked) {
            let incompatible: [CodingKeys] = [.settledCount, .relocation, .completed, .approveOnce,
                                              .approveBatch, .batchLimit, .confirmation, .projected, .opensDialog]
            guard !sent, try values.decode(Bool.self, forKey: .confirmed),
                  try values.decode(Bool.self, forKey: .reviewBlocked), !incompatible.contains(where: values.contains),
                  policy.mode == .enhance, usage.materialInventory != nil else {
                throw DecodingError.dataCorruptedError(forKey: .reviewBlocked, in: values, debugDescription: "素材確認の結果と実行情報が混在")
            }
            self = .reviewBlocked(summary)
            return
        }
        if values.contains(.relocation) {
            let incompatible: [CodingKeys] = [.settledCount, .confirmed, .completed, .approveOnce, .approveBatch,
                                              .batchLimit, .confirmation, .projected, .opensDialog]
            guard !sent, !incompatible.contains(where: values.contains) else {
                throw DecodingError.dataCorruptedError(forKey: .relocation, in: values, debugDescription: "変更後の照合に結果や実行情報が混在")
            }
            let review = try values.decode(PanelRelocation.self, forKey: .relocation)
            guard Self.validToken(review.token), review.previous != review.current, policy.acceptsRelocation(review.action, usage: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .relocation, in: values, debugDescription: "変更後の照合条件が不正")
            }
            self = .relocation(summary, review)
            return
        }
        if values.contains(.settledCount) {
            guard !sent, !values.contains(.confirmed), !values.contains(.completed), !values.contains(.approveOnce),
                  !values.contains(.approveBatch), !values.contains(.batchLimit), !values.contains(.confirmation),
                  !values.contains(.projected) else {
                throw DecodingError.dataCorruptedError(forKey: .settledCount, in: values, debugDescription: "台帳照会に実行情報が混在")
            }
            self = .settled(summary, try values.decode(UInt64.self, forKey: .settledCount))
            return
        }
        if confirmed == true {
            guard !values.contains(.approveOnce), !values.contains(.approveBatch), !values.contains(.batchLimit),
                  !values.contains(.confirmation), !values.contains(.projected), sent || !values.contains(.completed) else {
                throw DecodingError.dataCorruptedError(forKey: .confirmed, in: values, debugDescription: "結果と承認用データが混在")
            }
            if sent {
                let count = values.contains(.completed) ? try values.decode(Int.self, forKey: .completed) : nil
                self = .sent(summary, completed: count)
            } else {
                self = .reconciled(summary)
            }
            return
        }

        let run: PanelRun
        let tokenKey: CodingKeys
        switch (values.contains(.approveOnce), values.contains(.approveBatch), values.contains(.batchLimit)) {
        case (true, false, false):
            run = .once
            tokenKey = .approveOnce
        case (false, true, true):
            let limit = try values.decode(Int.self, forKey: .batchLimit)
            guard PanelRun.batchLimits.contains(limit) else {
                throw DecodingError.dataCorruptedError(forKey: .batchLimit, in: values, debugDescription: "実行上限が不正")
            }
            run = .batch(limit)
            tokenKey = .approveBatch
        default:
            throw DecodingError.dataCorruptedError(forKey: .approveOnce, in: values, debugDescription: "承認方法が不正")
        }
        let confirmation = try values.decode(PanelConfirmation.self, forKey: .confirmation)
        let token = try values.decode(String.self, forKey: tokenKey)
        guard !sent, !values.contains(.completed), policy.acceptsPreview(confirmation, usage: usage), policy.acceptsGiftPlan(confirmation, usage: usage, run: run), Self.validToken(token) else {
            throw DecodingError.dataCorruptedError(forKey: tokenKey, in: values, debugDescription: "承認用データが不正")
        }
        let projected = try values.decode(PanelUsage.self, forKey: .projected)
        let opensDialog = try values.decodeIfPresent(Bool.self, forKey: .opensDialog) ?? false
        guard policy.acceptsUsage(projected) else {
            throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "操作後の見込みと設定が不一致")
        }
        if let choice = confirmation.emberChoice {
            guard !opensDialog, projected.matchesEmberStage(.awaitingSelection(choice), from: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "種火選択で予算が変化")
            }
        } else if policy.emberPlan != nil, confirmation.isEnhancement {
            guard let projection = confirmation.emberProjection, let debits = usage.debitingEmbers(projection),
                  projected.spent == debits.spent, projected.materials == debits.materials, projected.emberStage == nil,
                  projected.level == projection.after else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "種火強化の見込みが不一致")
            }
        }
        if confirmation.resetsLottery {
            guard let draw = confirmation.nextLotteryDraw, draw.fitsStockAndBalance,
                  projected.matchesLotteryReset(from: usage),
                  let afterDraw = projected.afterDraw(draw),
                  policy.limits.allSatisfy({ $0.used(afterDraw) <= $0.maximum }) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values,
                                                       debugDescription: "箱切替後の通貨・空き枠または予算が不一致")
            }
        }
        if let menu = confirmation.skillMenu {
            guard let plan = policy.skillPlan, let progress = menu.progress(plan, usage: usage), !opensDialog,
                  projected.matchesSkillSelection(progress, locked: menu.locked, from: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "スキル選択時に予算またはレベルが変化しました")
            }
        } else if let skip = confirmation.skillSkip {
            guard !opensDialog, projected.matchesSkillSkip(skip, from: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "素材不足で見送る枠または操作後の予算が不一致")
            }
        } else if policy.skillPlan != nil {
            guard let step = confirmation.skillStep, let costs = step.materialCosts(confirmation.materials),
                  projected.matchesSkillProjection(step, costs: costs, from: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "スキル強化の見込みが不一致")
            }
        }
        if policy.maxSummons != nil, !projected.matchesSummons(from: usage, rounds: 1) {
            throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "召喚操作の見込み回数が不一致")
        }
        if confirmation.checkboxGift != nil {
            guard !opensDialog, projected.matchesGift(confirmation.giftRows, from: usage, selecting: confirmation.selectsGift, mixed: policy.usesMixedGifts) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "プレゼントの操作後の見込みが不一致")
            }
        } else if projected.giftRows != usage.giftRows || projected.giftItemCounts != usage.giftItemCounts {
            throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "選択済みの受取行が不一致")
        }
        if confirmation.isGiftScroll {
            guard !opensDialog, projected.matchesScroll(from: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "スクロール後の見込みが不一致")
            }
        } else if projected.scrollCount != usage.scrollCount {
            throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "操作とスクロール回数が不一致")
        }
        if let base = confirmation.ceBase {
            guard !opensDialog, projected.matchesCEBase(PanelCEBaseStage(base: base, materialsOpen: false), from: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "ベース礼装の選択後の見込みが不一致")
            }
        } else if confirmation.opensCEMaterials {
            guard let base = usage.ceBase?.base, !opensDialog,
                  projected.matchesCEBase(PanelCEBaseStage(base: base, materialsOpen: true), from: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "素材一覧への移動後の見込みが不一致")
            }
        } else if projected.ceBase != (confirmation.isEnhancement ? nil : usage.ceBase) {
            throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "ベース礼装と操作が不一致")
        }
        if let planned = confirmation.plannedInventory {
            guard !opensDialog, projected.matchesInventory(planned, from: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "複数素材の選択後の見込みが不一致")
            }
        } else {
            guard projected.materialInventory == nil else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "操作と素材一覧が不一致")
            }
        }
        if let selection = confirmation.materialSelection {
            guard !opensDialog, projected.matchesSelection(selection, before: usage) else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "素材選択の見込みが不一致")
            }
        } else {
            guard projected.staged == nil else {
                throw DecodingError.dataCorruptedError(forKey: .projected, in: values, debugDescription: "素材選択と操作が不一致")
            }
            if confirmation.isEnhancement && policy.pickMaterials {
                let agrees = if policy.maxPickMaterials != nil {
                    usage.materialInventory.map(confirmation.matchesInventory) == true
                } else if let staged = usage.staged {
                    confirmation.materials == [staged.material]
                } else {
                    false
                }
                guard agrees else {
                    throw DecodingError.dataCorruptedError(forKey: .confirmation, in: values, debugDescription: "選択した素材と強化の素材が不一致")
                }
            }
        }
        let review = try values.decodeIfPresent(PanelGiftReview.self, forKey: .giftReview)
        if let review {
            guard confirmation.mode == .gifts,
                  review.agrees(with: confirmation.giftPlan, freeSlots: confirmation.giftCapacity) else {
                throw DecodingError.dataCorruptedError(forKey: .giftReview, in: values, debugDescription: "受取の内訳と受取予定が不一致")
            }
        }
        self = .offer(PanelOffer(summary: summary, confirmation: confirmation, projected: projected,
                                 run: run, token: token, opensDialog: opensDialog, giftReview: review))
    }
}
