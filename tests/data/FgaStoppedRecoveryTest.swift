import Foundation

@main
struct FgaStoppedRecoveryTest {
    static func main() throws {
        let decoder = JSONDecoder()
        let pending = try decoder.decode(UnresolvedRun.self, from:
            Data(#"{"fruit":"bronze","support":false,"battle":false,"loot":false,"spell":false,"revision":14}"#.utf8))
        precondition(pending.needsInput && pending.canSettleStockAndResume)
        precondition(pending.arguments(run: "one", stock: nil, departed: nil, victory: nil, close: false) == nil)
        precondition(pending.arguments(run: "one", stock: 278, departed: nil, victory: nil, close: false)
                     == ["settle", "one", "--revision", "14", "--stock", "278"])
        let uncertainBattle = try decoder.decode(UnresolvedRun.self, from:
            Data(#"{"support":false,"battle":true,"loot":false,"spell":false,"revision":15}"#.utf8))
        precondition(uncertainBattle.needsInput && !uncertainBattle.canSettleStockAndResume)
        precondition(uncertainBattle.arguments(run: "one", stock: nil, departed: nil, victory: nil, close: true) == nil)
        print("Stopped recovery form: explicit stock, pinned revision, no automatic win or close")
    }
}
