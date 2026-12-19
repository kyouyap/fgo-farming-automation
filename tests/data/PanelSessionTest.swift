import Foundation

@main
@MainActor
enum PanelSessionTest {
    static func main() async throws {
        try lotteryResetResponses()
        try cePageResponses()
        try emberResponses()
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let executable = root.appendingPathComponent("target/debug/panel-action")
        try FileManager.default.createDirectory(at: executable.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try fixture.write(to: executable, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: executable.path)
        let fixtures = ["日本語 gift", "daily", "stop", "stale", "bad", "unexpected", "batch", "batch-stop",
                        "batch-wrong-limit", "batch-both-tokens", "batch-no-count", "batch-over-count", "batch-mixed-result",
                        "relocation", "relocation-mixed", "relocation-bad-token", "relocation-bad-geometry",
                        "relocation-same-geometry", "relocation-stale", "relocation-wrong-job", "relocation-reissued",
                        "manual", "manual-bad-receipt", "manual-extra", "manual-wrong-job",
                        "progress-once", "progress-batch", "progress-fail",
                        "material-once", "material-batch", "material-enhance", "material-mismatched-enhance",
                        "material-disabled", "material-protected", "material-selected", "material-bad-projected",
                        "material-false-result", "ascension-return", "ascension-return-once", "ascension-return-wrong-stage",
                        "scroll-once", "scroll-batch-lottery", "scroll-disabled", "scroll-exhausted", "scroll-too-high", "scroll-receivable",
                        "scroll-bad-rows", "scroll-bad-projection", "scroll-before-transfer", "scroll-bad-result",
                        "scroll-lottery-navigation", "changed-lottery", "changed-lottery-nonzero", "changed-material",
                        "changed-material-mismatch",
                        "changed-scroll", "summon-cap", "summon-missing-count", "summon-over-cap", "summon-wrong-result",
                        "checkbox-list", "checkbox-missing", "checkbox-two", "checkbox-duplicate", "checkbox-pick", "checkbox-receive", "checkbox-wrong-row", "checkbox-wrong-total",
                        "checkbox-disabled", "checkbox-wrong-projection",
                        "checkbox-single-batch", "checkbox-single-batch-missing", "checkbox-single-batch-overrun",
                        "mixed-gifts-one-row", "mixed-gifts-one-row-missing",
                        "mixed-gifts", "mixed-gifts-receive", "mixed-gifts-wrong-projection",
                        "mixed-gifts-wrong-result", "mixed-gifts-over-cap", "mixed-gifts-bad-review", "mixed-gifts-bad-capacity",
                        "inventory-add", "inventory-review", "inventory-enhance", "inventory-wrong", "inventory-duplicate",
                        "inventory-blocked", "page-move", "page-bad-destination", "page-extra-action", "page-relocation",
                        "ce-base-pick", "ce-base-open", "ce-base-duplicate", "ce-base-wrong-slot", "ce-base-bad-result",
                        "ce-base-confirm", "ce-base-allowlist", "ce-base-unlisted", "ce-base-copy-missing", "ce-base-copy-slot", "ce-base-copy-level", "ce-base-copy-rarity",
                        "skill-menu", "skill-menu-bad", "skill-menu-bad-suffix", "skill-suffix-final",
                        "skill-locked", "skill-lock-disabled", "skill-lock-false-projection",
                        "skill-once", "skill-batch", "skill-wrong-slot", "skill-wrong-current", "skill-false-projection",
                        "skill-false-result", "skill-relocation", "skill-wrong-relocation",
                        "skill-shortage", "skill-shortage-disabled", "skill-shortage-stock", "skill-shortage-cost",
                        "skill-shortage-slot", "skill-shortage-extra", "skill-shortage-next", "skill-shortage-relocation"]
        for name in fixtures {
            try "fixture: true\n".write(to: root.appendingPathComponent(name + ".yaml"), atomically: true, encoding: .utf8)
        }

        var denied = false
        let session = PanelSession(root: root) { sendsInput in
            sendsInput && denied ? "アクセシビリティを確認してください。" : nil
        }
        let gift = root.appendingPathComponent("日本語 gift.yaml").resolvingSymlinksInPath()
        session.preview()
        session.choose(gift)
        session.preview()
        try await finish(session)
        let first = previewOf(session)
        precondition(first.offer.confirmation.title == "プレゼント受取")
        precondition(first.offer.confirmation.fields.contains { $0.label == "受取対象" && $0.value == "種火" })
        let gifts = first.offer.summary.policy.limits[0]
        precondition(gifts.maximum == 10 && gifts.used(first.offer.summary.usage) == 2 && gifts.used(first.offer.projected) == 5)

        session.requestApproval(first.id)
        session.approve(first.id, reviewed: false)
        precondition(session.approval?.id == first.id)
        session.dismissApproval()
        session.approve(first.id, reviewed: true)
        let afterCancel = try calls(root)
        precondition(afterCancel == [[gift.path]])

        session.preview()
        try await finish(session)
        let second = previewOf(session)
        denied = true
        session.requestApproval(second.id)
        session.approve(second.id, reviewed: true)
        let afterDenial = try calls(root)
        precondition(afterDenial == [[gift.path], [gift.path]])
        guard case .failed(let permission, requiresResult: false) = session.phase else { fatalError("Missing permission error") }
        precondition(permission.contains("アクセシビリティ"))

        denied = false
        session.preview()
        try await finish(session)
        let third = previewOf(session)
        session.requestApproval(third.id)
        session.approve(first.id, reviewed: true)
        precondition(session.approval?.id == third.id)
        session.approve(third.id, reviewed: true)
        session.approve(third.id, reviewed: true)
        try await finish(session)
        guard case .completed(let sent, let summary) = session.phase else { fatalError("Missing confirmed send") }
        precondition(sent.contains("1回送信") && summary.usage.count == 5)
        let afterSend = try calls(root)
        precondition(afterSend.suffix(2) == [[gift.path], [gift.path, "--approve-once", token]])
        precondition(afterSend.filter { $0.contains("--approve-once") }.count == 1)

        session.choose(root.appendingPathComponent("daily.yaml"))
        session.checkResult()
        try await finish(session)
        guard case .completed(let noPending, _) = session.phase else { fatalError("Result check armed a preview") }
        precondition(noPending.contains("未確定の操作はありません") && noPending.contains("3回"))
        session.preview()
        try await finish(session)
        let daily = previewOf(session).offer
        let free = daily.summary.policy.limits.last!
        precondition(daily.confirmation.title.contains("無料") && free.maximum == 1)
        precondition(free.used(daily.summary.usage) == 0 && free.used(daily.projected) == 1)

        session.choose(root.appendingPathComponent("bad.yaml"))
        session.requestApproval(third.id)
        session.preview()
        try await finish(session)
        guard case .failed = session.phase else { fatalError("Malformed response armed a preview") }

        session.choose(root.appendingPathComponent("stop.yaml"))
        session.preview()
        try await finish(session)
        let stop = previewOf(session)
        session.requestApproval(stop.id)
        session.approve(stop.id, reviewed: true)
        try await wait { FileManager.default.fileExists(atPath: root.appendingPathComponent("ready").path) }
        session.choose(gift)
        precondition(session.file?.lastPathComponent == "stop.yaml")
        session.stop()
        try await finish(session)
        guard case .failed(let stopped, requiresResult: true) = session.phase else { fatalError("Missing uncertain stop") }
        precondition(stopped.contains("停止") && !session.canPreview)
        session.approve(stop.id, reviewed: true)
        session.preview()

        let restarted = PanelSession(root: root, permissionIssue: { _ in nil })
        restarted.choose(stop.file)
        restarted.checkResult()
        try await finish(restarted)
        guard case .completed(let settled, _) = restarted.phase else { fatalError("Missing result-only completion") }
        precondition(settled.contains("未確定だった操作の結果を確認"))
        let afterRecovery = try calls(root)
        precondition(afterRecovery.suffix(2) == [[stop.file.path, "--approve-once", token], [stop.file.path, "--check-result"]])

        session.choose(root.appendingPathComponent("stale.yaml"))
        session.preview()
        try await finish(session)
        let stale = previewOf(session)
        session.requestApproval(stale.id)
        session.approve(stale.id, reviewed: true)
        try await finish(session)
        guard case .failed(let mismatch, requiresResult: true) = session.phase else { fatalError("Missing stale failure") }
        precondition(mismatch.contains("画面・設定・記録と一致しません") && !session.canPreview)
        session.checkResult()
        try await finish(session)
        precondition(session.canPreview)
        let afterStale = try calls(root)
        precondition(afterStale.suffix(2) == [[stale.file.path, "--approve-once", token], [stale.file.path, "--check-result"]])

        session.choose(root.appendingPathComponent("unexpected.yaml"))
        session.checkResult()
        try await finish(session)
        guard case .failed = session.phase else { fatalError("Read-only action reported a send") }

        print("確認表示・明示承認・1回送信・中止・権限・不正応答・照合値不一致・再起動後の結果照合を確認")
        try await verifyBatch(root)
        print("連続実行の明示承認・上限と承認の照合・結果件数・停止後の結果照合を確認")
        try await verifyRelocation(root)
        print("ウィンドウ変更時の画面情報と操作の表示・明示確認・読み取り専用の結果照合を確認")
        try await verifyProgress(root)
        print("終了前の進捗・確定済みと予約込みの予算・操作エラーの表示を確認")
        try await verifyManualClose(root)
        try await verifyMaterialSelection(root)
        print("素材選択の承認・選択後の予算・強化との分離・矛盾する応答の停止を確認")
        try await verifyAscensionReturn(root)
        print("再臨確定後に戻れなかった場合の停止表示と再送なしを確認")
        try await verifyGiftScrolling(root)
        try await verifyPendingNavigation(root)
        print("一覧スクロールの個別承認と上限、画面移動後の未確定操作と実行承認の分離を確認")
        try await verifySummonLimit(root)
        print("フレンドポイント召喚の操作数・枚数・消費ポイント・予約済み回数を確認")
        try await verifyCheckboxGift(root)
        try await verifySingleRowGiftBatches(root)
        try await verifyMixedGifts(root)
        print("プレゼントの単一選択と受取、選択行と予算の一致を確認")
        try await verifyMultipleMaterials(root)
        try await verifyMaterialPages(root)
        print("複数素材の選択と強化確認への移動、素材・レベルの照合を確認")
        try await verifyCEBase(root)
        print("ベース礼装と同名素材の別枠、素材一覧への移動前後、利用量の整合性を確認")
        try await verifySkillGoals(root)
        print("スキル枠の目標と共有予算、確定結果、移動後の結果照合を確認")
        try await verifySkillShortages(root)
        print("素材不足の個別承認、見送り後の枠選択と結果照合を確認")
    }

    private static func verifyAscensionReturn(_ root: URL) async throws {
        for name in ["ascension-return", "ascension-return-once", "ascension-return-wrong-stage"] {
            let session = PanelSession(root: root) { _ in nil }
            let run: PanelRun = name.hasSuffix("once") ? .once : .batch(2)
            let file = root.appendingPathComponent(name + ".yaml")
            let previousCalls = try calls(root).count
            session.choose(file)
            session.setRun(run)
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            try await finish(session)
            if name == "ascension-return" {
                guard case .completed(let message, let summary) = session.phase else {
                    fatalError("Missing verified ascension stop")
                }
                precondition(summary.ascensionReturnUnverified && summary.usage.stage == 2)
                precondition(message.contains("再臨の結果を確認") && message.contains("復帰を確認できなかった"))
                precondition(message.contains("自動で再試行しません"))
            } else {
                guard case .failed(_, requiresResult: true) = session.phase else {
                    fatalError("Accepted a false ascension return outcome")
                }
            }
            let sent = Array(try calls(root).dropFirst(previousCalls))
            precondition(sent == [[file.path] + run.previewArguments,
                                  [file.path] + run.executionArguments(token: preview.offer.token)])
        }
    }

    private static func verifySkillGoals(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        session.choose(root.appendingPathComponent("skill-menu.yaml"))
        session.setRun(.once)
        session.preview()
        try await finish(session)
        let selection = previewOf(session)
        precondition(selection.offer.confirmation.skillMenu?.slot == 2)
        session.requestApproval(selection.id)
        session.approve(selection.id, reviewed: true)
        try await finish(session)
        guard case .completed(_, let selected) = session.phase else { fatalError("Missing skill selection") }
        precondition(selected.usage.spent == 40 && selected.usage.skillProgress == [1: 9, 2: 6, 3: 9])
        session.choose(root.appendingPathComponent("skill-locked.yaml"))
        session.preview()
        try await finish(session)
        let skipLock = previewOf(session)
        precondition(skipLock.offer.confirmation.skillMenu?.locked == [1])
        precondition(skipLock.offer.projected.locked == [1] && skipLock.offer.projected.skillProgress == [2: 6, 3: 9])
        session.requestApproval(skipLock.id)
        session.approve(skipLock.id, reviewed: true)
        try await finish(session)
        guard case .completed(_, let skipped) = session.phase else { fatalError("Missing locked skill projection") }
        precondition(skipped.usage.spent == 0 && skipped.usage.locked == [1])

        for name in ["skill-menu-bad", "skill-menu-bad-suffix", "skill-wrong-slot", "skill-wrong-current",
                     "skill-false-projection", "skill-lock-disabled", "skill-lock-false-projection"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Invalid skill preview armed approval") }
        }
        for name in ["skill-once", "skill-batch", "skill-false-result"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(name == "skill-batch" ? .batch(3) : .once)
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            precondition(preview.offer.summary.usage.skillProgress == [1: 9, 2: 6])
            precondition(preview.offer.projected.skillProgress == [1: 9, 2: 7])
            precondition(preview.offer.summary.policy.limits[0].used(preview.offer.projected) == 60)
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            try await finish(session)
            if name == "skill-false-result" {
                guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Wrong skill result accepted") }
            } else {
                guard case .completed(let message, let summary) = session.phase else { fatalError("No skill result") }
                precondition(message.contains("スキル枠 3") && summary.usage.skillProgress[2] == (name == "skill-batch" ? 8 : 7))
            }
        }
        session.choose(root.appendingPathComponent("skill-suffix-final.yaml"))
        session.preview()
        try await finish(session)
        let final = previewOf(session)
        session.requestApproval(final.id)
        session.approve(final.id, reviewed: true)
        try await finish(session)
        guard case .completed(let message, let allGoals) = session.phase else { fatalError("No final skill result") }
        precondition(message.contains("目標に到達") && allGoals.usage.skillProgress == [1: 9, 2: 7, 3: 9])
        session.choose(root.appendingPathComponent("skill-wrong-relocation.yaml"))
        session.checkResult()
        try await finish(session)
        guard case .failed = session.phase else { fatalError("Wrong skill accepted for relocation") }
        session.choose(root.appendingPathComponent("skill-relocation.yaml"))
        session.checkResult()
        try await finish(session)
        guard case .relocation(let relocation) = session.phase else { fatalError("Valid skill relocation was not offered") }
        session.reviewRelocation(relocation.id)
        session.acceptRelocation(relocation.id, attested: true)
        try await finish(session)
        guard case .completed(_, let settled) = session.phase else { fatalError("Skill result was not recovered") }
        precondition(settled.usage.skillProgress == [1: 9, 2: 7, 3: 9] && settled.usage.spent == 60)
    }

    private static func verifySkillShortages(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for name in ["disabled", "stock", "cost", "slot"] {
            session.choose(root.appendingPathComponent("skill-shortage-" + name + ".yaml"))
            session.setRun(.once)
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Invalid shortage armed approval") }
        }

        for (name, run) in [("skill-shortage", PanelRun.once), ("skill-shortage", .batch(3)), ("skill-shortage-extra", .batch(3))] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(run)
            session.preview()
            try await finish(session)
            let offer = previewOf(session)
            precondition(offer.offer.confirmation.skillSkip?.slot == 2)
            precondition(offer.offer.projected.shortages[2]?.stock == 0)
            precondition(offer.offer.projected.spent == offer.offer.summary.usage.spent)
            session.requestApproval(offer.id)
            session.approve(offer.id, reviewed: true)
            try await finish(session)
            if name == "skill-shortage-extra" {
                guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Extra action after a shortage skip") }
            } else {
                guard case .completed(let message, let summary) = session.phase else { fatalError("Missing shortage outcome") }
                precondition(message.contains("素材不足") && message.contains("スキル枠 3"))
                precondition(summary.usage.shortages[2]?.material == "石" && summary.usage.skillProgress[2] == 6)
            }
        }

        session.choose(root.appendingPathComponent("skill-shortage-next.yaml"))
        session.setRun(.once)
        session.preview()
        try await finish(session)
        let next = previewOf(session)
        precondition(next.offer.confirmation.skillMenu?.slot == 3 && next.offer.projected.shortages[2]?.stock == 0)
        session.requestApproval(next.id)
        session.approve(next.id, reviewed: true)
        try await finish(session)
        guard case .completed(_, let selected) = session.phase else { fatalError("Missing next skill selection") }
        precondition(selected.usage.skillProgress == [1: 9, 2: 6, 3: 7])

        session.choose(root.appendingPathComponent("skill-shortage-relocation.yaml"))
        session.checkResult()
        try await finish(session)
        guard case .relocation(let relocation) = session.phase else { fatalError("Missing shortage relocation") }
        session.reviewRelocation(relocation.id)
        session.acceptRelocation(relocation.id, attested: true)
        try await finish(session)
        guard case .completed(_, let settled) = session.phase else { fatalError("Unreconciled shortage") }
        precondition(settled.usage.shortages[2]?.stock == 0 && settled.usage.spent == 40)
    }

    private static func verifyCEBase(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for name in ["ce-base-pick", "ce-base-open", "ce-base-allowlist"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            let review = previewOf(session)
            guard let stage = review.offer.projected.ceBase else { fatalError("Missing CE base projection") }
            precondition(stage.base.slot == "base-row" && stage.base.duplicateSlot == "duplicate-row")
            precondition(stage.materialsOpen == (name == "ce-base-open"))
            if name == "ce-base-allowlist" {
                precondition(review.offer.summary.policy.ceBaseIDs == ["fixture", "alternate"] && stage.base.item == "alternate")
            }
            precondition(review.offer.projected.spent == review.offer.summary.usage.spent)
            session.requestApproval(review.id)
            session.approve(review.id, reviewed: true)
            try await finish(session)
            guard case .completed(_, let summary) = session.phase else { fatalError("CE base action not confirmed") }
            precondition(summary.usage.ceBase == stage)
        }
        session.choose(root.appendingPathComponent("ce-base-confirm.yaml"))
        session.preview()
        try await finish(session)
        let confirmation = previewOf(session)
        let material = confirmation.offer.confirmation.materials[0]
        precondition(material.copy?.slotId == "duplicate-row" && material.copy?.level == 1 && material.copy?.rarity == 2)
        session.requestApproval(confirmation.id)
        session.approve(confirmation.id, reviewed: true)
        try await finish(session)
        guard case .completed(_, let summary) = session.phase else { fatalError("CE enhancement did not complete") }
        precondition(summary.usage.spent == 90 && summary.usage.ceBase == nil)
        for name in ["ce-base-duplicate", "ce-base-wrong-slot", "ce-base-unlisted", "ce-base-copy-missing",
                     "ce-base-copy-slot", "ce-base-copy-level", "ce-base-copy-rarity"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Invalid CE selection armed approval") }
        }
        session.choose(root.appendingPathComponent("ce-base-bad-result.yaml"))
        session.preview()
        try await finish(session)
        let wrong = previewOf(session)
        session.requestApproval(wrong.id)
        session.approve(wrong.id, reviewed: true)
        try await finish(session)
        guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Invalid CE result accepted") }
    }

    private static func verifyMultipleMaterials(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for name in ["inventory-add", "inventory-review", "inventory-enhance"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            let review = previewOf(session)
            precondition(review.offer.summary.policy.maxPickMaterials == 2)
            if name == "inventory-add" {
                precondition(review.offer.selectsMaterialOnly && review.offer.projected.materialInventory?.selected.count == 2)
            } else if name == "inventory-review" {
                precondition(review.offer.summary.usage.materialInventory == review.offer.projected.materialInventory)
            } else {
                precondition(review.offer.projected.materialInventory == nil && review.offer.projected.spent == 90)
            }
            session.requestApproval(review.id)
            session.approve(review.id, reviewed: true)
            try await finish(session)
            guard case .completed(_, let summary) = session.phase else { fatalError("Inventory result not confirmed") }
            precondition(summary.usage == review.offer.projected)
        }
        session.choose(root.appendingPathComponent("inventory-blocked.yaml"))
        session.checkResult()
        try await finish(session)
        guard case .completed(let message, let blocked) = session.phase else { fatalError("Blocked review was not reported") }
        precondition(message.contains("消費は承認できません"))
        precondition(blocked.usage.spent == 0 && blocked.usage.materialInventory?.selected.count == 2)
        for name in ["inventory-wrong", "inventory-duplicate"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Invalid material inventory armed approval") }
            precondition(session.approval == nil)
        }
    }

    private static func verifyMaterialPages(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for name in ["page-move", "page-extra-action"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(.batch(4))
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            precondition(preview.offer.confirmation.movesMaterialPage)
            precondition(preview.offer.projected.materialInventory?.page == 2)
            precondition(preview.offer.projected.materialInventory?.selected.isEmpty == true)
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            try await finish(session)
            if name == "page-extra-action" {
                guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Extra page action was accepted") }
            } else {
                guard case .completed(let message, let summary) = session.phase else { fatalError("Material page was not confirmed") }
                precondition(message.contains("ページを移動") && summary.usage == preview.offer.projected)
            }
        }
        session.choose(root.appendingPathComponent("page-bad-destination.yaml"))
        session.preview()
        try await finish(session)
        guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Skipped page was accepted") }

        session.choose(root.appendingPathComponent("page-relocation.yaml"))
        session.checkResult()
        try await finish(session)
        guard case .relocation(let relocation) = session.phase else { fatalError("Page relocation was not offered") }
        session.reviewRelocation(relocation.id)
        session.acceptRelocation(relocation.id, attested: true)
        try await finish(session)
        guard case .completed(_, let summary) = session.phase else { fatalError("Page relocation did not reconcile") }
        precondition(summary.usage.materialInventory?.page == 2 && summary.usage.materialInventory?.selected.count == 1)
    }

    private static func verifyCheckboxGift(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for (name, selecting) in [("checkbox-pick", true), ("checkbox-receive", false), ("checkbox-two", false)] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            precondition(preview.offer.selectsGiftOnly == selecting)
            precondition(preview.offer.confirmation.checkboxGift?.row == "r1")
            precondition(preview.offer.projected.count == (selecting ? 2 : (name == "checkbox-two" ? 7 : 5)))
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            try await finish(session)
            guard case .completed(let message, let result) = session.phase else { fatalError("Missing checked gift result") }
            precondition(result.usage == preview.offer.projected)
            if selecting { precondition(message.contains("別の承認")) }
        }
        for name in ["checkbox-list", "checkbox-missing"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(.batch(3))
            session.preview()
            try await finish(session)
            if name == "checkbox-list" {
                precondition(previewOf(session).offer.confirmation.giftPlan.map(\.row) == ["r1", "r2"])
            } else {
                guard case .failed = session.phase else { fatalError("Accepted missing gift plan") }
            }
        }
        session.setRun(.once)
        for name in ["checkbox-duplicate", "checkbox-wrong-row", "checkbox-wrong-total", "checkbox-disabled", "checkbox-wrong-projection"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Accepted an invalid checked gift") }
            precondition(session.approval == nil)
        }
    }

    private static func verifySingleRowGiftBatches(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for name in ["checkbox-single-batch", "mixed-gifts-one-row", "checkbox-single-batch-overrun"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(.batch(4))
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            precondition(preview.offer.confirmation.giftPlan.map(\.row) == ["r1"])
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            try await finish(session)
            if name == "checkbox-single-batch-overrun" {
                guard case .failed(_, requiresResult: true) = session.phase else {
                    fatalError("Completed an operation outside the approved gift plan")
                }
            } else {
                guard case .completed(_, let result) = session.phase else { fatalError("Approved gift was not received") }
                precondition(result.usage.count == 5 && result.usage.giftRows.isEmpty)
            }
        }
        for name in ["checkbox-single-batch-missing", "mixed-gifts-one-row-missing"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(.batch(4))
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Accepted an unbound gift batch") }
            precondition(session.approval == nil)
        }
    }

    private static func verifyMixedGifts(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for (name, run) in [("mixed-gifts", PanelRun.batch(3)), ("mixed-gifts-receive", .once),
                            ("mixed-gifts-wrong-result", .batch(3))] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(run)
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            precondition(preview.offer.summary.policy.usesMixedGifts)
            precondition(preview.offer.summary.usage.giftItemCounts == ["gold_xp": 2, "silver_xp": 1])
            if run != .once {
                precondition(preview.offer.confirmation.giftPlan.map(\.item) == ["silver_xp", "gold_xp"])
                let shown = preview.offer.giftReview?.fields ?? []
                for (label, value) in [("この頁を受け取った後の空き枠", "0 / 現在 7"), ("対象外 r9", "fou ×1：受取対象が一致しません"),
                                       ("gold_xp の受取数", "受取済み 2 + この頁の予定 5 / 上限 8（1行 3〜5個）"),
                                       ("未登録の品の行", "1行（受け取りません）")] {
                    precondition(shown.contains(PanelField(label: label, value: value)), "Missing gift review \(label)")
                }
            } else {
                precondition(preview.offer.giftReview == nil)
            }
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            try await finish(session)
            if name == "mixed-gifts-wrong-result" {
                guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Wrong mixed result was accepted") }
            } else {
                guard case .completed(_, let result) = session.phase else { fatalError("Missing mixed gift result") }
                precondition(result.usage.giftItemCounts == ["gold_xp": 7, "silver_xp": 3])
            }
        }

        for (name, run) in [("mixed-gifts-wrong-projection", PanelRun.once), ("mixed-gifts-over-cap", .once),
                            ("mixed-gifts-bad-review", .batch(3)), ("mixed-gifts-bad-capacity", .batch(3))] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(run)
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Invalid mixed gift approval") }
            precondition(session.approval == nil)
        }
    }

    private static func verifySummonLimit(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        session.choose(root.appendingPathComponent("summon-cap.yaml"))
        session.setRun(.batch(3))
        session.preview()
        try await finish(session)
        let preview = previewOf(session)
        let budget = preview.offer.summary.policy.limits
        precondition(budget.map(\.maximum) == [40, 6000, 2, 1])
        precondition(budget.map { $0.used(preview.offer.projected) } == [10, 0, 1, 1])
        session.requestApproval(preview.id)
        session.approve(preview.id, reviewed: true)
        try await wait {
            activeProgress(session)?.event.phase == .verifying && activeProgress(session)?.event.round == 2
        }
        guard let progress = activeProgress(session) else { fatalError("Missing live summon counts") }
        precondition(progress.confirmed.summonCount == 1 && progress.event.usage.summonCount == 2)
        precondition(progress.confirmed.spent == 0 && progress.event.usage.spent == 2000)
        try Data().write(to: root.appendingPathComponent("summon-cap-reserved"))
        try await finish(session)
        guard case .completed(_, let summary) = session.phase else { fatalError("Missing confirmed summons") }
        precondition(summary.usage.summonCount == 2 && summary.usage.count == 20 && summary.usage.spent == 2000)

        for name in ["summon-missing-count", "summon-over-cap"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("An invalid summon budget was approved") }
            precondition(session.approval == nil)
        }

        session.choose(root.appendingPathComponent("summon-wrong-result.yaml"))
        session.preview()
        try await finish(session)
        let once = previewOf(session)
        session.requestApproval(once.id)
        session.approve(once.id, reviewed: true)
        try await finish(session)
        guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Accepted conflicting summon result") }
    }

    private static func verifyGiftScrolling(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for (name, batch) in [("scroll-once", false), ("scroll-batch-lottery", true)] {
            let file = root.appendingPathComponent(name + ".yaml")
            session.choose(file)
            if batch { session.setRun(.batch(2)) }
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            let offer = preview.offer
            precondition(offer.confirmation.isGiftScroll && offer.scrollsOnly == !batch)
            precondition(offer.confirmation.fields.contains { $0.label.contains("r3") && $0.value == "種火 ×9" })
            guard let scroll = offer.summary.policy.limits.last else { fatalError("Missing scroll limit") }
            precondition(scroll.maximum == 2 && scroll.used(offer.summary.usage) == 0 && scroll.used(offer.projected) == 1)
            precondition(offer.projected.count == offer.summary.usage.count)
            precondition(offer.projected.received == offer.summary.usage.received)
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            try await finish(session)
            guard case .completed(let message, let summary) = session.phase else { fatalError("Missing scroll confirmation") }
            precondition(summary.usage.scrollCount == 1)
            if batch {
                precondition(summary.usage.received == 6 && message.contains("2回"))
            } else {
                precondition(summary.usage.count == 2 && message.contains("スクロール"))
            }
        }

        for name in ["scroll-disabled", "scroll-exhausted", "scroll-too-high", "scroll-receivable", "scroll-bad-rows",
                     "scroll-bad-projection", "scroll-before-transfer"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Invalid scroll offer: " + name) }
            precondition(session.approval == nil)
        }

        session.choose(root.appendingPathComponent("scroll-bad-result.yaml"))
        session.preview()
        try await finish(session)
        let preview = previewOf(session)
        session.requestApproval(preview.id)
        session.approve(preview.id, reviewed: true)
        try await finish(session)
        guard case .failed(_, requiresResult: true) = session.phase else { fatalError("A single scroll reported a gift receipt") }
    }

    private static func verifyPendingNavigation(_ root: URL) async throws {
        let session = PanelSession(root: root) { sendsInput in
            precondition(!sendsInput, "Relocation must be read-only")
            return nil
        }
        session.choose(root.appendingPathComponent("scroll-lottery-navigation.yaml"))
        session.preview()
        try await finish(session)
        let navigation = previewOf(session).offer
        precondition(navigation.confirmation.isLotteryFull && navigation.summary.usage.received == nil
                     && navigation.projected.received == 0)

        for name in ["changed-lottery", "changed-material", "changed-scroll"] {
            let file = root.appendingPathComponent(name + ".yaml")
            session.choose(file)
            session.preview()
            try await finish(session)
            if name != "changed-scroll" {
                guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Pending action armed a fresh preview") }
            }
            session.checkResult()
            try await finish(session)
            let review = relocationOf(session)
            switch name {
            case "changed-lottery": precondition(review.offer.action.isLotteryFull && review.summary.usage.received == 0)
            case "changed-material": precondition(review.offer.action.materialSelection == review.summary.usage.staged)
            default: precondition(review.offer.action.isGiftScroll && review.summary.usage.scrollCount == 1)
            }
            session.reviewRelocation(review.id)
            session.acceptRelocation(review.id, attested: true)
            try await finish(session)
            guard case .completed(_, let summary) = session.phase else { fatalError("Missing read-only reconciliation") }
            precondition(summary.usage == review.summary.usage)
            let history = try calls(root)
            precondition(history.suffix(2) == [[file.path, "--check-result"],
                                              [file.path, "--check-result", "--accept-relocation", relocationToken]])
        }

        for name in ["changed-lottery-nonzero", "changed-material-mismatch"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.checkResult()
            try await finish(session)
            guard case .failed = session.phase else { fatalError("Accepted mismatched pending state") }
            precondition(session.relocationReview == nil)
        }
    }

    private static func verifyManualClose(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        let file = root.appendingPathComponent("manual.yaml").resolvingSymlinksInPath()
        session.choose(file)
        func show() async throws -> PanelSession.ManualReview {
            session.showPending()
            try await finish(session)
            guard case .manual(let review) = session.phase else { fatalError("Missing pending record") }
            precondition(!review.pending.action.fields.isEmpty)
            return review
        }
        let first = try await show()
        precondition(!session.canPreview && session.canCheckResult)
        let before = try calls(root).count
        session.closePending(first.id, attested: false)
        session.closePending(UUID(), attested: true)
        session.discardPreview()
        guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Kept no pending state") }
        session.closePending(first.id, attested: true)
        let unsent = try calls(root).count
        precondition(unsent == before)

        let second = try await show()
        session.closePending(second.id, attested: true)
        try await finish(session)
        guard case .completed(_, let summary) = session.phase else { fatalError("Record was not closed") }
        precondition(summary.usage == second.summary.usage && session.canPreview)
        let history = try calls(root)
        precondition(history.suffix(2) == [[file.path, "--show-pending"],
                                          [file.path, "--close-pending", String(repeating: "d", count: 64)]])

        for name in ["manual-bad-receipt", "manual-extra"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.showPending()
            try await finish(session)
            guard case .failed = session.phase else { fatalError("Accepted an invalid pending record") }
        }
        session.choose(root.appendingPathComponent("manual-wrong-job.yaml"))
        let other = try await show()
        session.closePending(other.id, attested: true)
        try await finish(session)
        guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Accepted another job") }
        print("結果画面のない記録の表示、確認なしの拒否、予算を戻さない手動終了を確認")
    }

    private static func verifyMaterialSelection(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for name in ["material-once", "material-batch", "material-enhance"] {
            let file = root.appendingPathComponent(name + ".yaml").resolvingSymlinksInPath()
            session.choose(file)
            let batch = name == "material-batch"
            let enhance = name == "material-enhance"
            if batch { session.setRun(.batch(2)) }
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            let offer = preview.offer
            precondition(offer.summary.policy.pickMaterials && offer.selectsMaterialOnly == (!batch && !enhance))
            if enhance {
                precondition(offer.confirmation.isEnhancement && offer.summary.usage.staged?.material.item == "種火")
                precondition(offer.projected.staged == nil && offer.projected.spent == 20)
            } else {
                guard let staged = offer.projected.staged else { fatalError("Missing projected material selection") }
                precondition(offer.confirmation.materialSelection == staged && offer.summary.usage.staged == nil)
                precondition(staged.current == 10 && staged.levelCap == 20 && staged.material.item == "種火")
                precondition(offer.projected.spent == 0 && offer.projected.materials.isEmpty)
            }
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            if batch {
                try await wait {
                    activeProgress(session)?.event.round == 2 && activeProgress(session)?.event.phase == .verifying
                }
                guard let reserved = activeProgress(session) else { fatalError("Missing pending enhancement") }
                precondition(reserved.event.usage.spent == 20 && reserved.event.usage.staged == nil)
                precondition(reserved.confirmed.spent == 0 && reserved.confirmed.staged == offer.projected.staged)
                try Data().write(to: root.appendingPathComponent("material-batch-2"))
            }
            try await finish(session)
            guard case .completed(let message, let summary) = session.phase else { fatalError("Missing material result") }
            if batch || enhance {
                precondition(summary.usage.staged == nil && summary.usage.spent == 20 && summary.usage.materials["種火"] == 1)
            } else {
                precondition(summary.usage.staged == offer.projected.staged && summary.usage.spent == 0)
                precondition(summary.usage.materials.isEmpty && message.contains("別の承認"))
            }
            let history = try calls(root)
            let arguments = batch
                ? [file.path, "--batch-limit", "2", "--approve-batch", batchToken]
                : [file.path, "--approve-once", token]
            precondition(history.last == arguments)
        }

        for name in ["material-disabled", "material-protected", "material-selected", "material-bad-projected", "material-mismatched-enhance"] {
            let file = root.appendingPathComponent(name + ".yaml").resolvingSymlinksInPath()
            session.choose(file)
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Invalid material offer: " + name) }
            let history = try calls(root)
            precondition(session.approval == nil && history.last == [file.path])
        }

        session.choose(root.appendingPathComponent("material-false-result.yaml"))
        session.preview()
        try await finish(session)
        let preview = previewOf(session)
        session.requestApproval(preview.id)
        session.approve(preview.id, reviewed: true)
        try await finish(session)
        guard case .failed(let problem, requiresResult: true) = session.phase else { fatalError("Selection reported unexpected spending") }
        precondition(problem.contains("素材選択の結果") && !session.canPreview)
    }

    private static func verifyProgress(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        for name in ["progress-once", "progress-batch", "progress-fail"] {
            let file = root.appendingPathComponent(name + ".yaml").resolvingSymlinksInPath()
            session.choose(file)
            let batch = name == "progress-batch"
            let limit = batch ? 2 : 1
            if batch { session.setRun(.batch(limit)) }
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)

            try await wait {
                activeProgress(session)?.event.phase == .verifying && activeProgress(session)?.event.round == 1
            }
            guard let reserved = activeProgress(session) else { fatalError("No live progress before release") }
            precondition(session.busy && reserved.event.limit == limit && reserved.event.usage.count == 5)
            precondition(reserved.confirmed.count == 2 && reserved.event.usage.materials["種火"] == 1)
            let firstGate = root.appendingPathComponent(name + "-1")
            try Data().write(to: firstGate)

            if name == "progress-fail" {
                try await finish(session)
                guard case .failed(let message, requiresResult: true) = session.phase else { fatalError("Missing result error") }
                precondition(message.contains("応答を確認できません") && message.contains("診断メッセージ"))
                precondition(!message.contains("FGO_PROGRESS"))
                continue
            }

            let finalProgress: PanelProgress.Stage = batch ? .verifying : .confirmed
            try await wait {
                activeProgress(session)?.event.phase == finalProgress && activeProgress(session)?.event.round == limit
            }
            guard let latest = activeProgress(session) else { fatalError("Missing next live progress") }
            precondition(session.busy && latest.confirmed.count == 5)
            let expected = batch ? 8 : 5
            precondition(latest.event.usage.count == expected)
            let secondGate = root.appendingPathComponent(name + "-2")
            try Data().write(to: secondGate)
            try await finish(session)
            guard case .completed(_, let summary) = session.phase else { fatalError("Missing final result") }
            precondition(summary.usage.count == expected)
            let history = try calls(root)
            precondition(history.last == (batch
                ? [file.path, "--batch-limit", "2", "--approve-batch", batchToken]
                : [file.path, "--approve-once", token]))
        }
    }

    private static func activeProgress(_ session: PanelSession) -> PanelSession.Progress? {
        if case .running(_, _, let progress) = session.phase { return progress }
        return nil
    }

    private static func verifyRelocation(_ root: URL) async throws {
        var requestedPermissions: [Bool] = []
        let session = PanelSession(root: root) { sendsInput in
            requestedPermissions.append(sendsInput)
            return sendsInput ? "端末への入力は禁止" : nil
        }
        let file = root.appendingPathComponent("relocation.yaml").resolvingSymlinksInPath()
        session.choose(file)
        session.setRun(.batch(3))
        session.preview()
        try await finish(session)
        guard case .failed = session.phase else { fatalError("Preview accepted a relocation offer") }

        session.checkResult()
        try await finish(session)
        let first = relocationOf(session)
        precondition(first.offer.previous.window == 20 && first.offer.current.window == 25)
        precondition(first.offer.previous.origin == [-80, 25] && first.offer.current.origin == [16, 40])
        precondition(first.offer.current.pointsSize == [868, 440] && first.offer.current.pixels == [1736, 880])
        precondition(first.offer.current.rect == [0, 0, 1736, 880])
        precondition(first.offer.action.title == "プレゼント受取")
        precondition(first.offer.action.fields.contains { $0.label == "受取対象" && $0.value == "種火" })
        precondition(!session.canPreview && session.approval == nil && session.relocationReview == nil)
        let initial = try calls(root)
        precondition(initial.suffix(2) == [[file.path, "--batch-limit", "3"], [file.path, "--check-result"]])

        session.acceptRelocation(first.id, attested: true)
        session.reviewRelocation(first.id)
        session.acceptRelocation(first.id, attested: false)
        session.approve(first.id, reviewed: true)
        session.choose(root.appendingPathComponent("daily.yaml"))
        session.checkResult()
        precondition(session.relocationReview?.id == first.id && session.file == file)
        session.dismissRelocation()
        session.acceptRelocation(first.id, attested: true)
        precondition(!session.canPreview)
        let afterCancel = try calls(root)
        precondition(afterCancel == initial)

        session.checkResult()
        try await finish(session)
        let second = relocationOf(session)
        session.reviewRelocation(second.id)
        session.acceptRelocation(first.id, attested: true)
        precondition(session.relocationReview?.id == second.id)
        session.acceptRelocation(second.id, attested: true)
        session.acceptRelocation(second.id, attested: true)
        try await finish(session)
        guard case .completed(let checked, let summary) = session.phase else { fatalError("Missing relocated reconciliation") }
        precondition(checked.contains("ウィンドウ変更後") && summary.usage.count == 5)
        precondition(session.canPreview)
        let afterReconcile = try calls(root)
        precondition(afterReconcile.suffix(2) == [[file.path, "--check-result"],
                                                  [file.path, "--check-result", "--accept-relocation", relocationToken]])

        for name in ["relocation-mixed", "relocation-bad-token", "relocation-bad-geometry", "relocation-same-geometry"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.checkResult()
            try await finish(session)
            guard case .failed = session.phase else { fatalError("Accepted an invalid relocation offer") }
            precondition(session.relocationReview == nil)
        }

        for name in ["relocation-stale", "relocation-wrong-job", "relocation-reissued"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.checkResult()
            try await finish(session)
            let review = relocationOf(session)
            session.reviewRelocation(review.id)
            session.acceptRelocation(review.id, attested: true)
            try await finish(session)
            guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Accepted a stale or conflicting response") }
            precondition(!session.canPreview && session.relocationReview == nil)
        }
        precondition(requestedPermissions.allSatisfy { !$0 })
    }

    private static func relocationOf(_ session: PanelSession) -> PanelSession.RelocationReview {
        guard case .relocation(let review) = session.phase else { fatalError("Missing relocation offer") }
        return review
    }

    private static func verifyBatch(_ root: URL) async throws {
        let session = PanelSession(root: root) { _ in nil }
        let batch = root.appendingPathComponent("batch.yaml").resolvingSymlinksInPath()
        session.choose(batch)
        precondition(session.run == .once)
        session.setRun(.batch(1))
        session.setRun(.batch(101))
        precondition(session.run == .once)

        session.setRun(.batch(2))
        session.checkResult()
        try await finish(session)
        guard case .completed = session.phase else { fatalError("Batch selection changed read-only result check") }

        session.preview()
        try await finish(session)
        let replaced = previewOf(session)
        precondition(replaced.offer.run == .batch(2) && replaced.offer.projected.count == 5)
        session.setRun(.batch(3))
        session.requestApproval(replaced.id)
        session.approve(replaced.id, reviewed: true)
        precondition(session.approval == nil)

        session.preview()
        try await finish(session)
        let fresh = previewOf(session)
        session.requestApproval(fresh.id)
        session.setRun(.once)
        session.approve(replaced.id, reviewed: true)
        session.approve(fresh.id, reviewed: false)
        precondition(session.run == .batch(3) && session.approval?.id == fresh.id)
        session.approve(fresh.id, reviewed: true)
        session.approve(fresh.id, reviewed: true)
        try await finish(session)
        guard case .completed(let sent, let summary) = session.phase else { fatalError("Missing batch result") }
        precondition(sent.contains("2回") && sent.contains("上限 3 回") && summary.usage.count == 8)
        let afterBatch = try calls(root)
        precondition(afterBatch.suffix(4) == [
            [batch.path, "--check-result"], [batch.path, "--batch-limit", "2"], [batch.path, "--batch-limit", "3"],
            [batch.path, "--batch-limit", "3", "--approve-batch", batchToken],
        ])

        for name in ["batch-wrong-limit", "batch-both-tokens"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            precondition(session.run == .once)
            session.setRun(.batch(3))
            session.preview()
            try await finish(session)
            guard case .failed(_, requiresResult: false) = session.phase else { fatalError("Invalid offer armed batch approval") }
        }

        for name in ["batch-no-count", "batch-over-count", "batch-mixed-result"] {
            session.choose(root.appendingPathComponent(name + ".yaml"))
            session.setRun(.batch(3))
            session.preview()
            try await finish(session)
            let preview = previewOf(session)
            session.requestApproval(preview.id)
            session.approve(preview.id, reviewed: true)
            try await finish(session)
            guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Accepted an ambiguous batch result") }
            precondition(!session.canPreview)
        }

        session.choose(root.appendingPathComponent("batch-stop.yaml"))
        session.setRun(.batch(2))
        session.preview()
        try await finish(session)
        let stop = previewOf(session)
        session.requestApproval(stop.id)
        session.approve(stop.id, reviewed: true)
        try await wait { FileManager.default.fileExists(atPath: root.appendingPathComponent("batch-ready").path) }
        session.stop()
        try await finish(session)
        guard case .failed(_, requiresResult: true) = session.phase else { fatalError("Missing uncertain batch stop") }
        session.setRun(.once)
        session.preview()
        session.approve(stop.id, reviewed: true)
        precondition(!session.canPreview)
        session.checkResult()
        try await finish(session)
        guard case .completed(let checked, _) = session.phase else { fatalError("Missing batch reconciliation") }
        let afterStop = try calls(root)
        precondition(checked.contains("未確定だった操作の結果を確認") && afterStop.suffix(2) == [
            [stop.file.path, "--batch-limit", "2", "--approve-batch", batchToken], [stop.file.path, "--check-result"],
        ])
    }

    private static func wait(_ predicate: () -> Bool) async throws {
        for _ in 0..<500 {
            if predicate() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        fatalError("Fixture timed out")
    }

    private static func finish(_ session: PanelSession) async throws {
        try await wait { !session.busy }
    }

    private static func previewOf(_ session: PanelSession) -> PanelSession.Preview {
        guard case .preview(let preview) = session.phase else { fatalError("Missing fresh preview") }
        return preview
    }

    private static func calls(_ root: URL) throws -> [[String]] {
        let lines = try String(contentsOf: root.appendingPathComponent("calls.jsonl"), encoding: .utf8)
        return try lines.split(separator: "\n").map { try JSONDecoder().decode([String].self, from: Data($0.utf8)) }
    }

    private static func emberResponses() throws {
        let target = ["kind": "servant", "id": "base"]
        let policy: [String: Any] = [
            "mode": "enhance", "target": target, "goal": 65, "max_qp": 100,
            "materials": ["ember": 5], "ember_selection": ["max_embers": 2, "allow_minimum": true],
        ]
        let choice: [String: Any] = ["target": target, "mode": "auto_fill", "current": 40, "level_cap": 70, "qp": 90]
        let counters: [String: Any] = ["count": 0, "spent": 0, "resets": 0, "materials": [:]]
        let awaiting = counters.merging(["ember_stage": ["stage": "awaiting_selection", "choice": choice]]) { _, new in new }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        func offer(_ confirmation: [String: Any], _ usage: [String: Any], _ projected: [String: Any],
                   policy: [String: Any] = policy) throws -> PanelResponse {
            try decoder.decode(PanelResponse.self, from: JSONSerialization.data(withJSONObject: [
                "job": "ember", "policy": policy, "usage": usage, "confirmation": confirmation,
                "projected": projected, "sent": false, "approve_once": token,
            ]))
        }
        let choose: [String: Any] = ["screen": "choose_embers", "choice": choice]
        guard case .offer = try offer(choose, counters, awaiting) else { fatalError("Missing ember choice offer") }
        let projectedDebit = awaiting.merging(["spent": 1]) { _, new in new }
        let disabled = policy.filter { $0.key != "ember_selection" }
        precondition((try? offer(choose, counters, projectedDebit)) == nil)
        precondition((try? offer(choose, counters, awaiting, policy: disabled)) == nil)

        var enhancement = choice.filter { $0.key != "mode" }
        enhancement.merge(["screen": "enhance", "after": 41, "cost": 10, "selected_total": 1, "selected": [
            ["item": "ember", "quantity": 1, "stock": 3, "protected": false, "equipped": false]
        ]]) { _, new in new }
        let selected = counters.merging(["ember_stage": ["stage": "selected", "confirmation": enhancement]]) { _, new in new }
        let debited = counters.merging(["spent": 10, "materials": ["ember": 1], "level": 41]) { _, new in new }
        guard case .offer = try offer(enhancement, selected, debited) else { fatalError("Missing bound enhancement offer") }
        precondition((try? offer(enhancement, counters, debited)) == nil)
        precondition((try? offer(enhancement, selected, counters)) == nil)
        let changed = enhancement.merging(["qp": 89]) { _, new in new }
        precondition((try? offer(changed, selected, debited)) == nil)
    }

    private static func cePageResponses() throws {
        let target = ["kind": "craft_essence", "id": "base"]
        let policy: [String: Any] = [
            "mode": "enhance", "target": target, "goal": 9, "max_qp": 100,
            "pick_materials": true, "max_pick_materials": 2, "materials": ["base": 1, "fodder": 1],
            "ce_bomb": ["rarity": 2, "max_bases": 1, "select_base": true],
        ]
        let base: [String: Any] = [
            "slot": "first", "duplicate_slot": "same", "item": "base", "level": 1, "rarity": 2,
        ]
        let duplicate: [String: Any] = [
            "item": "base", "quantity": 1, "stock": 2, "protected": false, "equipped": false,
            "copy": ["slot_id": "same", "level": 1, "rarity": 2],
        ]
        let inventory: [String: Any] = [
            "page": 2, "base_slot": "first", "target": target,
            "current": 1, "level_cap": 10, "selected": ["same": duplicate],
        ]
        let counters: [String: Any] = [
            "count": 0, "spent": 0, "resets": 0, "materials": [:],
            "ce_base": ["base": base, "materials_open": true],
        ]
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        func preview(_ previous: [String: Any], destination: Int, returning: Bool) throws -> PanelResponse {
            let projected = previous.merging(["page": destination, "returning": returning]) { _, new in new }
            let usage = counters.merging(["material_inventory": previous]) { _, new in new }
            let next = counters.merging(["material_inventory": projected]) { _, new in new }
            let action: [String: Any] = ["screen": "advance_material_page", "selection": previous, "next_page": destination]
            let output: [String: Any] = [
                "job": "ce-pages", "policy": policy, "usage": usage, "confirmation": action,
                "projected": next, "sent": false, "approve_once": token,
            ]
            return try decoder.decode(PanelResponse.self, from: JSONSerialization.data(withJSONObject: output))
        }
        guard case .offer(let accepted) = try preview(inventory, destination: 1, returning: true) else {
            fatalError("CE return with the bound duplicate was rejected")
        }
        precondition(accepted.projected.materialInventory?.page == 1 && accepted.projected.materialInventory?.returning == true)
        precondition(accepted.projected.materialInventory?.selected.keys.sorted() == ["same"])
        let missingCopy = inventory.merging(["selected": [:]]) { _, new in new }
        let returned = inventory.merging(["page": 1, "returning": true]) { _, new in new }
        for (selection, destination, returning) in [(missingCopy, 1, true), (returned, 2, false), (inventory, 1, false)] {
            do {
                _ = try preview(selection, destination: destination, returning: returning)
                fatalError("An invalid CE page transition produced an approval")
            } catch is DecodingError {}
        }
    }

    private static func lotteryResetResponses() throws {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let policy: [String: Any] = [
            "mode": "lottery", "event": "winter", "first_box": 1, "max_boxes": 2,
            "max_currency": 40, "max_draws": 20,
        ]
        let usage: [String: Any] = ["count": 10, "spent": 20, "resets": 0, "materials": [:]]
        let projection = usage.merging(["resets": 1]) { _, next in next }
        let reset: [String: Any] = [
            "screen": "reset", "event": "winter", "box_number": 1, "remaining": 0, "reset_available": true,
        ]
        let affordable = ["draws": 10, "cost": 20, "currency": 20, "gift_slots": 10]
        func decode(_ draw: Any?, projected: [String: Any] = projection) throws -> PanelResponse {
            var action = reset
            action["next_draw"] = draw
            let output: [String: Any] = [
                "job": "lottery-reset", "policy": policy, "usage": usage, "confirmation": action,
                "projected": projected, "sent": false, "approve_once": token, "opens_dialog": true,
            ]
            return try decoder.decode(PanelResponse.self, from: JSONSerialization.data(withJSONObject: output))
        }
        guard case .offer(let approved) = try decode(affordable) else { fatalError("Missing verified lottery reset") }
        precondition(approved.confirmation.fields.contains { $0.label == "イベント通貨残高" && $0.value == "20" })
        precondition(approved.confirmation.fields.contains { $0.label == "プレゼントの空き枠" && $0.value == "10" })
        precondition(approved.projected.spent == 20 && approved.projected.count == 10 && approved.projected.resets == 1)

        for draw: [String: Int]? in [
            nil,
            affordable.merging(["gift_slots": 0]) { _, new in new },
            affordable.merging(["currency": 19]) { _, new in new },
            affordable.merging(["draws": 11, "gift_slots": 11]) { _, new in new },
            affordable.merging(["cost": 21, "currency": 21]) { _, new in new },
        ] {
            do {
                _ = try decode(draw)
                fatalError("An unverified or unaffordable reset produced an approval")
            } catch is DecodingError {}
        }
        do {
            _ = try decode(affordable, projected: projection.merging(["spent": 21]) { _, new in new })
            fatalError("A reset with a debit produced an approval")
        } catch is DecodingError {}
        let legacy = try decoder.decode(PanelConfirmation.self, from: JSONSerialization.data(withJSONObject: reset))
        precondition(legacy.resetsLottery)
        print("Lottery reset requires a funded next draw while retaining legacy receipt decoding")
    }

    private static let token = String(repeating: "a", count: 64)
    private static let batchToken = String(repeating: "b", count: 64)
    private static let relocationToken = String(repeating: "c", count: 64)

    private static let fixture = #"""
        #!/usr/bin/python3
        import json
        import os
        import pathlib
        import signal
        import sys
        import time

        args = sys.argv[1:]
        path = pathlib.Path(args[0])
        assert path.is_file()
        with open("calls.jsonl", "a") as log:
            log.write(json.dumps(args) + "\n")

        batch = args[1:2] == ["--batch-limit"]
        limit = int(args[2]) if batch else 1
        token_args = args[3:] if batch else args[1:]
        token = ("b" if batch else "a") * 64
        check = token_args[:1] == ["--check-result"]
        accept = check and len(token_args) > 1
        if accept:
            assert token_args == ["--check-result", "--accept-relocation", "c" * 64]
        manual = token_args[:1] in (["--show-pending"], ["--close-pending"])
        approved = bool(token_args) and not check and not manual
        assert os.environ.get("FGO_PANEL_PROGRESS") == ("1" if approved else None)
        if approved:
            assert token_args == ["--approve-batch" if batch else "--approve-once", token]
            print("fixture diagnostic", file=sys.stderr)
        if path.stem == "bad":
            print("{broken")
            sys.exit()
        usage = dict(count=2, spent=0, resets=0, level=None, materials={})
        policy = dict(mode="gifts", item="種火", max_stack=4, max_total=10)
        confirmation = dict(screen="gift", row="row1", item="種火", quantity=3, free_slots=9)
        projected = dict(usage, count=5)
        if manual:
            response = dict(job="fixture", policy=policy, usage=projected, sent=False)
            if token_args == ["--show-pending"]:
                receipt = "short" if path.stem == "manual-bad-receipt" else "d" * 64
                response["pending"] = dict(receipt=receipt, action=confirmation)
                if path.stem == "manual-extra":
                    response["approve_once"] = token
            else:
                assert token_args == ["--close-pending", "d" * 64]
                response.update(confirmed=True, closed_by_hand=True)
                if path.stem == "manual-wrong-job":
                    response["job"] = "other"
            print(json.dumps(response))
            sys.exit()
        if path.stem.startswith("ascension-return"):
            target = dict(kind="servant", id="fixture")
            policy = dict(mode="enhance", goal=70, target=target, ascend_to=2,
                          max_qp=120, materials={"piece": 1})
            usage = dict(usage, count=0, level=60, stage=1, cap=60)
            projected = dict(usage, spent=90, stage=2, cap=70, materials={"piece": 1})
            confirmation = dict(screen="ascend", target=target, current=60, level_cap=60, stage=1,
                                next_cap=70, selected_total=1, cost=90, qp=100,
                                selected=[dict(item="piece", quantity=1, stock=3, protected=False, equipped=False)])
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if approved:
                if path.stem.endswith("wrong-stage"):
                    projected["stage"] = 1
                response.update(usage=projected, sent=True, confirmed=True, completed=1,
                                ascension_return_unverified=True)
            else:
                response.update(confirmation=confirmation, projected=projected)
                response.update(dict(approve_batch=token, batch_limit=limit) if batch else dict(approve_once=token))
            print(json.dumps(response))
            sys.exit()
        if path.stem.startswith("skill-"):
            name = path.stem
            policy = dict(mode="skill_upgrade", servant="fixture", skill_goals={1: 9, 2: 8 if batch else 7, 3: 9},
                          max_qp=100, materials={"石": 6})
            usage = dict(usage, count=0, spent=40, materials={"石": 2}, skill_levels={1: 9, 2: 6})
            if name.startswith("skill-shortage"):
                policy["skip_material_shortages"] = name != "skill-shortage-disabled"
                shortage = dict(material="石", required=2, stock=2 if name == "skill-shortage-stock" else 0)
                confirmation = dict(screen="skip_skill_shortage", servant="fixture",
                                    slot=3 if name == "skill-shortage-slot" else 2, current=6, shortage=shortage)
                projected = dict(usage, skill_shortages={2: shortage}, spent=41 if name == "skill-shortage-cost" else 40)
                if name == "skill-shortage-next":
                    usage["skill_shortages"] = {2: shortage}
                    confirmation = dict(screen="open_skill", servant="fixture", slot=3, levels=[9,6,7])
                    projected = dict(usage, skill_levels={1: 9, 2: 6, 3: 7})
                response = dict(job="fixture", policy=policy, usage=usage, sent=False)
                if check:
                    response["usage"] = projected
                    if accept:
                        response["confirmed"] = True
                    else:
                        previous = dict(window=20, origin=[-80, 25], points_size=[868, 440], pixels=[868, 440], rect=[0, 0, 868, 440])
                        response["relocation"] = dict(token="c"*64, previous=previous,
                                                      current=dict(previous, window=25), action=confirmation)
                elif approved:
                    response.update(usage=projected, sent=True, confirmed=True, completed=2 if name == "skill-shortage-extra" else 1)
                else:
                    response.update(confirmation=confirmation, projected=projected)
                    if batch:
                        response.update(approve_batch=token, batch_limit=limit)
                    else:
                        response["approve_once"] = token
                print(json.dumps(response))
                sys.exit()
            if name in ("skill-locked", "skill-lock-disabled", "skill-lock-false-projection"):
                policy["skip_locked_skills"] = name != "skill-lock-disabled"
                usage = dict(count=0, spent=0, resets=0, level=None, materials={})
                projected = dict(usage, skill_levels={2:6,3:9},
                                 locked_skills=[1] if name != "skill-lock-false-projection" else [])
                confirmation = dict(screen="open_skill", servant="fixture", slot=2, levels=[None,6,9], locked_skills=[1])
                response = dict(job="fixture", policy=policy, usage=usage, sent=False)
                if approved:
                    response.update(usage=projected, sent=True, confirmed=True, completed=1)
                else:
                    response.update(confirmation=confirmation, projected=projected, approve_once=token)
                print(json.dumps(response))
                sys.exit()
            if name in ("skill-menu", "skill-menu-bad", "skill-menu-bad-suffix"):
                usage["skill_levels"] = {}
                third = 5 if name == "skill-menu-bad-suffix" else 9
                projected = dict(usage, spent=41 if name == "skill-menu-bad" else 40, skill_levels={1:9,2:6,3:third})
                confirmation = dict(screen="open_skill", servant="fixture", slot=2, levels=[9,6,third])
                response = dict(job="fixture", policy=policy, usage=usage, sent=False)
                if approved:
                    response.update(usage=projected, sent=True, confirmed=True, completed=1)
                else:
                    response.update(confirmation=confirmation, projected=projected, approve_once=token)
                print(json.dumps(response))
                sys.exit()
            material = dict(item="石", quantity=1, stock=7, protected=False, equipped=False)
            slot = 3 if name in ("skill-wrong-slot", "skill-wrong-relocation") else 2
            current = 5 if name == "skill-wrong-current" else 6
            confirmation = dict(screen="enhance", target=dict(kind="skill", id="fixture", slot=slot),
                                current=current, after=current+1, level_cap=10, qp=100, cost=20,
                                selected_total=1, selected=[material])
            projected = dict(usage, spent=59 if name == "skill-false-projection" else 60,
                             materials={"石": 3}, skill_levels={1: 9, 2: 7})
            if name in ("skill-suffix-final", "skill-relocation"):
                usage["skill_levels"][3] = projected["skill_levels"][3] = 9
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if check:
                response["usage"] = projected
                if accept:
                    response["confirmed"] = True
                else:
                    previous = dict(window=20, origin=[-80, 25], points_size=[868, 440], pixels=[868, 440], rect=[0, 0, 868, 440])
                    moved = dict(previous, window=25, origin=[16, 40])
                    response["relocation"] = dict(token="c"*64, previous=previous, current=moved, action=confirmation)
            elif approved:
                result = projected
                if batch:
                    result = dict(projected, spent=80, materials={"石": 4}, skill_levels={1: 9, 2: 8})
                if name == "skill-false-result":
                    result = dict(projected, skill_levels={1: 10, 2: 7})
                response.update(usage=result, sent=True, confirmed=True, completed=2 if batch else 1)
            else:
                response.update(confirmation=confirmation, projected=projected)
                if batch:
                    response.update(approve_batch=token, batch_limit=limit)
                else:
                    response["approve_once"] = token
            print(json.dumps(response))
            sys.exit()
        if path.stem.startswith("ce-base-"):
            name = path.stem
            target = dict(kind="craft_essence", id="fixture")
            base = dict(slot="base-row", duplicate_slot="base-row" if name == "ce-base-duplicate" else "duplicate-row",
                        item="fixture", level=1, rarity=2)
            policy = dict(mode="enhance", target=target, goal=9, max_qp=100, pick_materials=True,
                          max_pick_materials=2, materials={"fixture": 1, "種火": 1},
                          ce_bomb=dict(select_base=True, max_bases=1, rarity=2))
            if name in ("ce-base-allowlist", "ce-base-unlisted"):
                policy["ce_bomb"]["base_ids"] = ["fixture", "alternate"]
                policy["materials"]["alternate"] = 1
                policy["ce_bomb"]["max_bases"] = 2
                usage = dict(usage, count=1, used_ce_slots=["prior-base", "prior-duplicate"])
                base["item"] = "alternate" if name == "ce-base-allowlist" else "unknown"
            stage = dict(base=base, materials_open=False)
            if name in ("ce-base-open", "ce-base-wrong-slot"):
                usage = dict(usage, ce_base=stage)
                confirmation = dict(screen="open_ce_materials", base_slot="wrong" if name == "ce-base-wrong-slot" else "base-row",
                                    target=target, level=1, rarity=2, selected_total=0)
                projected = dict(usage, ce_base=dict(stage, materials_open=True))
            elif name == "ce-base-confirm" or name.startswith("ce-base-copy-"):
                copy = dict(slot_id="duplicate-row", level=1, rarity=2)
                material = dict(item="fixture", stock=3, quantity=1, equipped=False, protected=False,
                                copy=copy)
                inventory = dict(base_slot="base-row", target=target, current=1, level_cap=10,
                                 selected={"duplicate-row": material})
                usage = dict(usage, count=0, ce_base=dict(stage, materials_open=True), material_inventory=inventory)
                candidate = dict(material, copy=dict(copy))
                if name == "ce-base-copy-missing":
                    del candidate["copy"]
                elif name == "ce-base-copy-slot":
                    candidate["copy"]["slot_id"] = "another-copy"
                elif name == "ce-base-copy-level":
                    candidate["copy"]["level"] = 3
                elif name == "ce-base-copy-rarity":
                    candidate["copy"]["rarity"] = 1
                confirmation = dict(screen="enhance", target=target, current=1, after=9, level_cap=10,
                                    qp=100, cost=90, selected_total=1, selected=[candidate],
                                    ce_bomb=dict(base_slot="base-row", base_rarity=2, duplicate_id="fixture",
                                                 duplicate_level=1, duplicate_rarity=2))
                projected = dict(usage, spent=90, materials={"fixture": 1}, count=1, level=9)
                del projected["ce_base"], projected["material_inventory"]
            else:
                confirmation = dict(screen="select_ce_base", base=base)
                projected = dict(usage, ce_base=stage)
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if approved:
                changed = dict(projected, spent=10) if name == "ce-base-bad-result" else projected
                response.update(usage=changed, sent=True, confirmed=True, completed=1)
            else:
                response.update(confirmation=confirmation, projected=projected, approve_once=token)
            print(json.dumps(response))
            sys.exit()

        if path.stem.startswith("page-"):
            name = path.stem
            target = dict(kind="servant", id="fixture")
            policy = dict(mode="enhance", target=target, goal=9, max_qp=100, pick_materials=True,
                          max_pick_materials=2, materials={"種火": 1})
            prior = dict(target=target, current=8, level_cap=10, selected={}, page=1)
            if name == "page-relocation":
                prior["selected"] = dict(first=dict(item="種火", stock=3, quantity=1, equipped=False, protected=False))
            usage = dict(count=0, spent=0, resets=0, level=None, materials={})
            projected = dict(usage, material_inventory=dict(prior, page=2))
            confirmation = dict(screen="advance_material_page", selection=prior,
                                next_page=3 if name == "page-bad-destination" else 2)
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if check:
                assert name == "page-relocation"
                response["usage"] = projected
                if accept:
                    response["confirmed"] = True
                else:
                    previous = dict(window=20, origin=[-80, 25], points_size=[868, 440], pixels=[868, 440], rect=[0, 0, 868, 440])
                    response["relocation"] = dict(token="c"*64, previous=previous,
                                                  current=dict(previous, window=25), action=confirmation)
            elif approved:
                response.update(usage=projected, sent=True, confirmed=True, completed=2 if name == "page-extra-action" else 1)
            else:
                response.update(confirmation=confirmation, projected=projected)
                if batch:
                    response.update(approve_batch=token, batch_limit=limit)
                else:
                    response["approve_once"] = token
            print(json.dumps(response))
            sys.exit()

        if path.stem.startswith("inventory-"):
            name = path.stem
            target = dict(kind="servant", id="fixture")
            first = dict(item="種火", stock=3, quantity=1, equipped=False, protected=False)
            second = dict(first, item="フォウ")
            policy = dict(mode="enhance", target=target, goal=9, max_qp=100, pick_materials=True,
                          max_pick_materials=2, materials={"種火": 1, "フォウ": 1})
            selection = dict(target=target, current=8, level_cap=10, selected=dict(first=first, second=second))
            if name in ("inventory-add", "inventory-duplicate"):
                prior = dict(selection, selected=dict(first=first))
                usage["material_inventory"] = prior
                key = "first" if name == "inventory-duplicate" else "second"
                confirmation = dict(screen="select_material", selection=prior, slot=key, material=second)
                projected = dict(usage, material_inventory=selection)
            elif name in ("inventory-review", "inventory-blocked"):
                usage["material_inventory"] = selection
                if name == "inventory-blocked":
                    assert check and not approved
                    print(json.dumps(dict(job="fixture", policy=policy, usage=usage, sent=False,
                                          confirmed=True, review_blocked=True)))
                    sys.exit()
                confirmation = dict(screen="review_materials", selection=selection, projection=dict(level=9, qp=90))
                projected = usage
            else:
                projected = dict(usage, count=2, spent=90, materials={"種火": 1, "フォウ": 1})
                usage["material_inventory"] = selection
                confirmation = dict(screen="enhance", target=target, current=7 if name == "inventory-wrong" else 8,
                                    after=9, level_cap=10, selected=[first, second], selected_total=2, qp=100, cost=90)
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if approved:
                response.update(usage=projected, sent=True, confirmed=True, completed=1)
            else:
                response.update(confirmation=confirmation, projected=projected, approve_once=token)
            print(json.dumps(response))
            sys.exit()

        if path.stem.startswith(("checkbox-single-batch", "mixed-gifts-one-row")):
            name = path.stem
            mixed = name.startswith("mixed-")
            policy["select_gifts"] = True
            if mixed:
                policy.pop("item")
                policy.pop("max_stack")
                policy["items"] = [dict(item="silver_xp", max_stack=3), dict(item="gold_xp", max_stack=5)]
                usage = dict(usage, count=3, received_items={"gold_xp": 2, "silver_xp": 1})
                result = dict(usage, count=5, received_items={"gold_xp": 2, "silver_xp": 3})
            else:
                policy["max_gift_rows"] = 1
                result = dict(usage, count=5)
            gift = dict(row="r1", item="silver_xp" if mixed else "種火", quantity=2 if mixed else 3)
            confirmation = dict(screen="select_gift", gift=gift, free_slots=7, selected_total=0)
            if not name.endswith("-missing"):
                confirmation["gift_plan"] = [gift]
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if approved:
                response.update(usage=result, sent=True, confirmed=True, completed=3 if name.endswith("-overrun") else 2)
            else:
                response.update(confirmation=confirmation, projected=dict(usage, selected_gift=gift),
                                approve_batch=token, batch_limit=limit)
            print(json.dumps(response))
            sys.exit()

        if path.stem.startswith("mixed-gifts"):
            name = path.stem
            policy = dict(mode="gifts", max_total=12, max_gift_rows=2, select_gifts=True,
                          items=[dict(item="gold_xp", min_stack=3, max_stack=5, max_total=6 if name == "mixed-gifts-over-cap" else 8),
                                 dict(item="silver_xp", max_stack=4, max_total=4)])
            silver = dict(row="r1", item="silver_xp", quantity=2)
            gold = dict(row="r2", item="gold_xp", quantity=5)
            usage = dict(usage, count=3, received_items={"gold_xp": 2, "silver_xp": 1})
            result = dict(usage, count=10, received_items={"gold_xp": 7, "silver_xp": 3})
            wrong = dict(result, received_items={"gold_xp": 6, "silver_xp": 4})
            if batch:
                confirmation = dict(screen="select_gift", gift=silver, free_slots=7, selected_total=0,
                                    gift_plan=[silver, gold])
                projected = dict(usage, selected_gift=silver)
            else:
                usage.update(previous_gifts=[silver], selected_gift=gold)
                confirmation = dict(screen="receive_gift", gift=gold, previous_gifts=[silver], free_slots=7, selected_total=2)
                projected = wrong if name == "mixed-gifts-wrong-projection" else result
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if approved:
                response.update(usage=wrong if name == "mixed-gifts-wrong-result" else result,
                                sent=True, confirmed=True, completed=3 if batch else 1)
            else:
                response.update(confirmation=confirmation, projected=projected)
                if batch:
                    response.update(approve_batch=token, batch_limit=limit)
                    response["gift_review"] = dict(
                        free_slots=8 if name == "mixed-gifts-bad-capacity" else 7, planned=[silver, gold], planned_total=7,
                        remaining_slots=0 if name in ("mixed-gifts", "mixed-gifts-wrong-result") else 1,
                        excluded=[dict(row="r9", item="fou", quantity=1, reason="受取対象が一致しません")],
                        unregistered=1,
                        limits=[dict(item="gold_xp", min_stack=3, max_stack=5, received=2, planned=5, max_total=8),
                                dict(item="silver_xp", min_stack=1, max_stack=4, received=1, planned=2, max_total=4)],
                        total=dict(received=3, planned=7, max_total=12))
                else:
                    response["approve_once"] = token
            print(json.dumps(response))
            sys.exit()

        if path.stem.startswith("checkbox-"):
            name = path.stem
            policy["select_gifts"] = name != "checkbox-disabled"
            gift = dict(row="r1", item="種火", quantity=3)
            receiving = name in ("checkbox-receive", "checkbox-wrong-row", "checkbox-two", "checkbox-duplicate")
            confirmation = dict(screen="receive_gift" if receiving else "select_gift", gift=gift, free_slots=7,
                                selected_total=1 if receiving else 2 if name == "checkbox-wrong-total" else 0)
            if receiving:
                usage["selected_gift"] = dict(gift, row="r2") if name == "checkbox-wrong-row" else gift
                projected = dict(count=5, spent=0, resets=0, level=None, materials={})
                if name in ("checkbox-two", "checkbox-duplicate"):
                    previous = [dict(gift, row="r2" if name == "checkbox-two" else "r1", quantity=2)]
                    policy["max_gift_rows"] = 2
                    usage["previous_gifts"] = previous
                    confirmation.update(previous_gifts=previous, selected_total=2)
                    projected["count"] = 7
            else:
                projected = dict(usage, selected_gift=gift)
                if name == "checkbox-wrong-projection":
                    projected["count"] = 5
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if batch:
                policy["max_gift_rows"] = 2
                if name == "checkbox-list":
                    confirmation.update(gift_plan=[gift, dict(gift, row="r2")])
                response.update(confirmation=confirmation, projected=projected, approve_batch=token, batch_limit=limit)
                print(json.dumps(response))
                sys.exit()
            if approved:
                response.update(usage=projected, sent=True, confirmed=True, completed=1)
            else:
                response.update(confirmation=confirmation, projected=projected, approve_once=token)
            print(json.dumps(response))
            sys.exit()

        if path.stem.startswith("summon-"):
            name = path.stem
            policy = dict(mode="friend_points", pool="fixture", max_draws=40, max_points=6000,
                          allow_daily_free=True, max_summons=0 if name == "summon-over-cap" else 2)
            usage = dict(usage, count=0, daily_free=False)
            confirmation = dict(screen="daily_free", pool="fixture", draws=10, free_slots=40, free=True)
            projected = dict(usage, count=10, daily_free=True, summons=1)
            if name == "summon-missing-count":
                projected["count"] = 0
                del projected["summons"]
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if approved:
                if batch:
                    result = dict(projected, count=20, spent=2000, summons=2)
                    for (round, phase, budget) in [(1, "confirmed", projected), (2, "verifying", result)]:
                        event = dict(round=round, limit=limit, phase=phase, usage=budget)
                        print("FGO_PROGRESS " + json.dumps(event), file=sys.stderr, flush=True)
                    gate = pathlib.Path("summon-cap-reserved")
                    deadline = time.monotonic() + 5
                    while not gate.exists():
                        if time.monotonic() > deadline:
                            sys.exit("fixture timed out")
                        time.sleep(0.01)
                else:
                    result = dict(projected, summons=2)
                response.update(usage=result, sent=True, confirmed=True, completed=2 if batch else 1)
            else:
                response.update(confirmation=confirmation, projected=projected)
                if batch:
                    response.update(approve_batch=token, batch_limit=limit)
                else:
                    response["approve_once"] = token
            print(json.dumps(response))
            sys.exit()

        if path.stem.startswith(("scroll-", "changed-")):
            name = path.stem
            plan = dict(item="種火", max_stack=9, max_total=20, max_scrolls=2)
            policy = dict(mode="gifts", **plan)
            rows = [dict(row="r3", item="種火", quantity=9), dict(row="r2", item="別の品目", quantity=6)]
            action = dict(screen="scroll_gifts", free_slots=7, rows=rows)
            if name in ("scroll-batch-lottery", "scroll-before-transfer", "scroll-lottery-navigation",
                        "changed-lottery", "changed-lottery-nonzero"):
                policy = dict(mode="lottery", max_draws=100, max_currency=200, first_box=1,
                              max_boxes=3, on_full=plan)
                if name not in ("scroll-before-transfer", "scroll-lottery-navigation"):
                    usage["received"] = 1 if name == "changed-lottery-nonzero" else 0
                if name.startswith("changed-lottery") or name == "scroll-lottery-navigation":
                    action = dict(screen="lottery_full", event="fixture", box_number=1, gift_slots=0, full=True)
            if name.startswith("changed-material"):
                target = dict(kind="servant", id="fixture")
                candidate = dict(item="種火", quantity=1, stock=3, protected=False, equipped=False)
                staged = dict(current=10, level_cap=20, material=candidate)
                policy = dict(mode="enhance", pick_materials=True, target=target, goal=20, max_qp=100,
                              materials={"種火": 10})
                action = dict(screen="pick_material", target=target, selected_total=0, **staged)
                usage["staged"] = dict(staged, current=11) if name.endswith("mismatch") else staged
            if name == "scroll-disabled":
                del policy["max_scrolls"]
            if name == "scroll-too-high":
                policy["max_scrolls"] = 101
            if name == "scroll-exhausted":
                usage["scrolls"] = 2
            if name == "changed-scroll":
                usage["scrolls"] = 1
            if name == "scroll-bad-rows":
                rows[1] = rows[0]
            if name == "scroll-receivable":
                rows[1]["item"] = plan["item"]
            projected = dict(usage, scrolls=usage.get("scrolls", 0) + 1) if action["screen"] == "scroll_gifts" else usage
            if name == "scroll-lottery-navigation":
                projected = dict(usage, received=0)
            if name == "scroll-bad-projection":
                projected["count"] = 3
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if check:
                if accept:
                    response["confirmed"] = True
                else:
                    original = dict(window=20, origin=[-80, 25], points_size=[868, 440], pixels=[868, 440], rect=[0, 0, 868, 440])
                    current = dict(original, window=21, origin=[0, 25])
                    response["relocation"] = dict(token="c" * 64, previous=original, current=current, action=action)
            elif approved:
                result = dict(projected, received=6) if batch else projected
                if name == "scroll-bad-result":
                    result["count"] = 3
                response.update(usage=result, sent=True, confirmed=True, completed=limit)
            else:
                response.update(confirmation=action, projected=projected)
                if batch:
                    response.update(approve_batch=token, batch_limit=limit)
                else:
                    response["approve_once"] = token
            print(json.dumps(response))
            sys.exit()

        if path.stem.startswith("material-"):
            name = path.stem
            target = dict(kind="servant", id="fixture")
            candidate = dict(item="種火", quantity=1, stock=5, protected=name == "material-protected", equipped=False)
            staged = dict(current=10, level_cap=20, material=candidate)
            policy = dict(mode="enhance", target=target, goal=20, max_qp=100, materials={"種火": 5})
            if name != "material-disabled":
                policy["pick_materials"] = True
            enhanced = dict(usage, count=3, level=12, spent=20, materials={"種火": 1})
            enhance = name in ("material-enhance", "material-mismatched-enhance")
            if enhance:
                usage = dict(usage, staged=staged)
                selected = dict(candidate, item="別の素材") if name == "material-mismatched-enhance" else candidate
                confirmation = dict(screen="enhance", target=target, current=10, after=12, level_cap=20,
                                    selected_total=1, selected=[selected], cost=20, qp=100)
                projected = enhanced
            else:
                confirmation = dict(screen="pick_material", target=target,
                                    selected_total=1 if name == "material-selected" else 0, **staged)
                projected = dict(usage, staged=staged)
                if name == "material-bad-projected":
                    projected["spent"] = 1
            if approved:
                if batch:
                    for phase, round, budget in [("confirmed", 1, projected), ("verifying", 2, enhanced)]:
                        event = dict(round=round, limit=limit, phase=phase, usage=budget)
                        print("FGO_PROGRESS " + json.dumps(event), file=sys.stderr, flush=True)
                    gate = pathlib.Path("material-batch-2")
                    deadline = time.monotonic() + 5
                    while not gate.exists():
                        if time.monotonic() > deadline:
                            sys.exit("fixture timed out")
                        time.sleep(0.01)
                result = enhanced if batch or enhance else projected
                if name == "material-false-result":
                    result = dict(result, spent=1)
                response = dict(job="fixture", policy=policy, usage=result, sent=True, confirmed=True, completed=limit)
            else:
                response = dict(job="fixture", policy=policy, usage=usage, sent=False,
                                confirmation=confirmation, projected=projected)
                if batch:
                    response.update(batch_limit=limit, approve_batch=token)
                else:
                    response["approve_once"] = token
            print(json.dumps(response))
            sys.exit()

        if path.stem == "daily":
            policy = dict(mode="friend_points", pool="fixture", max_draws=10, max_points=2000, allow_daily_free=True)
            confirmation = dict(screen="daily_free", pool="fixture", draws=10, free_slots=15, free=True)
            usage, projected = dict(usage, daily_free=False), dict(usage, daily_free=True)

        if approved and path.stem.startswith("progress-"):
            def progress(phase, budget, round=1, event_limit=limit):
                event = dict(round=round, limit=event_limit, phase=phase, usage=budget)
                line = ("FGO_PROGRESS " + json.dumps(event, ensure_ascii=False) + "\n").encode()
                if phase == "verifying":
                    split = line.index("種火".encode()) + 1
                    sys.stderr.buffer.write(line[:split])
                    sys.stderr.buffer.flush()
                    time.sleep(0.025)
                    sys.stderr.buffer.write(line[split:])
                else:
                    sys.stderr.buffer.write(line)
                sys.stderr.buffer.flush()

            def wait_for_gui(step):
                gate = pathlib.Path(f"{path.stem}-{step}")
                deadline = time.monotonic() + 5
                while not gate.exists():
                    if time.monotonic() > deadline:
                        sys.exit("fixture timed out")
                    time.sleep(0.01)

            sys.stdout.write(" " * 131072)
            sys.stdout.flush()
            print("診断メッセージ", file=sys.stderr, flush=True)
            first_use = dict(projected, materials={"種火": 1})
            progress("checking", usage)
            progress("dispatching", usage)
            progress("verifying", first_use)
            progress("confirmed", dict(usage, count=999), event_limit=limit + 1)
            wait_for_gui(1)
            if path.stem == "progress-fail":
                sys.exit("応答を確認できません")

            progress("confirmed", first_use)
            final_use = first_use
            if batch:
                progress("advancing", first_use)
                progress("checking", first_use, round=2)
                final_use = dict(first_use, count=8)
                progress("verifying", final_use, round=2)
                progress("checking", usage)
            wait_for_gui(2)
            print(json.dumps(dict(job="fixture", policy=policy, usage=final_use, sent=True, confirmed=True,
                                  completed=limit)))
            sys.exit()

        if path.stem in ("stop", "batch-stop"):
            ready = pathlib.Path("batch-ready" if path.stem == "batch-stop" else "ready")
            if approved:
                def stop(signum, frame):
                    print("手動停止", file=sys.stderr)
                    sys.exit(12)
                signal.signal(signal.SIGINT, stop)
                ready.touch()
                signal.pause()
            if ready.exists():
                print(json.dumps(dict(job="fixture", policy=policy, usage=projected, sent=False, confirmed=True)))
                sys.exit()

        if path.stem.startswith("relocation"):
            previous = dict(window=20, origin=[-80, 25], points_size=[868, 440], pixels=[868, 440], rect=[0, 0, 868, 440])
            current = dict(window=25, origin=[16, 40], points_size=[868, 440], pixels=[1736, 880], rect=[0, 0, 1736, 880])
            if path.stem == "relocation-bad-geometry":
                current["rect"] = [50, 0, 1736, 880]
            if path.stem == "relocation-same-geometry":
                current = previous
            response = dict(job="fixture", policy=policy, usage=usage, sent=False)
            if accept and path.stem != "relocation-reissued":
                if path.stem == "relocation-stale":
                    sys.exit("移動後の照合値が変更されました")
                if path.stem == "relocation-wrong-job":
                    response["job"] = "other-job"
                response.update(confirmed=True, usage=projected)
            else:
                response["relocation"] = dict(token=("C" if path.stem == "relocation-bad-token" else "c") * 64,
                                              previous=previous, current=current, action=confirmation)
                if path.stem == "relocation-mixed":
                    response.update(approve_once=token, confirmed=True)
            print(json.dumps(response))
            sys.exit()

        if check and path.stem != "unexpected":
            print(json.dumps(dict(job="fixture", policy=policy, usage=usage, sent=False, settled_count=3)))
            sys.exit()

        if approved and path.stem == "stale":
            sys.exit("承認時の画面・設定・記録と一致しません")

        if approved or path.stem == "unexpected":
            response = dict(job="fixture", policy=policy, usage=projected, sent=True, confirmed=True)
            if batch:
                response["usage"] = dict(projected, count=8)
                if path.stem != "batch-no-count":
                    response["completed"] = limit + 1 if path.stem == "batch-over-count" else 2
                if path.stem == "batch-mixed-result":
                    response["approve_batch"] = token
            print(json.dumps(response))
        else:
            response = dict(job="fixture", policy=policy, usage=usage, sent=False,
                            confirmation=confirmation, projected=projected)
            if batch:
                response["approve_batch"] = token
                response["batch_limit"] = limit - 1 if path.stem == "batch-wrong-limit" else limit
                if path.stem == "batch-both-tokens":
                    response["approve_once"] = "a" * 64
            else:
                response["approve_once"] = token
            print(json.dumps(response))
        """#
}
