import AppKit
import SwiftUI

struct FgaBattleConfigDetailView: View {
    @ObservedObject var coordinator: FgaAppCoordinator
    let configId: String

    @State private var draft: FgaBattleConfig = FgaBattleConfig()
    @State private var loaded = false
    @State private var showSkillMaker = false
    @State private var showMaterialsSheet = false
    @State private var newServantName = ""
    @State private var newCeName = ""
    @State private var newFriendName = ""

    var body: some View {
        Form {
            Section("基本設定") {
                TextField("設定名 (name)", text: $draft.name)
                TextField("メモ (notes)", text: $draft.notes)
                Picker("サーバー (server)", selection: $draft.server) {
                    Text("指定なし（共通）").tag(FgaGameServer?.none)
                    ForEach(FgaGameServer.allCases) { srv in
                        Text(srv.label).tag(FgaGameServer?.some(srv))
                    }
                }
                if let server = draft.server {
                    FgaServerReadinessView(readiness: FgaServerReadiness.check(server, workspaceRoot: coordinator.workspaceRoot))
                }
                Picker("パーティ番号 (party)", selection: $draft.party) {
                    Text("切り替えなし").tag(-1)
                    ForEach(1...15, id: \.self) { num in
                        Text("パーティ \(num)").tag(num)
                    }
                }
            }

            Section("スキルコマンド (skillCommand)") {
                HStack {
                    TextField("例: acde24,#,5,#,gh6", text: $draft.skillCommand)
                        .font(.system(.body, design: .monospaced))
                    Button("Skill Maker で編集") {
                        showSkillMaker = true
                    }
                    .buttonStyle(.borderedProminent)
                }
                if let err = skillCommandValidationError {
                    Text(err)
                        .font(.caption)
                        .foregroundColor(.red)
                }
            }

            Section("サポート選択 (SupportPrefs 全項目)") {
                Picker("選択モード (selectionMode)", selection: $draft.support.selectionMode) {
                    ForEach(FgaSupportSelectionMode.allCases) { mode in
                        Text(mode.label).tag(mode)
                    }
                }

                if draft.support.selectionMode == .preferred {
                    Picker("代替動作 (fallbackTo)", selection: $draft.support.fallbackTo) {
                        ForEach(FgaSupportFallback.allCases) { fb in
                            Text(fb.label).tag(fb)
                        }
                    }
                }

                Picker("クラス (supportClass)", selection: $draft.support.supportClass) {
                    ForEach(FgaSupportClass.allCases) { cls in
                        Text(cls.rawValue).tag(cls)
                    }
                }
                Toggle("ALL タブも確認 (alsoCheckAll)", isOn: $draft.support.alsoCheckAll)

                if draft.support.selectionMode == .preferred {
                    tagListEditor(
                        title: "希望サーヴァント (preferredServants)",
                        items: $draft.support.preferredServants,
                        newItem: $newServantName,
                        placeholder: "登録サーヴァント名を追加"
                    )
                    tagListEditor(
                        title: "希望礼装 (preferredCEs)",
                        items: $draft.support.preferredCEs,
                        newItem: $newCeName,
                        placeholder: "登録礼装名を追加"
                    )
                    Toggle("最大解放（凸）のみ (mlb)", isOn: $draft.support.mlb)
                    Toggle("フレンドのみ (friendsOnly)", isOn: $draft.support.friendsOnly)
                    tagListEditor(
                        title: "フレンド名 (friendNames)",
                        items: $draft.support.friendNames,
                        newItem: $newFriendName,
                        placeholder: "登録フレンド名を追加"
                    )
                    Toggle("最終再臨のみ (maxAscended)", isOn: $draft.support.maxAscended)
                    HStack(spacing: 16) {
                        Toggle("S1 Lv10", isOn: $draft.support.skill1Max)
                        Toggle("S2 Lv10", isOn: $draft.support.skill2Max)
                        Toggle("S3 Lv10", isOn: $draft.support.skill3Max)
                    }
                    Toggle("冠位サーヴァント (grandServant)", isOn: $draft.support.grandServant)
                    Picker("絆礼装効果 (bondCEEffect)", selection: $draft.support.bondCEEffect) {
                        ForEach(FgaBondCEEffect.allCases) { effect in
                            Text(effect.label).tag(effect)
                        }
                    }
                    Toggle("通常・報酬礼装の両方一致 (requireBothNormalAndRewardMatch)", isOn: $draft.support.requireBothNormalAndRewardMatch)
                }
            }

            Section("カード優先度・チェイン・シャッフル") {
                Text("色順・所属順・チェイン順は1行が1 Wave。行が少なければ最後の行を使います。")
                    .font(.caption).foregroundStyle(.secondary)
                Text("カード優先順（B,A,Qの3色、または相性込みの9種類）")
                cardPriorityEditor($draft.cardPriority, title: "Wave別カード優先順")
                if let colorOnly = FgaYamlCompiler.explicitColorOnlyPriority(draft.cardPriority),
                   colorOnly != draft.cardPriority {
                    Button("相性を使わない3色の順に変更") { draft.cardPriority = colorOnly }
                    Text("3色にすると、弱点・耐性の優先は使わず、各Waveの色の初出順を引き継ぎます。")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Text("チェイン順（例：Mighty,!Buster,Arts,Avoid。! は無効）")
                cardPriorityEditor($draft.chainPriority, title: "Wave別チェイン順")
                Text("所属順（前衛1〜3／控え4〜6。交代あり、または控え指定には登録済みactor IDが必要）")
                cardPriorityEditor($draft.servantPriority, title: "Wave別所属順")
                ForEach(1...cardEditorWaveCount, id: \.self) { wave in
                    DisclosureGroup("Wave \(wave) の設定") {
                        Picker("Brave", selection: waveBinding($draft.braveChains, wave, fallback: .none)) {
                            ForEach(FgaBraveChain.allCases) { choice in Text(choice.label).tag(choice) }
                        }
                        Toggle("通常カードを並べ替え", isOn: waveBinding($draft.rearrangeCards, wave, fallback: false))
                        Toggle("チェイン優先", isOn: waveBinding($draft.useChainPriorityPerWave, wave, fallback: draft.useChainPriority))
                        Toggle("サーヴァント優先", isOn: waveBinding($draft.useServantPriorityPerWave, wave, fallback: draft.useServantPriority))
                    }
                }
                DisclosureGroup("所属優先の actor ID 紐付け") {
                    ForEach(1...6, id: \.self) { slot in
                        TextField("枠\(slot)の actor ID", text: Binding(
                            get: { draft.macBinding?.actorIdMap[slot] ?? "" },
                            set: { actor in
                                if draft.macBinding == nil { draft.macBinding = FgaMacBinding() }
                                draft.macBinding?.actorIdMap[slot] = actor
                            }
                        ))
                    }
                }
                DisclosureGroup("実行ルールのプレビュー") {
                    cardPolicyPreview
                }
                Picker("カードシャッフル (shuffleCards)", selection: $draft.shuffleCards) {
                    ForEach(FgaShuffleCards.allCases) { sh in
                        Text(sh.label).tag(sh)
                    }
                }
                if draft.shuffleCards != .none {
                    Stepper("シャッフル対象 Wave: \(draft.shuffleCardsWave)", value: $draft.shuffleCardsWave, in: 1...(knownCardEditorSteps == nil ? 255 : cardEditorWaveCount))
                }
            }

            Section("スキル／宝具スパム（前衛 1〜3）") {
                ForEach(0..<3, id: \.self) { idx in
                    DisclosureGroup("サーヴァント \(idx + 1) スパム設定") {
                        Picker("宝具スパム", selection: npSpamBinding(idx)) {
                            ForEach(FgaSpamMode.allCases) { m in Text(m.rawValue).tag(m) }
                        }
                        ForEach(0..<3, id: \.self) { sIdx in
                            HStack {
                                Text("S\(sIdx + 1)")
                                    .frame(width: 28, alignment: .leading)
                                Picker("", selection: skillSpamModeBinding(idx, sIdx)) {
                                    ForEach(FgaSpamMode.allCases) { m in Text(m.rawValue).tag(m) }
                                }
                                .labelsHidden()
                                Picker("", selection: skillSpamTargetBinding(idx, sIdx)) {
                                    ForEach(FgaSpamTarget.allCases) { t in Text(t.rawValue).tag(t) }
                                }
                                .labelsHidden()
                            }
                        }
                    }
                }
            }

            Section("敵ターゲット・レイド・追跡素材") {
                Toggle("危険敵を自動ターゲット (autoChooseTarget)", isOn: $draft.autoChooseTarget)
                Toggle("レイド演出の追加待機 (addRaidTurnDelay)", isOn: $draft.addRaidTurnDelay)
                if draft.addRaidTurnDelay {
                    Stepper("レイド待機秒数: \(draft.raidTurnDelaySeconds)秒", value: $draft.raidTurnDelaySeconds, in: 1...30)
                }
                HStack {
                    Text("追跡素材 (materials): \(draft.materials.isEmpty ? "なし" : "\(draft.materials.count)種")")
                    Spacer()
                    Button("素材を選択…") { showMaterialsSheet = true }
                }
                .disabled(draft.lootSource == .legacy)
                if draft.macBinding?.baseYamlPath != nil || draft.lootSource != nil {
                    Picker("戦利品の設定元", selection: Binding(
                        get: { draft.lootSource ?? .automatic },
                        set: { draft.lootSource = $0 }
                    )) {
                        ForEach(FgaLootSource.allCases) { source in Text(source.label).tag(source) }
                    }
                }
                Text("GUIでは選んだ素材だけを集計します。素材の画像・数量の手本はベースYAMLに登録してください。")
                    .font(.caption)
                    .foregroundColor(.secondary)
            }
        }
        .formStyle(.grouped)
        .navigationTitle(draft.name.isEmpty ? "周回設定" : draft.name)
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("保存") {
                    coordinator.saveBattleConfig(draft)
                }
                .buttonStyle(.borderedProminent)
            }
        }
        .onAppear {
            if !loaded, let existing = coordinator.store.loadConfig(id: configId) {
                draft = existing
                while draft.spam.count < 6 { draft.spam.append(FgaServantSpamConfig()) }
                loaded = true
            }
        }
        .onDisappear {
            if loaded {
                coordinator.saveBattleConfig(draft)
            }
        }
        .sheet(isPresented: $showSkillMaker) {
            FgaSkillMakerView(initialCommand: draft.skillCommand) { updatedCommand in
                draft.skillCommand = updatedCommand
                coordinator.saveBattleConfig(draft)
                showSkillMaker = false
            } onCancel: {
                showSkillMaker = false
            }
        }
        .sheet(isPresented: $showMaterialsSheet) {
            FgaMaterialsPickerSheet(selected: $draft.materials) {
                showMaterialsSheet = false
            }
        }
    }

    private var skillCommandValidationError: String? {
        guard !draft.skillCommand.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        do {
            _ = try FgaSkillCommandParser.parse(draft.skillCommand)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    private func npSpamBinding(_ idx: Int) -> Binding<FgaSpamMode> {
        Binding(
            get: { idx < draft.spam.count ? draft.spam[idx].np.spam : .none },
            set: { next in
                while draft.spam.count <= idx { draft.spam.append(FgaServantSpamConfig()) }
                draft.spam[idx].np.spam = next
            }
        )
    }

    private func skillSpamModeBinding(_ idx: Int, _ sIdx: Int) -> Binding<FgaSpamMode> {
        Binding(
            get: {
                guard idx < draft.spam.count, sIdx < draft.spam[idx].skills.count else { return .none }
                return draft.spam[idx].skills[sIdx].spam
            },
            set: { next in
                while draft.spam.count <= idx { draft.spam.append(FgaServantSpamConfig()) }
                while draft.spam[idx].skills.count <= sIdx { draft.spam[idx].skills.append(FgaSkillSpamConfig()) }
                draft.spam[idx].skills[sIdx].spam = next
            }
        )
    }

    private func skillSpamTargetBinding(_ idx: Int, _ sIdx: Int) -> Binding<FgaSpamTarget> {
        Binding(
            get: {
                guard idx < draft.spam.count, sIdx < draft.spam[idx].skills.count else { return .none }
                return draft.spam[idx].skills[sIdx].target
            },
            set: { next in
                while draft.spam.count <= idx { draft.spam.append(FgaServantSpamConfig()) }
                while draft.spam[idx].skills.count <= sIdx { draft.spam[idx].skills.append(FgaSkillSpamConfig()) }
                draft.spam[idx].skills[sIdx].target = next
            }
        )
    }

    private var knownCardEditorSteps: [FgaSkillStep]? {
        guard !draft.skillCommand.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        return try? FgaSkillCommandParser.parse(draft.skillCommand)
    }

    private var cardEditorWaveCount: Int {
        min(255, 1 + (knownCardEditorSteps ?? []).filter { $0 == .nextWave }.count)
    }

    private func cardPriorityEditor(_ value: Binding<String>, title: String) -> some View {
        TextEditor(text: value).font(.system(.body, design: .monospaced))
            .frame(minHeight: 40, maxHeight: 100).accessibilityLabel(title)
    }

    private func waveBinding<T>(_ list: Binding<[T]>, _ wave: Int, fallback: T) -> Binding<T> {
        Binding(
            get: {
                let values = list.wrappedValue
                return values.isEmpty ? fallback : values[min(wave - 1, values.count - 1)]
            },
            set: { value in
                var current = list.wrappedValue
                let inherited = current.last ?? fallback
                while current.count < wave { current.append(inherited) }
                current[wave - 1] = value
                list.wrappedValue = current
            }
        )
    }

    @ViewBuilder private var cardPolicyPreview: some View {
        if let steps = knownCardEditorSteps {
            verifiedCardPolicyPreview(steps)
        } else if draft.skillCommand.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            Text("スキルコマンドが空です。Wave 数とオーダーチェンジは実行時にベース設定を参照するため、この画面では未確認です。")
                .font(.caption).foregroundStyle(.secondary)
        } else {
            Text("スキルコマンドを解析できないため、実行ルールは未確認です。先に構文エラーを修正してください。")
                .font(.caption).foregroundStyle(.red)
        }
    }

    @ViewBuilder private func verifiedCardPolicyPreview(_ steps: [FgaSkillStep]) -> some View {
        let result: Result<[FgaYamlCompiler.BattleCardPolicy], Error> = Result {
            let hasSwap = steps.contains { if case .orderChange = $0 { return true }; return false }
            return try FgaYamlCompiler.battleCardPolicies(
                draft, waveCount: cardEditorWaveCount, tracksOriginalOwners: hasSwap
            )
        }
        switch result {
        case .success(let policies):
            ForEach(policies.indices, id: \.self) { index in
                Text("Wave \(index + 1) — \(policies[index].preview)")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Text("優先する所属と色・相性で候補を並べ、Brave・チェインを照合してから並べ替えます。宝具前の枚数と宝具順は Skill Maker の指定。")
                .font(.caption).foregroundStyle(.secondary)
            if policies.contains(where: \.usesAffinity) || draft.shuffleCards == .noEffective {
                Text("相性を使う場合は編成に弱点・耐性の両方の手本が必要です。未登録なら起動しません。")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if draft.shuffleCards != .none {
                Text("シャッフル：Wave \(draft.shuffleCardsWave) ／ \(draft.shuffleCards.label)。同一ターンの再送はしません。")
                    .font(.caption).foregroundStyle(.secondary)
            }
        case .failure(let error):
            Text(error.localizedDescription).font(.caption).foregroundStyle(.red)
        }
    }

    private func tagListEditor(
        title: String,
        items: Binding<[String]>,
        newItem: Binding<String>,
        placeholder: String
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.caption).foregroundColor(.secondary)
            if !items.wrappedValue.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(items.wrappedValue, id: \.self) { name in
                            HStack(spacing: 4) {
                                Text(name).font(.caption)
                                Button {
                                    items.wrappedValue.removeAll { $0 == name }
                                } label: {
                                    Image(systemName: "xmark.circle.fill").font(.caption2)
                                }
                                .buttonStyle(.plain)
                            }
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(Capsule().fill(Color.accentColor.opacity(0.14)))
                        }
                    }
                }
            }
            HStack {
                TextField(placeholder, text: newItem)
                Button("追加") {
                    let trimmed = newItem.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !trimmed.isEmpty && !items.wrappedValue.contains(trimmed) {
                        items.wrappedValue.append(trimmed)
                    }
                    newItem.wrappedValue = ""
                }
            }
        }
    }
}

private struct FgaMaterialsPickerSheet: View {
    @Binding var selected: [String]
    let onDone: () -> Void
    @State private var query = ""
    @State private var customMaterial = ""

    private let commonMaterials = [
        "Proof", "Bone", "Fang", "Dust", "Chain", "Stinger", "Fluid", "Stake", "Gunpowder",
        "Bullet", "Bell", "Seed", "Lantern", "Crystal", "Jewel", "Feather", "Gear", "Page",
        "Baby", "Horseshoe", "Medal", "Shell", "Magatama", "Ice", "Ring", "Steel", "Crown",
        "Arrowhead", "Claw", "Heart", "Scale", "Root", "Horn", "Tear", "Grease", "Lamp",
        "Scarab", "Gallstone", "Wine", "Mirror", "Egg", "Comet", "Fruit", "ReactorCore"
    ]

    private var filtered: [String] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if q.isEmpty { return commonMaterials }
        return commonMaterials.filter { $0.localizedCaseInsensitiveContains(q) }
    }

    var body: some View {
        VStack(spacing: 12) {
            HStack {
                Text("追跡素材の選択").font(.headline)
                Spacer()
                Button("完了", action: onDone).buttonStyle(.borderedProminent)
            }
            TextField("素材名で絞り込み", text: $query).textFieldStyle(.roundedBorder)
            List {
                Section("選択済み（\(selected.count)種）") {
                    ForEach(Array(Set(selected)).sorted(), id: \.self) { name in
                        HStack {
                            Text(name)
                            Spacer()
                            Button("外す") { selected.removeAll { $0 == name } }
                                .buttonStyle(.borderless)
                        }
                    }
                    if !selected.isEmpty {
                        Button("すべて外す") { selected.removeAll() }
                            .buttonStyle(.borderless)
                    }
                }
                Section("素材の候補") {
                    ForEach(filtered, id: \.self) { mat in
                        Toggle(mat, isOn: Binding(
                            get: { selected.contains(mat) },
                            set: { on in
                                if on {
                                    if !selected.contains(mat) { selected.append(mat) }
                                } else {
                                    selected.removeAll { $0 == mat }
                                }
                            }
                        ))
                    }
                }
            }
            HStack {
                TextField("登録済みのYAMLキーまたはFGA素材名", text: $customMaterial)
                    .textFieldStyle(.roundedBorder)
                Button("追加") {
                    let t = customMaterial.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !t.isEmpty && !selected.contains(t) { selected.append(t) }
                    customMaterial = ""
                }
            }
        }
        .padding(16)
        .frame(width: 420, height: 480)
    }
}
