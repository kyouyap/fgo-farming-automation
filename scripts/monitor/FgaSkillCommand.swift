import Foundation

enum FgaSkillTarget: Equatable, Codable {
    case none
    case ally(Int) // 1..3
    case twoAlly(String) // e.g. "E" (left) / "K" (right) or custom choice token
    case transform // "M"
    case choiceSequence(String) // raw inside "(...)" e.g. "1,2" or "A1"

    var tokenSuffix: String {
        switch self {
        case .none: return ""
        case .ally(let slot): return "\(slot)"
        case .twoAlly(let code): return code
        case .transform: return "M"
        case .choiceSequence(let seq): return "(\(seq))"
        }
    }

    var displayLabel: String {
        switch self {
        case .none: return ""
        case .ally(let slot): return "→味方\(slot)"
        case .twoAlly(let code): return "→2体(\(code))"
        case .transform: return "(変身)"
        case .choiceSequence(let seq): return "(\(seq))"
        }
    }
}

enum FgaSkillStep: Equatable, Codable, Identifiable {
    case servantSkill(servant: Int, slot: Int, target: FgaSkillTarget)
    case masterSkill(slot: Int, target: FgaSkillTarget)
    case orderChange(front: Int, back: Int) // front 1..3, back 1..3 (maps to reserve 4..6)
    case enemyTarget(Int) // 1..6
    case commandSpellNP(Int) // 1..3
    case cardsBeforeNP(Int) // 0..2
    case np(Int) // 1..3
    case noOp
    case nextTurn
    case nextWave

    var id: String {
        "\(token)-\(displayLabel)"
    }

    var token: String {
        switch self {
        case .servantSkill(let servant, let slot, let target):
            let letters = ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
            let idx = max(0, min(8, (servant - 1) * 3 + (slot - 1)))
            return letters[idx] + target.tokenSuffix
        case .masterSkill(let slot, let target):
            let letters = ["j", "k", "l"]
            let idx = max(0, min(2, slot - 1))
            return letters[idx] + target.tokenSuffix
        case .orderChange(let front, let back):
            return "x\(front)\(back)"
        case .enemyTarget(let slot):
            return "t\(slot)"
        case .commandSpellNP(let slot):
            return "o\(slot)"
        case .cardsBeforeNP(let count):
            return "n\(count)"
        case .np(let slot):
            return "\(slot + 3)"
        case .noOp:
            return "0"
        case .nextTurn:
            return ","
        case .nextWave:
            return ",#,"
        }
    }

    var displayLabel: String {
        switch self {
        case .servantSkill(let servant, let slot, let target):
            let num = (servant - 1) * 3 + slot
            return "S\(num)\(target.displayLabel)"
        case .masterSkill(let slot, let target):
            return "M\(slot)\(target.displayLabel)"
        case .orderChange(let front, let back):
            return "オダチェン\(front)⇄\(back + 3)"
        case .enemyTarget(let slot):
            return "敵\(slot)"
        case .commandSpellNP(let slot):
            return "令呪NP→\(slot)"
        case .cardsBeforeNP(let count):
            return "宝具前カード\(count)"
        case .np(let slot):
            return "宝具\(slot)"
        case .noOp:
            return "通常攻撃"
        case .nextTurn:
            return "次Turn"
        case .nextWave:
            return "次Wave"
        }
    }
}

enum FgaSkillCommandParser {
    static func parse(_ raw: String) throws -> [FgaSkillStep] {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return [] }

        var steps: [FgaSkillStep] = []
        let waves = trimmed.components(separatedBy: ",#,")
        for (wIdx, waveChunk) in waves.enumerated() {
            if wIdx > 0 {
                steps.append(.nextWave)
            }
            let turns = splitTopLevelCommas(waveChunk)
            for (tIdx, turnChunk) in turns.enumerated() {
                if tIdx > 0 {
                    steps.append(.nextTurn)
                }
                try parseTurn(turnChunk, into: &steps)
            }
        }
        return steps
    }

    private static func splitTopLevelCommas(_ text: String) -> [String] {
        var result: [String] = []
        var current = ""
        var depth = 0
        for c in text {
            if c == "(" { depth += 1 }
            else if c == ")" && depth > 0 { depth -= 1 }
            if c == "," && depth == 0 {
                result.append(current)
                current = ""
            } else {
                current.append(c)
            }
        }
        result.append(current)
        return result
    }

    static func serialize(_ steps: [FgaSkillStep]) -> String {
        steps.map(\.token).joined()
    }

    static func containsCommandSpell(_ steps: [FgaSkillStep]) -> Bool {
        steps.contains {
            if case .commandSpellNP = $0 { return true }
            return false
        }
    }

    static func containsChoiceOrTwoAlly(_ steps: [FgaSkillStep]) -> Bool {
        steps.contains {
            switch $0 {
            case .servantSkill(_, _, .choiceSequence), .servantSkill(_, _, .twoAlly),
                 .masterSkill(_, .choiceSequence), .masterSkill(_, .twoAlly):
                return true
            default:
                return false
            }
        }
    }

    private static func parseTurn(_ chunk: String, into steps: inout [FgaSkillStep]) throws {
        let chars = Array(chunk)
        var i = 0
        while i < chars.count {
            let c = chars[i]
            i += 1
            switch c {
            case " ":
                continue
            case "0":
                steps.append(.noOp)
            case "4", "5", "6":
                steps.append(.np(Int(String(c))! - 3))
            case "n":
                guard i < chars.count, let digit = Int(String(chars[i])), (0...2).contains(digit) else {
                    throw error("宝具前カード数 n の後に 0〜2 が必要です")
                }
                i += 1
                steps.append(.cardsBeforeNP(digit))
            case "a"..."i":
                let offset = Int(c.asciiValue! - Character("a").asciiValue!)
                let servant = offset / 3 + 1
                let slot = offset % 3 + 1
                let target = try readTarget(chars: chars, index: &i)
                steps.append(.servantSkill(servant: servant, slot: slot, target: target))
            case "j"..."l":
                let slot = Int(c.asciiValue! - Character("j").asciiValue!) + 1
                let target = try readTarget(chars: chars, index: &i)
                steps.append(.masterSkill(slot: slot, target: target))
            case "x":
                guard i + 1 < chars.count,
                      let f = Int(String(chars[i])), (1...3).contains(f),
                      let b = Int(String(chars[i + 1])), (1...3).contains(b) else {
                    throw error("オーダーチェンジ x の後に前衛1〜3・後衛1〜3が必要です")
                }
                i += 2
                steps.append(.orderChange(front: f, back: b))
            case "t":
                guard i < chars.count, let enemy = Int(String(chars[i])), (1...6).contains(enemy) else {
                    throw error("敵ターゲット t の後に 1〜6 が必要です")
                }
                i += 1
                steps.append(.enemyTarget(enemy))
            case "o":
                guard i < chars.count, let slot = Int(String(chars[i])), (1...3).contains(slot) else {
                    throw error("令呪 o の後に対象 1〜3 が必要です")
                }
                i += 1
                steps.append(.commandSpellNP(slot))
            default:
                throw error("未対応のFGAコマンド文字です: \(c)")
            }
        }
    }

    private static func readTarget(chars: [Character], index i: inout Int) throws -> FgaSkillTarget {
        guard i < chars.count else { return .none }
        let next = chars[i]
        if next == "1" || next == "2" || next == "3" {
            i += 1
            return .ally(Int(String(next))!)
        }
        if next == "M" {
            i += 1
            return .transform
        }
        if next == "E" || next == "K" {
            i += 1
            return .twoAlly(String(next))
        }
        if next == "(" {
            i += 1
            let start = i
            while i < chars.count && chars[i] != ")" {
                i += 1
            }
            guard i < chars.count && chars[i] == ")" else {
                throw error("選択式スキルの閉じ括弧 ) が不足しています")
            }
            let seq = String(chars[start..<i])
            i += 1
            return .choiceSequence(seq)
        }
        return .none
    }

    private static func error(_ message: String) -> NSError {
        NSError(domain: "FgaSkillCommandParser", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
    }
}
