import Foundation

struct Budget: Decodable, Identifiable {
    let kind: String
    let left, limit: Int
    var id: String { kind }
    var label: String {
        switch kind {
        case "bronze": return "赤銅"
        case "blue": return "青銅"
        case "silver": return "白銀"
        case "gold": return "黄金"
        default: return kind
        }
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
            return "初回のAP回復を使う場合は、登録したクエスト一覧から開始してください。サポート選択と編成確認の前に、回復予算内でりんごを消費する場合があります。"
        }
    }
}
