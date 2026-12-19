import AppKit
import SwiftUI
import UniformTypeIdentifiers

@MainActor
final class PanelWindow: NSObject, NSWindowDelegate {
    private let root: URL
    private let session: PanelSession
    private var window: NSWindow?

    init(root: URL) {
        self.root = root
        session = PanelSession(root: root) { sendsInput in
            if !CGPreflightScreenCaptureAccess() {
                return "システム設定で周回モニターに画面収録を許可し、モニターを開き直してください。"
            }
            if sendsInput && !AXIsProcessTrusted() {
                return "システム設定で周回モニターにアクセシビリティを許可し、モニターを開き直してください。"
            }
            return nil
        }
    }

    func open() {
        if window == nil {
            let view = PanelDashboard(root: root, session: session, choose: { [weak self] in self?.choose() })
            let window = NSWindow(contentViewController: NSHostingController(rootView: view))
            window.title = "周回外の操作"
            window.isReleasedWhenClosed = false
            window.delegate = self
            window.setContentSize(NSSize(width: 640, height: 540))
            window.center()
            self.window = window
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    private func choose() {
        guard let window, session.canChoose else { return }
        let picker = NSOpenPanel()
        picker.allowedContentTypes = [.yaml]
        picker.directoryURL = session.file?.deletingLastPathComponent() ?? root.appendingPathComponent("examples")
        picker.beginSheetModal(for: window) { [weak self] result in
            if result == .OK, let url = picker.url { self?.session.choose(url) }
        }
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard !session.busy else {
            session.stop()
            return false
        }
        session.discardPreview()
        return true
    }

    func stopIfRunning() -> Bool {
        guard session.busy else { return false }
        session.stop()
        open()
        return true
    }
}

private struct PanelDashboard: View {
    let root: URL
    @ObservedObject var session: PanelSession
    let choose: () -> Void
    @State private var editing = false

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                if let file = session.file {
                    Text(file.path).lineLimit(2).truncationMode(.middle).textSelection(.enabled).help(file.path)
                } else {
                    Text("操作用のYAMLを選んでください。").foregroundStyle(.secondary)
                }
                Spacer()
                Button("YAMLを選ぶ…", action: choose).fixedSize().disabled(!session.canChoose)
                Button("編集…") { editing = true }
                    .fixedSize()
                    .disabled(!session.canCheckResult)
                    .sheet(isPresented: $editing) {
                        if let file = session.file {
                            PanelTaskEditor(root: root, original: file)
                        }
                    }
            }
            HStack {
                Toggle("連続実行を使う", isOn: Binding(
                    get: { session.run.batchLimit != nil },
                    set: { session.setRun($0 ? .batch(PanelRun.batchLimits.lowerBound) : .once) }
                ))
                if let limit = session.run.batchLimit {
                    Stepper("最大 \(limit) 回", value: Binding(
                        get: { session.run.batchLimit ?? PanelRun.batchLimits.lowerBound },
                        set: { session.setRun(.batch($0)) }
                    ), in: PanelRun.batchLimits)
                    .fixedSize()
                }
            }
            .disabled(!session.canPreview)
            HStack {
                Button("操作の条件を確認", action: session.preview).disabled(!session.canPreview)
                Button("未確定の結果を確認", action: session.checkResult).disabled(!session.canCheckResult)
                Button("未確定の記録を閉じる…", action: session.showPending).disabled(!session.canCheckResult)
                    .help("結果画面が残っていない場合に、ゲーム内を確認して記録を閉じます。端末は操作しません。")
            }
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    switch session.phase {
                    case .idle:
                        if session.file != nil {
                            Text("iPhoneに操作の確認画面、または未確定の操作の結果画面を表示してください。")
                                .foregroundStyle(.secondary)
                        }
                    case .running(let request, let stopping, let progress):
                        HStack {
                            ProgressView().controlSize(.small)
                            Text(stopping ? "停止を待っています" : progress?.event.phase.title ?? request.title)
                            Spacer()
                            Button("処理を停止", action: session.stop).disabled(stopping)
                        }
                        if let progress, case .execute(let preview) = request {
                            let event = progress.event
                            let reserved = event.hasReservation
                            LabeledContent("今回の処理", value: "\(event.round) / \(event.limit) 回")
                            PanelBudgetView(summary: PanelSummary(job: preview.offer.summary.job,
                                                                 policy: preview.offer.summary.policy,
                                                                 usage: event.usage),
                                            projected: nil,
                                            usageLabel: reserved ? "予約込み" : "確定済み",
                                            confirmedUsage: reserved ? progress.confirmed : nil)
                        }
                        if request.sendsInput {
                            Text("送信後に停止した場合は、同じYAMLで未確定の結果を確認してください。")
                                .foregroundStyle(.secondary)
                        }
                    case .preview(let preview), .authorizing(let preview):
                        PanelOfferDetails(preview: preview)
                        Button(preview.offer.selectsMaterialOnly ? "素材選択を確認…"
                               : preview.offer.run == .once ? "1回の実行を確認…" : "連続実行を確認…") {
                            session.requestApproval(preview.id)
                        }
                    case .relocation(let review), .reviewingRelocation(let review):
                        Label("ミラーリングウィンドウが変わりました。", systemImage: "macwindow.on.rectangle")
                        Button("変更後のウィンドウを確認…") { session.reviewRelocation(review.id) }
                    case .manual(let review):
                        PanelManualClose(review: review, close: session.closePending).id(review.id)
                    case .completed(let message, let summary):
                        Label(message, systemImage: "checkmark.circle").foregroundStyle(.teal)
                        PanelBudgetView(summary: summary, projected: nil)
                    case .failed(let message, let requiresResult):
                        Text(message).foregroundStyle(.red).textSelection(.enabled)
                        if requiresResult {
                            Text("送信結果が不明です。同じYAMLで「未確定の結果を確認」を選んでください。結果画面が残っていない場合は「未確定の記録を閉じる…」で手動で照合できます。")
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(20)
        .frame(minWidth: 580, minHeight: 420)
        .sheet(item: Binding(get: { session.approval }, set: { if $0 == nil { session.dismissApproval() } })) { preview in
            PanelApprovalSheet(preview: preview, cancel: session.dismissApproval, send: session.approve)
                .id(preview.id)
        }
        .sheet(item: Binding(get: { session.relocationReview }, set: { if $0 == nil { session.dismissRelocation() } })) { review in
            PanelRelocationSheet(review: review, cancel: session.dismissRelocation, accept: session.acceptRelocation)
                .id(review.id)
        }
    }
}

private struct PanelManualClose: View {
    let review: PanelSession.ManualReview
    let close: (UUID, Bool) -> Void
    @State private var attested = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("結果を確認できなかった操作").font(.headline)
            PanelConfirmationDetails(confirmation: review.pending.action)
            Divider()
            PanelBudgetView(summary: review.summary, projected: nil, usageLabel: "予約込み")
            Text("ゲーム内で残高と対象の状態を確認してください。閉じると、操作が反映されていなかった場合も予約した予算は使用済みのままです。結果画面を表示できる場合は「未確定の結果を確認」を使ってください。")
                .fixedSize(horizontal: false, vertical: true)
            Toggle("ゲーム内で残高と対象の状態を確認しました", isOn: $attested)
            Button("記録を閉じる") { close(review.id, attested) }.disabled(!attested)
        }
    }
}

private struct PanelRelocationSheet: View {
    let review: PanelSession.RelocationReview
    let cancel: () -> Void
    let accept: (UUID, Bool) -> Void
    @State private var attested = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("変更後のウィンドウで結果を照合").font(.title2.bold())
            Text("現在の結果画面が、操作を送信したときと同じiPhone・ゲームアカウント・操作のものか確認してください。")
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(review.file.path).font(.caption)
                    LabeledContent("ジョブ", value: review.summary.job)
                    Divider()
                    Text("未確定の操作").font(.headline)
                    PanelConfirmationDetails(confirmation: review.offer.action)
                    Divider()
                    PanelGeometryDetails(title: "送信時のウィンドウ", geometry: review.offer.previous)
                    PanelGeometryDetails(title: "現在のウィンドウ", geometry: review.offer.current)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .textSelection(.enabled)
            }
            Divider()
            Toggle("同じiPhone・ゲームアカウントで、表示中の結果がこの操作のものだと確認しました", isOn: $attested)
            HStack {
                Spacer()
                Button("キャンセル", action: cancel).keyboardShortcut(.cancelAction)
                Button("結果を再照合して記録") { accept(review.id, attested) }
                    .buttonStyle(.borderedProminent).disabled(!attested)
            }
        }
        .padding(22)
        .frame(width: 590, height: 540)
    }
}

private struct PanelGeometryDetails: View {
    let title: String
    let geometry: PanelWindowGeometry

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.headline)
            LabeledContent("ウィンドウ番号", value: String(geometry.window))
            LabeledContent("Mac上の位置", value: geometry.origin.map(String.init).joined(separator: ", "))
            LabeledContent("ウィンドウの寸法", value: geometry.pointsSize.map(String.init).joined(separator: "×") + " pt")
            LabeledContent("画像の寸法", value: geometry.pixels.map(String.init).joined(separator: "×") + " px")
            LabeledContent("左・上・幅・高さ", value: geometry.rect.map(String.init).joined(separator: ", ") + " px")
        }
        .monospacedDigit()
    }
}

private struct PanelApprovalSheet: View {
    let preview: PanelSession.Preview
    let cancel: () -> Void
    let send: (UUID, Bool) -> Void
    @State private var reviewed = false

    var body: some View {
        let offer = preview.offer
        VStack(alignment: .leading, spacing: 16) {
            Text(offer.selectsMaterialOnly ? "iPhoneで強化素材を1件選択"
                 : offer.run == .once ? "iPhoneの確認操作を1回送信" : "iPhoneの確認操作を連続送信")
                .font(.title2.bold())
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    Text(preview.file.path).font(.caption).textSelection(.enabled)
                    PanelOfferDetails(preview: preview)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider()
            Toggle(preview.offer.run == .once ? "対象と操作条件、予算を確認しました" : "自動送り、実行上限、操作条件と予算を確認しました",
                   isOn: $reviewed)
            HStack {
                Spacer()
                Button("キャンセル", action: cancel).keyboardShortcut(.cancelAction)
                Button(offer.selectsGiftOnly ? "承認して1行を選択"
                       : offer.scrollsOnly ? "承認してスクロール"
                       : offer.selectsMaterialOnly ? "承認して素材を選択"
                       : offer.run == .once ? "承認して1回実行" : "承認して連続実行") { send(preview.id, reviewed) }
                    .buttonStyle(.borderedProminent).disabled(!reviewed)
            }
        }
        .padding(22)
        .frame(width: 570, height: 500)
    }
}

private struct PanelOfferDetails: View {
    let preview: PanelSession.Preview

    var body: some View {
        let offer = preview.offer
        VStack(alignment: .leading, spacing: 10) {
            if let limit = offer.run.batchLimit {
                LabeledContent("確認操作の上限", value: "\(limit)回")
                Text("照合した結果画面で、設定が許可するボタンを自動で押します。次の確認画面で条件と累計予算を照合してから進みます。")
                switch offer.summary.policy.mode {
                case .friendPoints:
                    Text("設定の範囲内で、無料召喚からフレンドポイントを使う召喚に進むことがあります。召喚画面からは確認画面を開く操作も含みます。")
                case .lottery:
                    if offer.summary.policy.onFull != nil {
                        Text("満杯時はプレゼントへ移動し、登録した品目を上限まで受け取ります。受取後は抽選に戻りません。")
                    }
                    if offer.summary.usage.received == nil {
                        Text("設定の範囲内で、抽選と箱の切替を行うことがあります。")
                    }
                case .skillUpgrade:
                    if offer.confirmation.skillSkip == nil {
                        Text("表示したスキル枠だけを強化します。一覧からの枠選択も1回に数え、その後は目標と予算の範囲で素材とQPを消費します。次の枠は改めて承認します。")
                    }
                case .enhance:
                    if offer.summary.policy.selectsCEBase {
                        Text("ベース礼装の選択と素材一覧への移動は、それぞれ1回に数えます。別枠で確認した同名礼装だけを素材に使います。")
                            .foregroundStyle(.orange)
                    }
                    if let ids = offer.summary.policy.ceBaseIDs {
                        LabeledContent("ベース礼装の優先順", value: ids.joined(separator: " → "))
                        Text("結果画面から登録した一覧へ戻り、次の組を確認できた場合は続けて作成します。")
                    }
                    if offer.confirmation.movesMaterialPage {
                        Text("素材ページを移動すると停止します。移動先で続けるには別の承認が必要です。")
                            .foregroundStyle(.orange)
                    } else if offer.summary.policy.maxPickMaterials != nil {
                        Text("素材1件の追加、一覧から強化確認への移動、強化の確定は、それぞれ1回に数えます。選択内容と予算が合えばQPと素材を消費して強化します。")
                            .foregroundStyle(.orange)
                        if offer.confirmation.materialInventory?.page != nil {
                            Text("素材ページを移動する場合は改めて承認します。")
                        }
                    } else if offer.summary.policy.pickMaterials {
                        Text("素材の選択も1回に数えます。次の回で選択内容と予算を照合し、条件が合えばQPと素材を消費して強化します。")
                            .foregroundStyle(.orange)
                    }
                    Text("再臨段階の上限がある場合、連続処理には霊基再臨による素材とQPの消費も含みます。聖杯は使用しません。")
                case .gifts:
                    EmptyView()
                }
                if offer.summary.policy.selectsGifts {
                    Text("1行選ぶごとに1回、選択済みの全行の受取に1回を数えます。上限に達すると選択途中でも停止します。")
                        .foregroundStyle(.orange)
                    if !offer.confirmation.giftPlan.isEmpty {
                        Text("今回まとめて受け取る候補").bold()
                        ForEach(offer.confirmation.giftPlan, id: \.row) { row in
                            LabeledContent(row.row, value: "\(row.item) ×\(row.quantity)")
                        }
                    }
                }
                if offer.summary.policy.maxScrolls != nil {
                    Text("一覧のスクロールも1回に数えます。次の画面で受取条件と残りの上限が合えば、登録した品目を受け取ります。")
                        .foregroundStyle(.orange)
                }
                Divider()
                Text("初回の確認内容").font(.headline)
            }
            if offer.run == .once && (offer.confirmation.ceBase != nil || offer.confirmation.opensCEMaterials) {
                Text("今回はベース礼装の選択または素材一覧への移動までです。素材とQPを消費する強化には別の承認が必要です。")
            }
            if offer.confirmation.movesMaterialPage && offer.run == .once {
                Text("表示した素材ページへ移動します。続けるには画面を再確認してください。")
            } else if offer.selectsMaterialOnly {
                Text("今回は素材の選択までです。QPと素材を消費する強化には別の承認が必要です。")
            } else if offer.run == .once && offer.confirmation.materialInventory != nil {
                Text("今回は強化の確認画面への移動までです。強化には別の承認が必要です。")
            }
            if offer.selectsGiftOnly {
                Text("今回はプレゼント1行の選択までです。受取には別の承認が必要です。")
            }
            if offer.scrollsOnly {
                Text("今回は一覧のスクロールまでです。プレゼントを受け取るには別の承認が必要です。")
            }
            if offer.confirmation.skillSkip != nil {
                Text("素材不足の画面を閉じ、一覧に戻ると停止します。QPと素材の消費はありません。次の枠は改めて承認します。")
            }
            if offer.confirmation.emberChoice != nil {
                Text("今回は種火の選択またはQP不足の確認までです。強化には別の承認が必要です。")
            }
            if offer.opensDialog {
                Text("確認画面を開き、対象と消費条件を再照合してから決定します。1回の処理につき2回タップします。").foregroundStyle(.orange)
            }
            PanelConfirmationDetails(confirmation: offer.confirmation)
            if let review = offer.giftReview {
                Text("受取の内訳").font(.headline)
                PanelFields(fields: review.fields)
            }
            Divider()
            PanelBudgetView(summary: offer.summary, projected: offer.projected,
                            projectionLabel: offer.run == .once ? "実行後の見込み" : "初回実行後の見込み")
        }
        .textSelection(.enabled)
    }
}

private struct PanelConfirmationDetails: View {
    let confirmation: PanelConfirmation

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(confirmation.title).font(.headline)
            PanelFields(fields: confirmation.fields)
            ForEach(Array(confirmation.materials.enumerated()), id: \.offset) { _, material in
                PanelMaterialDetails(material: material, quantityLabel: confirmation.selectsMaterial ? "選択" : "消費")
            }
        }
    }
}

private struct PanelMaterialDetails: View {
    let material: PanelMaterial
    let quantityLabel: String

    var body: some View {
        LabeledContent("素材 \(material.item)") {
            VStack(alignment: .trailing, spacing: 3) {
                Text("\(quantityLabel) \(material.quantity) / 在庫 \(material.stock)　保護 \(material.protected ? "あり" : "なし")　装備 \(material.equipped ? "あり" : "なし")")
                if let copy = material.copy {
                    Text("個体 \(copy.slotId) / Lv.\(copy.level) / ★\(copy.rarity)").font(.caption)
                }
            }
        }
    }
}

private struct PanelBudgetView: View {
    let summary: PanelSummary
    let projected: PanelUsage?
    var projectionLabel = "実行後の見込み"
    var usageLabel = "現在"
    var confirmedUsage: PanelUsage? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            LabeledContent("予算を共有するジョブ", value: summary.job)
            Text("累計予算").font(.headline)
            ForEach(Array(summary.policy.limits.enumerated()), id: \.offset) { _, limit in
                let used = limit.used(summary.usage)
                LabeledContent(limit.label) {
                    VStack(alignment: .trailing, spacing: 3) {
                        if let confirmedUsage {
                            let confirmed = limit.used(confirmedUsage)
                            Text("確定済み \(confirmed)　残り \(remaining(limit.maximum, confirmed))")
                                .foregroundStyle(.secondary)
                        }
                        Text("\(usageLabel) \(used) / 上限 \(limit.maximum)　残り \(remaining(limit.maximum, used))")
                        if let projected {
                            let next = limit.used(projected)
                            Text("\(projectionLabel) \(next)　残り \(remaining(limit.maximum, next))")
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
            PanelFields(fields: summary.policy.fields)
            if let plan = summary.policy.skillPlan {
                let skillUsage = confirmedUsage ?? summary.usage
                let recorded = skillUsage.skillProgress
                ForEach(plan.goals.keys.sorted(), id: \.self) { slot in
                    let goal = plan.goals[slot, default: 0]
                    let level = skillUsage.locked.contains(slot) ? "未解放" : (recorded[slot].map { "Lv.\($0)" } ?? "未記録")
                    LabeledContent("スキル枠 \(slot)", value: "\(level) / 目標 Lv.\(goal)")
                    if let shortage = skillUsage.shortages[slot] {
                        LabeledContent("素材不足で見送り", value: shortage.material)
                    } else if let shortage = projected?.shortages[slot] {
                        LabeledContent("見送りの見込み", value: shortage.material)
                    } else if projected?.locked.contains(slot) == true && !skillUsage.locked.contains(slot) {
                        LabeledContent("見送りの見込み", value: "未解放")
                    } else if let next = projected?.skillProgress[slot], next != recorded[slot] {
                        LabeledContent("強化後の見込み", value: "Lv.\(next)")
                    }
                }
            }
            ForEach((confirmedUsage ?? summary.usage).giftRows, id: \.row) { gift in
                LabeledContent("選択済みのプレゼント", value: "\(gift.item) ×\(gift.quantity)（\(gift.row)）")
            }
            if let stage = (confirmedUsage ?? summary.usage).ceBase {
                Text("選択済みのベース礼装").font(.headline)
                PanelFields(fields: stage.base.fields)
                LabeledContent("素材一覧", value: stage.materialsOpen ? "確認済み" : "移動前")
            }
            if let inventory = (confirmedUsage ?? summary.usage).materialInventory {
                if let page = inventory.page {
                    LabeledContent("素材ページ", value: String(page))
                }
                if !inventory.selected.isEmpty {
                    Text("選択済みの素材").font(.headline)
                }
                ForEach(inventory.selected.keys.sorted(), id: \.self) { slot in
                    if let material = inventory.selected[slot] {
                        PanelMaterialDetails(material: material, quantityLabel: "選択")
                    }
                }
            }
            if let staged = (confirmedUsage ?? summary.usage).staged {
                Text("選択済みの素材").font(.headline)
                PanelMaterialDetails(material: staged.material, quantityLabel: "選択")
                LabeledContent("選択時のレベル / 上限", value: "\(staged.current) / \(staged.levelCap)")
            }
            if let planned = projected?.staged, planned != summary.usage.staged {
                LabeledContent("選択予定", value: "\(planned.material.item) ×\(planned.material.quantity)")
            }
            if let dest = summary.usage.redirected {
                LabeledContent("移動先", value: dest.label)
            }
            if let stage = summary.usage.stage, let cap = summary.usage.cap {
                LabeledContent("再臨段階 / レベル上限", value: "\(stage) / \(cap)")
            }
            if let remaining = summary.usage.remainingExp {
                LabeledContent("次のレベルまでの記録値", value: remaining.formatted())
            }
            if let level = summary.usage.level {
                LabeledContent("台帳に記録したレベル", value: level.formatted())
            }
        }
        .monospacedDigit()
        .textSelection(.enabled)
    }

    private func remaining(_ maximum: UInt32, _ used: UInt32) -> UInt32 {
        used < maximum ? maximum - used : 0
    }
}

private struct PanelFields: View {
    let fields: [PanelField]

    var body: some View {
        ForEach(Array(fields.enumerated()), id: \.offset) { _, field in
            LabeledContent(field.label, value: field.value)
        }
    }
}
