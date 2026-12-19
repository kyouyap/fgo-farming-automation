import Foundation

struct Budget: Decodable, Identifiable {
    let kind: String
    let left, limit: Int
    let confirmed, reserved: Int?
    init(kind: String, left: Int, limit: Int, confirmed: Int? = nil, reserved: Int? = nil) {
        self.kind = kind
        self.left = left
        self.limit = limit
        self.confirmed = confirmed
        self.reserved = reserved
    }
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

enum RecoveryGuidance {
    static func next(_ kind: String) -> String {
        switch kind {
        case "permission_missing": return "macOSの権限状態を確認してください。この画面の表示・履歴照合・予算追加には権限変更は不要です。"
        case "mirror_disconnected": return "iPhoneミラーリングを表示し、同じクエストの画面に戻してください。再接続しただけで再開しません。"
        case "battle_unconfirmed": return "同じ出撃の勝敗を確認してください。不明なら戦闘を抜けたことを確認して、勝敗不明として閉じられます。"
        case "support_unconfirmed": return "サポート選択が出撃につながったか確認してください。画面だけで勝敗は確定しません。"
        case "refill_unconfirmed": return "直前の消費が未確定です。在庫を照合してください。照合は回復または予算追加ではありません。"
        case "budget_exhausted": return "同じ実行にリンゴ予算を追加できます。自然回復を待つ場合は画面を閉じてください。"
        case "budget_extended": return "追加予算は保存済みです。まだ回復・出撃はしていません。表示している開始位置を選んでください。"
        case "refill_disabled": return "回復は未設定です。自然回復を待つか、実行を終了して新規開始の設定を見直してください。"
        case "batch_too_small": return "1回に使える上限ではAPが足りません。自然回復を待つか、次回の設定を見直してください。"
        case "refill_cause_unknown": return "所持数・残り予算・必要数のどれが原因か確認できません。実画面を確認してください。"
        case "stock_insufficient": return "必要な個数を用意できません。現在の所持数と残り予算を確認してください。"
        case "settings_mismatch": return "実行開始時の設定・手本と一致しません。勝利や消費の履歴はそのままです。"
        case "screen_mismatch": return "下の再開位置に合う画面に戻してください。不明なターンからは操作しません。"
        case "finished": return "終了済みです。同じ実行は再開しません。"
        default: return "停止しています。台帳から案内される位置でのみ再開できます。途中ターンから始めることはできません。"
        }
    }

    static func modeLabel(_ mode: String) -> String {
        switch mode {
        case "refill": return "連続出撃のAP不足画面"
        case "repeat": return "連続出撃のサポート選択"
        case "support": return "通常のサポート選択"
        case "party": return "手動選択直後の編成"
        case "battle": return "条件が一致した戦闘の1ターン目"
        case "results": return "同じ出撃のリザルト"
        default: return mode
        }
    }

    static func extensionArguments(run: String, revision: Int64, offered: [String], fruit: String, count: UInt32) -> [String]? {
        guard !run.isEmpty, offered.contains(fruit), ["bronze", "blue", "silver", "gold"].contains(fruit),
              (1...999).contains(count) else { return nil }
        return ["extend-apple-budget", run, "--revision", String(revision), "--fruit", fruit, "--additional", String(count)]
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
