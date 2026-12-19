import Foundation

struct Budget: Decodable, Identifiable {
    let kind: String
    let left, limit: Int
    var id: String { kind }
    var isQuartz: Bool { kind == "quartz" }
    var label: String {
        switch kind {
        case "bronze": return "赤銅"
        case "blue": return "青銅"
        case "silver": return "白銀"
        case "gold": return "黄金"
        case "quartz": return "聖晶石"
        default: return kind
        }
    }
}

/// Open questions of a stopped run. The answers come from the game, not the mirror.
struct UnresolvedRun: Decodable, Equatable {
    let fruit: String?
    let support, battle, loot, spell: Bool
    let revision: Int64

    var needsInput: Bool { fruit != nil || support || battle }
    var canSettleStockAndResume: Bool { fruit != nil && !support && !battle && !loot && !spell }

    var closingNote: String {
        (loot ? "\n戦利品の集計が途中です。終了すると、この出撃の戦利品は集計に含めません。" : "")
            + (spell ? "\n令呪を予約した実行は、勝敗を記録すると終了します。" : "")
    }

    var fruitLabel: String? {
        fruit.map { $0 == "bronze" ? "銅リンゴ" : Budget(kind: $0, left: 0, limit: 0).label }
    }

    /// Nil until every open question has an answer.
    func arguments(run: String, stock: UInt32?, departed: Bool?, victory: Bool?, close: Bool) -> [String]? {
        guard !run.isEmpty, (fruit != nil) == (stock != nil), support == (departed != nil),
              (battle || departed == true) == (victory != nil),
              close || !(loot || spell), fruit != nil || support || battle || close else { return nil }
        var arguments = ["settle", run, "--revision", String(revision)]
        if let stock { arguments += ["--stock", String(stock)] }
        if let departed { arguments += ["--departed", String(departed)] }
        if let victory { arguments += ["--victory", String(victory)] }
        if close { arguments.append("--close") }
        return arguments
    }
}

struct Preflight: Decodable {
    enum StartRoute: String, Decodable {
        case support
        case questMenuOrSupport = "quest_menu_or_support"
        case initialRefill = "initial_refill"
    }

    let spellTarget: Int?
    let quest, digest: String
    let targetWins: UInt64?
    let budgets: [Budget]
    let startRoute: StartRoute
    let previousRuns: Int?

    var historyNote: String {
        guard let previousRuns, previousRuns > 0 else { return "" }
        return "この設定は\(previousRuns)回実行済みです。勝利数とAP回復の予算は0から数え直します。"
    }

    static func read(_ data: Data) throws -> Self {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let response = try decoder.decode(Self.self, from: data)
        guard response.startRoute != .initialRefill || response.budgets.contains(where: { $0.limit > 0 }) else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [
                NSLocalizedDescriptionKey: "初回のAP回復予算を確認できません。"
            ])
        }
        return response
    }

    var startDirections: String {
        switch startRoute {
        case .support:
            return "同じクエストのサポート選択画面を開いてから開始してください。"
        case .questMenuOrSupport:
            return "登録したクエスト一覧、または同じクエストのサポート選択画面から開始できます。初回のAP不足では停止します。"
        case .initialRefill:
            let directions = "初回のAP回復を使う場合は、登録したクエスト一覧から開始してください。サポート選択と編成確認の前に、設定した回復予算を使う場合があります。"
            return directions + (budgets.contains { $0.isQuartz && $0.limit > 0 } ? "聖晶石は1個ごとに操作の承認が必要です。" : "")
        }
    }
}
