import Foundation

@main
enum FgaSkillCommandTest {
    static func main() {
        do {
            try runAll()
            print("FgaSkillCommandTest passed")
        } catch {
            fputs("FgaSkillCommandTest failed: \(error)\n", stderr)
            exit(1)
        }
    }

    static func expect(_ cond: Bool, _ msg: String) throws {
        guard cond else {
            throw NSError(domain: "FgaSkillCommandTest", code: 1, userInfo: [NSLocalizedDescriptionKey: msg])
        }
    }

    static func runAll() throws {
        let samples = [
            "acde24,#,5,#,gh6",
            "t2a1x12j34,#,n15,#,0",
            "a(1,2)bEcMd34,#,o14",
            "k2l1t3f3i16,0,#,5"
        ]
        for raw in samples {
            let steps = try FgaSkillCommandParser.parse(raw)
            let serialized = FgaSkillCommandParser.serialize(steps)
            try expect(serialized == raw, "round-trip mismatch: expected \(raw), got \(serialized)")
        }

        let csSteps = try FgaSkillCommandParser.parse("a1o25,#,6")
        try expect(FgaSkillCommandParser.containsCommandSpell(csSteps), "command spell not detected")

        let choiceSteps = try FgaSkillCommandParser.parse("a(1,2)4")
        try expect(FgaSkillCommandParser.containsChoiceOrTwoAlly(choiceSteps), "choice skill not detected")

        var threwOnBad = false
        do {
            _ = try FgaSkillCommandParser.parse("x19")
        } catch {
            threwOnBad = true
        }
        try expect(threwOnBad, "invalid order change should throw")
    }
}
