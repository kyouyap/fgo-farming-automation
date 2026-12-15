import Foundation

@main
@MainActor
enum ModeDetectorTest {
    static func main() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let executable = root.appendingPathComponent("target/debug/detect-mode")
        try FileManager.default.createDirectory(at: executable.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try fixture.write(to: executable, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: executable.path)

        let files = ["画像 gift.png", "support.png", "wrong-support.png", "read-only.png",
                     "wrong-role.png", "unlisted.png", "ambiguous.png", "stop.png",
                     "quest one.yaml", "quest two.yaml", "panel choice.yaml"]
        for name in files {
            try Data().write(to: root.appendingPathComponent(name))
        }
        func url(_ name: String) -> URL { root.appendingPathComponent(name).resolvingSymlinksInPath() }
        let questOne = url("quest one.yaml")
        let questTwo = url("quest two.yaml")
        let panel = url("panel choice.yaml")
        let gift = url("画像 gift.png")
        var registrationProfiles: [URL] = []
        let session = ModeDetectionSession(root: root) { registrationProfiles.append($0) }

        session.detect()
        session.chooseImage(gift)
        precondition(!session.canDetect)
        session.chooseProfiles([questOne, questOne, questTwo], kind: .quest)
        session.chooseProfiles([panel], kind: .panel)
        session.detect()
        try await finish(session)
        guard case .suggested(let result, nil) = session.phase else { fatalError("Missing gift suggestion") }
        precondition(result.mode == .gifts && result.profile == panel.path && result.screen == "gift")
        precondition(result.nextCheck(for: .savedPNG).contains("予算"))
        precondition(session.supportRegistrationProfile == nil)
        session.openSupportRegistration(for: questOne)
        precondition(registrationProfiles.isEmpty)
        let firstCalls = try calls(root)
        precondition(firstCalls == [[gift.path, "--quest", questOne.path, "--quest", questTwo.path, "--panel", panel.path]])

        session.chooseImage(url("support.png"))
        guard case .idle = session.phase else { fatalError("Changed image kept the old recommendation") }
        session.detect()
        try await finish(session)
        guard case .failed = session.phase else { fatalError("Unrequested image maker suggestion was accepted") }
        session.setSupportImages(true)
        session.detect()
        try await finish(session)
        guard case .suggested(let support, nil) = session.phase else { fatalError("Missing requested image maker suggestion") }
        precondition(support.mode == .supportImageMaker && support.profile == questTwo.path)
        precondition(support.nextCheck(for: .savedPNG).contains("判別に使ったPNG"))
        precondition(session.supportRegistrationProfile == questTwo && registrationProfiles.isEmpty)
        session.openSupportRegistration(for: questOne)
        precondition(registrationProfiles.isEmpty)
        session.openSupportRegistration(for: questTwo)
        precondition(registrationProfiles == [questTwo])
        let supportCalls = try calls(root)
        precondition(supportCalls.last?.last == "--support-images")

        session.chooseProfiles([questOne], kind: .quest)
        precondition(session.supportRegistrationProfile == nil)
        session.openSupportRegistration(for: questTwo)
        precondition(registrationProfiles == [questTwo])
        session.chooseImage(url("wrong-support.png"))
        session.detect()
        try await finish(session)
        guard case .failed = session.phase else { fatalError("Support suggestion accepted a panel profile") }
        precondition(session.supportRegistrationProfile == nil)
        session.openSupportRegistration(for: panel)
        precondition(registrationProfiles == [questTwo])

        session.chooseImage(url("read-only.png"))
        session.detect()
        try await finish(session)
        guard case .suggested(let identification, nil) = session.phase, identification.mode == .gifts else {
            fatalError("Missing identification-only panel suggestion")
        }
        let guidance = identification.nextCheck(for: .savedPNG)
        precondition(guidance.contains("有効な job") && guidance.contains("実行用タスクとして検証"))
        precondition(session.supportRegistrationProfile == nil)

        session.chooseProfiles([], kind: .quest)
        precondition(!session.supportImages && session.canDetect)
        for input in ["wrong-role.png", "unlisted.png", "ambiguous.png"] {
            session.chooseImage(url(input))
            session.detect()
            try await finish(session)
            guard case .failed(let message) = session.phase else { fatalError("Accepted an incorrect suggestion") }
            if input == "ambiguous.png" {
                precondition(message.contains("複数の設定に一致"))
            }
        }

        session.chooseProfiles([panel], kind: .quest)
        let beforeDuplicate = try calls(root)
        session.detect()
        guard case .failed = session.phase else { fatalError("Mixed roles for one YAML") }
        let afterDuplicate = try calls(root)
        precondition(beforeDuplicate == afterDuplicate)

        session.chooseProfiles([], kind: .quest)
        let stop = url("stop.png")
        session.chooseImage(stop)
        session.detect()
        try await wait { FileManager.default.fileExists(atPath: root.appendingPathComponent("ready").path) }
        session.chooseImage(gift)
        precondition(session.image == stop)
        session.stop()
        try await finish(session)
        guard case .failed(let stopped) = session.phase else { fatalError("Stopped detection produced a suggestion") }
        precondition(stopped.contains("停止"))
        try await verifyLive(root, quest: questOne, panel: panel, gift: gift)
        print("判別引数・候補・画像登録の引き継ぎ・判別専用YAMLの案内・停止を確認")
    }

    private static func verifyLive(_ root: URL, quest: URL, panel: URL, gift: URL) async throws {
        var registrationProfiles: [URL] = []
        let session = ModeDetectionSession(root: root) { registrationProfiles.append($0) }
        precondition(session.source == .savedPNG && !session.canDetect)
        let previous = try calls(root)
        session.chooseSource(.live)
        precondition(!session.canDetect)
        session.chooseProfiles([panel], kind: .panel)
        precondition(session.canDetect && session.image == nil)
        let selected = try calls(root)
        precondition(selected == previous)

        session.detect()
        try await finish(session)
        guard case .suggested(let result, .some) = session.phase else { fatalError("Missing live result or read time") }
        precondition(result.mode == .gifts && result.profile == panel.path)
        let liveCalls = try calls(root)
        precondition(liveCalls == previous + [["--live", "--panel", panel.path]])
        session.close()
        guard case .idle = session.phase else { fatalError("Reopening would display a stale live result") }

        session.chooseProfiles([quest], kind: .quest)
        session.setSupportImages(true)
        session.detect()
        try await finish(session)
        guard case .suggested(let liveSupport, .some) = session.phase else { fatalError("Missing live support result") }
        precondition(liveSupport.mode == .supportImageMaker)
        precondition(liveSupport.nextCheck(for: .live).contains("ミラーリング画面"))
        precondition(session.supportRegistrationProfile == quest && registrationProfiles.isEmpty)
        session.openSupportRegistration(for: quest)
        precondition(registrationProfiles == [quest])
        let supportCalls = try calls(root)
        precondition(supportCalls.last == ["--live", "--quest", quest.path, "--panel", panel.path, "--support-images"])
        session.chooseSource(.savedPNG)
        guard case .idle = session.phase else { fatalError("Switching sources kept a previous live suggestion") }
        precondition(!session.canDetect && session.supportRegistrationProfile == nil)
        session.openSupportRegistration(for: quest)
        precondition(registrationProfiles == [quest])
        session.chooseSource(.live)
        let switched = try calls(root)
        precondition(switched == supportCalls)

        let fail = root.appendingPathComponent("fail-live")
        try Data().write(to: fail)
        session.detect()
        try await finish(session)
        guard case .failed(let message) = session.phase else { fatalError("Accepted an inconsistent live screen") }
        precondition(message.contains("画面の判別結果が一致しません"))
        try FileManager.default.removeItem(at: fail)

        let pause = root.appendingPathComponent("pause-live")
        try Data().write(to: pause)
        session.detect()
        try await wait { FileManager.default.fileExists(atPath: root.appendingPathComponent("live-ready").path) }
        let beforeClose = try calls(root)
        session.chooseSource(.savedPNG)
        session.detect()
        session.close()
        precondition(session.source == .live)
        try await finish(session)
        guard case .failed(let stopped) = session.phase else { fatalError("Closed live detection showed a late result") }
        precondition(stopped.contains("停止"))
        let afterClose = try calls(root)
        precondition(afterClose == beforeClose)

        session.chooseSource(.savedPNG)
        guard case .idle = session.phase else { fatalError("Source change kept the live outcome") }
        session.chooseImage(gift)
        session.detect()
        try await finish(session)
        guard case .suggested(let saved, nil) = session.phase else { fatalError("Saved PNG no longer works after live mode") }
        precondition(saved.mode == .gifts)
        let finalCalls = try calls(root)
        precondition(finalCalls.last == [gift.path, "--quest", quest.path, "--panel", panel.path, "--support-images"])
    }

    private static func wait(_ predicate: () -> Bool) async throws {
        for _ in 0..<500 {
            if predicate() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        fatalError("Fixture timed out")
    }

    private static func finish(_ session: ModeDetectionSession) async throws {
        try await wait { !session.busy }
    }

    private static func calls(_ root: URL) throws -> [[String]] {
        let log = try String(contentsOf: root.appendingPathComponent("calls.jsonl"), encoding: .utf8)
        return try log.split(separator: "\n").map { try JSONDecoder().decode([String].self, from: Data($0.utf8)) }
    }

    private static let fixture = #"""
        #!/usr/bin/python3
        import json
        import pathlib
        import signal
        import sys

        args = sys.argv[1:]
        is_live = args[0] == "--live"
        image = None if is_live else pathlib.Path(args[0])
        assert is_live or (image.is_file() and image.suffix == ".png")
        with open("calls.jsonl", "a") as log:
            log.write(json.dumps(args) + "\n")

        flags = args[1:]
        candidates = {"--quest": [], "--panel": []}
        while flags and flags != ["--support-images"]:
            kind, file, *flags = flags
            assert pathlib.Path(file).is_file()
            candidates[kind].append(file)

        panel = dict(mode="gifts", screen="gift", profile=candidates["--panel"][0])
        if is_live:
            if pathlib.Path("pause-live").is_file():
                def stopped(signum, frame):
                    print(json.dumps(panel))
                    sys.exit(0)
                signal.signal(signal.SIGINT, stopped)
                pathlib.Path("live-ready").touch()
                signal.pause()
            if pathlib.Path("fail-live").is_file():
                print(json.dumps(panel))
                sys.exit("画面の判別結果が一致しません")
            if flags == ["--support-images"]:
                result = dict(mode="support_image_maker", screen="support", profile=candidates["--quest"][0])
            else:
                result = panel
        elif image.stem == "support":
            result = dict(mode="support_image_maker", screen="support", profile=candidates["--quest"][-1])
        elif image.stem == "wrong-support":
            result = dict(mode="support_image_maker", screen="support", profile=candidates["--panel"][0])
        elif image.stem == "read-only":
            result = dict(panel, recognition_only=True)
        elif image.stem == "wrong-role":
            result = dict(mode="battle", screen="battle", profile=candidates["--panel"][0])
        elif image.stem == "unlisted":
            result = dict(panel, profile="/noncandidate.yaml")
        elif image.stem == "ambiguous":
            print(json.dumps(panel))
            sys.exit("複数の設定に一致しました")
        elif image.stem == "stop":
            def stopped(signum, frame):
                print(json.dumps(panel))
                sys.exit(0)
            signal.signal(signal.SIGINT, stopped)
            pathlib.Path("ready").touch()
            signal.pause()
        else:
            result = panel
        print("fixture diagnostic", file=sys.stderr)
        print(json.dumps(result))
        """#
}
