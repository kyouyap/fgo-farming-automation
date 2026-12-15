import Foundation

@main
@MainActor
enum PanelSessionTest {
    static func main() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let executable = root.appendingPathComponent("target/debug/panel-action")
        try FileManager.default.createDirectory(at: executable.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try fixture.write(to: executable, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: executable.path)
        for name in ["日本語 gift", "daily", "stop", "stale", "bad", "unexpected"] {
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
        precondition(noPending.contains("未確定の操作はありません"))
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
        precondition(afterRecovery.suffix(2) == [[stop.file.path, "--approve-once", token], [stop.file.path]])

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
        precondition(afterStale.suffix(2) == [[stale.file.path, "--approve-once", token], [stale.file.path]])

        session.choose(root.appendingPathComponent("unexpected.yaml"))
        session.checkResult()
        try await finish(session)
        guard case .failed = session.phase else { fatalError("Read-only action reported a send") }

        print("確認表示・明示承認・1回送信・中止・権限・不正応答・照合値不一致・再起動後の結果照合を確認")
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

    private static let token = String(repeating: "a", count: 64)

    private static let fixture = #"""
        #!/usr/bin/python3
        import json
        import pathlib
        import signal
        import sys

        args = sys.argv[1:]
        path = pathlib.Path(args[0])
        assert path.is_file() and len(args) in (1, 3)
        with open("calls.jsonl", "a") as log:
            log.write(json.dumps(args) + "\n")

        approved = len(args) == 3
        token = "a" * 64
        if approved:
            assert args[1:] == ["--approve-once", token]
            print("fixture diagnostic", file=sys.stderr)
        if path.stem == "bad":
            print("{broken")
            sys.exit()
        usage = dict(count=2, spent=0, resets=0, level=None, materials={})
        policy = dict(mode="gifts", item="種火", max_stack=4, max_total=10)
        confirmation = dict(screen="gift", row="row1", item="種火", quantity=3, free_slots=9)
        projected = dict(usage, count=5)
        if path.stem == "daily":
            policy = dict(mode="friend_points", pool="fixture", max_draws=10, max_points=2000, allow_daily_free=True)
            confirmation = dict(screen="daily_free", pool="fixture", draws=10, free_slots=15, free=True)
            usage, projected = dict(usage, daily_free=False), dict(usage, daily_free=True)

        if path.stem == "stop":
            if approved:
                def stop(signum, frame):
                    print("手動停止", file=sys.stderr)
                    sys.exit(12)
                signal.signal(signal.SIGINT, stop)
                pathlib.Path("ready").touch()
                signal.pause()
            if pathlib.Path("ready").exists():
                print(json.dumps(dict(job="fixture", policy=policy, usage=projected, sent=False, confirmed=True)))
                sys.exit()

        if approved and path.stem == "stale":
            sys.exit("承認時の画面・設定・記録と一致しません")

        if approved or path.stem == "unexpected":
            print(json.dumps(dict(job="fixture", policy=policy, usage=projected, sent=True, confirmed=True)))
        else:
            print(json.dumps(dict(job="fixture", policy=policy, usage=usage, sent=False,
                                  confirmation=confirmation, projected=projected, approve_once=token)))
        """#
}
