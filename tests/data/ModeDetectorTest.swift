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

        let files = ["画像 gift.png", "support.png", "wrong-role.png", "unlisted.png", "ambiguous.png", "stop.png",
                     "quest one.yaml", "quest two.yaml", "panel choice.yaml"]
        for name in files {
            try Data().write(to: root.appendingPathComponent(name))
        }
        func url(_ name: String) -> URL { root.appendingPathComponent(name).resolvingSymlinksInPath() }
        let questOne = url("quest one.yaml")
        let questTwo = url("quest two.yaml")
        let panel = url("panel choice.yaml")
        let gift = url("画像 gift.png")
        let session = ModeDetectionSession(root: root)

        session.detect()
        session.chooseImage(gift)
        precondition(!session.canDetect)
        session.chooseProfiles([questOne, questOne, questTwo], kind: .quest)
        session.chooseProfiles([panel], kind: .panel)
        session.detect()
        try await finish(session)
        guard case .suggested(let result) = session.phase else { fatalError("Missing gift suggestion") }
        precondition(result.mode == .gifts && result.profile == panel.path && result.screen == "gift")
        precondition(result.nextCheck.contains("予算"))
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
        guard case .suggested(let support) = session.phase else { fatalError("Missing requested image maker suggestion") }
        precondition(support.mode == .supportImageMaker && support.profile == questOne.path && support.nextCheck.contains("登録"))
        let supportCalls = try calls(root)
        precondition(supportCalls.last?.last == "--support-images")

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
        print("保存PNGとYAMLの引数・候補と案内表示・誤った候補の拒否・停止を確認")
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
        image = pathlib.Path(args[0])
        assert image.is_file() and image.suffix == ".png"
        with open("calls.jsonl", "a") as log:
            log.write(json.dumps(args) + "\n")

        flags = args[1:]
        candidates = {"--quest": [], "--panel": []}
        while flags and flags != ["--support-images"]:
            kind, file, *flags = flags
            assert pathlib.Path(file).is_file()
            candidates[kind].append(file)

        panel = dict(mode="gifts", screen="gift", profile=candidates["--panel"][0])
        if image.stem == "support":
            result = dict(mode="support_image_maker", screen="support", profile=candidates["--quest"][0])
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
