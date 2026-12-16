import Foundation

@main
enum MonitorStartTest {
    static func main() throws {
        let base: [String: Any] = [
            "quest": "試験クエスト",
            "digest": String(repeating: "a", count: 64),
            "target_wins": 3,
            "budgets": [["kind": "gold", "left": 2, "limit": 2]]
        ]
        func read(_ fields: [String: Any]) throws -> Preflight {
            try Preflight.read(JSONSerialization.data(withJSONObject: fields))
        }
        func fields(_ route: Any, _ extra: [String: Any] = [:]) -> [String: Any] {
            base.merging(extra) { _, new in new }.merging(["start_route": route]) { _, new in new }
        }

        let support = try read(fields("support"))
        precondition(support.startDirections.contains("サポート選択画面"))
        precondition(!support.startDirections.contains("クエスト一覧"))
        let menu = try read(fields("quest_menu_or_support"))
        precondition(menu.startDirections.contains("クエスト一覧") && menu.startDirections.contains("初回のAP不足では停止"))
        let refill = try read(fields("initial_refill"))
        precondition(refill.startDirections.contains("クエスト一覧"))
        precondition(refill.startDirections.contains("サポート選択と編成確認の前") && refill.startDirections.contains("設定した回復予算"))
        precondition(refill.budgets.first?.limit == 2)
        precondition(!refill.startDirections.contains("聖晶石"))
        let quartz = try read(fields("initial_refill", ["budgets": [["kind": "quartz", "limit": 1, "left": 1]]]))
        precondition(quartz.startDirections.contains("聖晶石は1個ごと"))
        precondition(quartz.budgets.first?.label == "聖晶石")
        precondition(support.historyNote.isEmpty)
        let again = try read(fields("support", ["previous_runs": 2]))
        precondition(again.historyNote.contains("2回実行済み") && again.historyNote.contains("0から数え直し"))

        for invalid in [base, fields(NSNull()), fields("unchecked"), fields(true), fields("initial_refill", ["budgets": []])] {
            do {
                _ = try read(invalid)
                fatalError("Invalid preflight could confirm a start")
            } catch {}
        }
        print("開始画面3種類と初回AP回復の消費案内。不明な開始条件を拒否")
    }
}
