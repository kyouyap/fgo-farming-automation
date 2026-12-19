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
                TextField("カード優先度 (cardPriority)", text: $draft.cardPriority)
                    .font(.system(.body, design: .monospaced))

                Picker("ブレイブチェイン (braveChains)", selection: Binding(
                    get: { draft.braveChains.first ?? .none },
                    set: { draft.braveChains = [$0] }
                )) {
                    ForEach(FgaBraveChain.allCases) { bc in
                        Text(bc.label).tag(bc)
                    }
                }

                Toggle("カード並び替え (rearrangeCards)", isOn: Binding(
                    get: { draft.rearrangeCards.first ?? false },
                    set: { draft.rearrangeCards = [$0] }
                ))

                Toggle("チェイン優先を有効 (useChainPriority)", isOn: $draft.useChainPriority)
                if draft.useChainPriority {
                    TextField("チェイン優先順 (chainPriority)", text: $draft.chainPriority)
                }

                Toggle("サーヴァント優先を有効 (useServantPriority)", isOn: $draft.useServantPriority)
                if draft.useServantPriority {
                    TextField("サーヴァント優先順 (servantPriority)", text: $draft.servantPriority)
                }

                Picker("カードシャッフル (shuffleCards)", selection: $draft.shuffleCards) {
                    ForEach(FgaShuffleCards.allCases) { sh in
                        Text(sh.label).tag(sh)
                    }
                }
                if draft.shuffleCards != .none {
                    Stepper("シャッフル対象 Wave: \(draft.shuffleCardsWave)", value: $draft.shuffleCardsWave, in: 1...5)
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
                Text("選んだ素材だけを集計します。素材の画像・数量の手本はベースYAMLに登録してください。")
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
