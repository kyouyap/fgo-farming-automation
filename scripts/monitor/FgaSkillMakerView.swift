import SwiftUI

struct FgaSkillMakerView: View {
    let onSave: (String) -> Void
    let onCancel: () -> Void

    @State private var steps: [FgaSkillStep] = []
    @State private var activeModal: SkillMakerModal? = nil
    @State private var choiceSeqInput: String = "1"
    @State private var orderFront: Int = 1
    @State private var orderBack: Int = 1
    @State private var attackNps: [Int] = []
    @State private var attackCardsBeforeNP: Int = 0
    @State private var attackUseCardsBeforeNP: Bool = false

    enum SkillMakerModal: Identifiable {
        case servantTarget(servant: Int, slot: Int)
        case masterTarget(slot: Int)
        case orderChange
        case attack
        case commandSpell

        var id: String {
            switch self {
            case .servantTarget(let s, let k): return "s-\(s)-\(k)"
            case .masterTarget(let k): return "m-\(k)"
            case .orderChange: return "oc"
            case .attack: return "atk"
            case .commandSpell: return "cs"
            }
        }
    }

    init(initialCommand: String, onSave: @escaping (String) -> Void, onCancel: @escaping () -> Void) {
        self.onSave = onSave
        self.onCancel = onCancel
        let parsed = (try? FgaSkillCommandParser.parse(initialCommand)) ?? []
        _steps = State(initialValue: parsed)
    }

    private var currentWaveTurn: (wave: Int, turn: Int) {
        var wave = 1
        var turn = 1
        for step in steps {
            switch step {
            case .nextWave:
                wave += 1
                turn = 1
            case .nextTurn:
                turn += 1
            default:
                break
            }
        }
        return (wave, turn)
    }

    var body: some View {
        VStack(spacing: 12) {
            // Top Bar
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Skill Maker — Wave \(currentWaveTurn.wave) / Turn \(currentWaveTurn.turn)")
                        .font(.headline)
                    Text(FgaSkillCommandParser.serialize(steps).isEmpty ? "（未入力）" : FgaSkillCommandParser.serialize(steps))
                        .font(.caption.monospaced())
                        .foregroundColor(.secondary)
                        .lineLimit(1)
                }
                Spacer()
                Button("↩ 1手戻す") {
                    if !steps.isEmpty { steps.removeLast() }
                }
                .disabled(steps.isEmpty)
                Button("クリア") { steps.removeAll() }
                    .disabled(steps.isEmpty)
                Button("キャンセル", action: onCancel)
                Button("完了") {
                    onSave(FgaSkillCommandParser.serialize(steps))
                }
                .buttonStyle(.borderedProminent)
            }

            // Timeline chip bar
            ScrollView(.horizontal, showsIndicators: true) {
                HStack(spacing: 6) {
                    if steps.isEmpty {
                        Text("下のバトル配置ボタンからスキル・宝具・次Waveを順番に押してください")
                            .font(.caption)
                            .foregroundColor(.secondary)
                    } else {
                        ForEach(Array(steps.enumerated()), id: \.offset) { idx, step in
                            HStack(spacing: 4) {
                                Text(step.displayLabel)
                                    .font(.caption.weight(.semibold))
                                Button {
                                    steps.remove(at: idx)
                                } label: {
                                    Image(systemName: "xmark")
                                        .font(.system(size: 8, weight: .bold))
                                }
                                .buttonStyle(.plain)
                            }
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(RoundedRectangle(cornerRadius: 6).fill(chipColor(for: step)))
                            .foregroundColor(.white)
                        }
                    }
                }
                .padding(.vertical, 4)
            }
            .padding(.horizontal, 8)
            .background(RoundedRectangle(cornerRadius: 8).fill(Color(NSColor.controlBackgroundColor)))

            // Enemy target row (1..6)
            VStack(alignment: .leading, spacing: 4) {
                Text("敵ターゲット指定").font(.caption).foregroundColor(.secondary)
                HStack(spacing: 6) {
                    ForEach(1...6, id: \.self) { enemy in
                        Button("敵 \(enemy)") {
                            steps.append(.enemyTarget(enemy))
                        }
                        .frame(maxWidth: .infinity)
                        .buttonStyle(.bordered)
                    }
                }
            }

            // Authentic FGO Horizontal Battle Layout: 3 Servants + Right Master/OrderChange/Attack Column
            HStack(spacing: 12) {
                ForEach(1...3, id: \.self) { servant in
                    VStack(spacing: 8) {
                        Text("サーヴァント \(servant)")
                            .font(.subheadline.bold())
                            .foregroundColor(servantColor(servant))
                        HStack(spacing: 6) {
                            ForEach(1...3, id: \.self) { slot in
                                let skillNum = (servant - 1) * 3 + slot
                                Button {
                                    activeModal = .servantTarget(servant: servant, slot: slot)
                                } label: {
                                    VStack(spacing: 2) {
                                        Text("S\(skillNum)")
                                            .font(.headline)
                                        Text("スキル\(slot)")
                                            .font(.caption2)
                                    }
                                    .frame(maxWidth: .infinity, minHeight: 58)
                                }
                                .buttonStyle(.bordered)
                                .tint(servantColor(servant))
                            }
                        }
                    }
                    .padding(10)
                    .background(RoundedRectangle(cornerRadius: 10).fill(Color(NSColor.controlBackgroundColor)))
                    .overlay(RoundedRectangle(cornerRadius: 10).stroke(servantColor(servant).opacity(0.35), lineWidth: 1))
                }

                // Right Column: Master Skills, Order Change, Command Spell, Attack
                VStack(spacing: 8) {
                    VStack(spacing: 4) {
                        Text("マスタースキル").font(.caption.bold())
                        HStack(spacing: 4) {
                            ForEach(1...3, id: \.self) { slot in
                                Button("M\(slot)") {
                                    activeModal = .masterTarget(slot: slot)
                                }
                                .buttonStyle(.bordered)
                            }
                        }
                    }
                    Button("オーダーチェンジ") {
                        orderFront = 1
                        orderBack = 1
                        activeModal = .orderChange
                    }
                    .frame(maxWidth: .infinity)
                    .buttonStyle(.bordered)

                    Button("令呪 (NP100%)") {
                        activeModal = .commandSpell
                    }
                    .frame(maxWidth: .infinity)
                    .buttonStyle(.bordered)
                    .tint(.orange)

                    Button {
                        attackNps = []
                        attackUseCardsBeforeNP = false
                        attackCardsBeforeNP = 0
                        activeModal = .attack
                    } label: {
                        Text("Attack / 宝具")
                            .font(.headline)
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                }
                .frame(width: 150)
            }
        }
        .padding(18)
        .frame(width: 780, height: 390)
        .sheet(item: $activeModal) { modal in
            modalContent(modal)
        }
    }

    @ViewBuilder
    private func modalContent(_ modal: SkillMakerModal) -> some View {
        switch modal {
        case .servantTarget(let servant, let slot):
            VStack(spacing: 12) {
                Text("サーヴァント \(servant) スキル \(slot) の対象").font(.headline)
                HStack(spacing: 8) {
                    Button("対象なし（自身／全体）") {
                        steps.append(.servantSkill(servant: servant, slot: slot, target: .none))
                        activeModal = nil
                    }
                    .buttonStyle(.borderedProminent)
                }
                HStack(spacing: 8) {
                    ForEach(1...3, id: \.self) { ally in
                        Button("味方 \(ally)") {
                            steps.append(.servantSkill(servant: servant, slot: slot, target: .ally(ally)))
                            activeModal = nil
                        }
                        .buttonStyle(.bordered)
                    }
                }
                Divider()
                HStack(spacing: 8) {
                    Button("2体選択（左: E）") {
                        steps.append(.servantSkill(servant: servant, slot: slot, target: .twoAlly("E")))
                        activeModal = nil
                    }
                    Button("2体選択（右: K）") {
                        steps.append(.servantSkill(servant: servant, slot: slot, target: .twoAlly("K")))
                        activeModal = nil
                    }
                    Button("変身スキル (M)") {
                        steps.append(.servantSkill(servant: servant, slot: slot, target: .transform))
                        activeModal = nil
                    }
                }
                HStack {
                    TextField("選択式スキル内容 (例: 1,2 / A1)", text: $choiceSeqInput)
                        .textFieldStyle(.roundedBorder)
                    Button("追加") {
                        let s = choiceSeqInput.trimmingCharacters(in: .whitespacesAndNewlines)
                        if !s.isEmpty {
                            steps.append(.servantSkill(servant: servant, slot: slot, target: .choiceSequence(s)))
                            activeModal = nil
                        }
                    }
                }
                Button("キャンセル") { activeModal = nil }
            }
            .padding(18)
            .frame(width: 420)

        case .masterTarget(let slot):
            VStack(spacing: 12) {
                Text("マスタースキル \(slot) の対象").font(.headline)
                Button("対象なし") {
                    steps.append(.masterSkill(slot: slot, target: .none))
                    activeModal = nil
                }
                .buttonStyle(.borderedProminent)
                HStack(spacing: 8) {
                    ForEach(1...3, id: \.self) { ally in
                        Button("味方 \(ally)") {
                            steps.append(.masterSkill(slot: slot, target: .ally(ally)))
                            activeModal = nil
                        }
                        .buttonStyle(.bordered)
                    }
                }
                Button("キャンセル") { activeModal = nil }
            }
            .padding(18)
            .frame(width: 340)

        case .orderChange:
            VStack(spacing: 12) {
                Text("オーダーチェンジ（前衛 ⇄ 後衛）").font(.headline)
                Picker("前衛", selection: $orderFront) {
                    ForEach(1...3, id: \.self) { f in Text("前衛 \(f)").tag(f) }
                }
                .pickerStyle(.segmented)
                Picker("後衛", selection: $orderBack) {
                    ForEach(1...3, id: \.self) { b in Text("控え \(b + 3)").tag(b) }
                }
                .pickerStyle(.segmented)
                HStack {
                    Button("キャンセル") { activeModal = nil }
                    Spacer()
                    Button("オダチェンを追加") {
                        steps.append(.orderChange(front: orderFront, back: orderBack))
                        activeModal = nil
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .padding(18)
            .frame(width: 360)

        case .commandSpell:
            VStack(spacing: 12) {
                Text("令呪で NP100% チャージ").font(.headline)
                Text("実行時は必ず安全確認モーダルで承認を求め、1周制限が適用されます。")
                    .font(.caption)
                    .foregroundColor(.secondary)
                HStack(spacing: 8) {
                    ForEach(1...3, id: \.self) { slot in
                        Button("前衛 \(slot)") {
                            steps.append(.commandSpellNP(slot))
                            activeModal = nil
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.orange)
                    }
                }
                Button("キャンセル") { activeModal = nil }
            }
            .padding(18)
            .frame(width: 360)

        case .attack:
            VStack(spacing: 12) {
                Text("Attack — 宝具とターン／Wave 遷移").font(.headline)
                HStack(spacing: 10) {
                    ForEach(1...3, id: \.self) { slot in
                        let selectedIdx = attackNps.firstIndex(of: slot)
                        Button {
                            if let i = selectedIdx {
                                attackNps.remove(at: i)
                            } else {
                                attackNps.append(slot)
                            }
                        } label: {
                            VStack {
                                Text("宝具 \(slot)").font(.headline)
                                Text(selectedIdx.map { "\($0 + 1)番目" } ?? "未選択").font(.caption)
                            }
                            .frame(width: 96, height: 54)
                        }
                        .buttonStyle(.bordered)
                        .tint(selectedIdx != nil ? .red : .secondary)
                    }
                }
                Toggle("宝具前カード枚数を指定 (n0〜n2)", isOn: $attackUseCardsBeforeNP)
                if attackUseCardsBeforeNP {
                    Picker("枚数", selection: $attackCardsBeforeNP) {
                        Text("0枚").tag(0)
                        Text("1枚").tag(1)
                        Text("2枚").tag(2)
                    }
                    .pickerStyle(.segmented)
                }
                Divider()
                HStack(spacing: 8) {
                    Button("キャンセル") { activeModal = nil }
                    Spacer()
                    Button("このターンで確定") {
                        commitAttack(transition: nil)
                    }
                    Button("次のターンへ (,)") {
                        commitAttack(transition: .nextTurn)
                    }
                    Button("次の Wave へ (,#,)") {
                        commitAttack(transition: .nextWave)
                    }
                    .buttonStyle(.borderedProminent)
                }
            }
            .padding(18)
            .frame(width: 480)
        }
    }

    private func commitAttack(transition: FgaSkillStep?) {
        if attackUseCardsBeforeNP {
            steps.append(.cardsBeforeNP(attackCardsBeforeNP))
        }
        if attackNps.isEmpty {
            steps.append(.noOp)
        } else {
            for np in attackNps {
                steps.append(.np(np))
            }
        }
        if let tr = transition {
            steps.append(tr)
        }
        activeModal = nil
    }

    private func servantColor(_ servant: Int) -> Color {
        switch servant {
        case 1: return .blue
        case 2: return .teal
        default: return .purple
        }
    }

    private func chipColor(for step: FgaSkillStep) -> Color {
        switch step {
        case .servantSkill(let s, _, _): return servantColor(s)
        case .masterSkill, .orderChange: return .indigo
        case .enemyTarget: return .brown
        case .commandSpellNP: return .orange
        case .np: return .red
        case .cardsBeforeNP, .noOp: return .gray
        case .nextTurn, .nextWave: return .secondary
        }
    }
}
