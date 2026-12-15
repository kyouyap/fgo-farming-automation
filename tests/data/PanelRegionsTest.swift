import CoreGraphics
import CryptoKit
import Darwin
import Foundation
import ImageIO

@main
@MainActor
enum PanelRegionsTest {
    static func main() async throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString).resolvingSymlinksInPath()
        let helper = root.appendingPathComponent("target/debug/detect-mode")
        try fm.createDirectory(at: helper.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: root) }

        let png = root.appendingPathComponent("saved frame.png")
        let alternate = root.appendingPathComponent("updated frame.png")
        let task = root.appendingPathComponent("panel task.yaml")
        try makePNG(value: 0.3).write(to: png)
        try makePNG(value: 0.7).write(to: alternate)
        try Data().write(to: task)
        try """
        #!/bin/sh
        printf '%s\\n' "$@" > args
        printf '%s\\n' 'mock private path' >&2
        case "$1" in
          --live-regions)
            if [ -f change-live-task ]; then printf '%s' 'job: changed' > "$3"; fi
            if [ -f block-live ]; then
                printf '%s' "$$" > started-live
                exec /bin/sleep 60
            fi
            exec /bin/cat live.json ;;
          *saved*)
            if [ -f delay ]; then
                /bin/sleep 60 &
                printf '%s %s' "$$" "$!" > started
                wait
            fi
            if [ -f change ]; then /bin/cp 'updated frame.png' "$1"; fi
            if [ -f change-task ]; then printf '%s' 'job: changed' > "$3"; fi
            if [ -f block ]; then
                printf '%s' "$$" > started
                exec /bin/cat blocked-file
            fi
            exec /bin/cat response.json ;;
          *) exec /bin/cat alternate.json ;;
        esac
        """.write(to: helper, atomically: true, encoding: .utf8)
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: helper.path)

        let original = try Data(contentsOf: png)
        let panel: [[String: Any]] = [
            ["screen": "enhance", "regions": [
                ["label": "見出し", "status": "matched", "rect": [160, 80, 320, 160]],
                ["label": "対象", "status": "missing", "rect": [20, 30, 40, 50]]
            ]],
            ["screen": "enhance", "regions": [
                ["label": "遮断表示", "status": "conflict", "rect": [100, 200, 150, 160]],
                ["label": "別の手本", "status": "unchecked", "rect": [1550, 770, 50, 30]]
            ]]
        ]
        let fixture = root.appendingPathComponent("response.json")
        try response(original, panels: panel).write(to: fixture)
        let session = PanelRegionsSession(root: root)
        session.chooseImage(png)
        precondition(!session.canRead)
        session.chooseTask(task)
        precondition(session.canRead)
        session.read()
        try await wait { session.canRead }
        guard case .ready(_, let preview) = session.phase else { fatalError("Valid report was rejected") }
        let args = try String(contentsOf: root.appendingPathComponent("args"), encoding: .utf8)
        precondition(args.split(separator: "\n").map(String.init) == [png.path, "--panel", task.path, "--debug-regions"])
        precondition(preview.image.width == 1600 && preview.image.height == 800)
        precondition(preview.report.panels.map(\.screen) == ["enhance", "enhance"])
        let statuses = preview.report.panels.flatMap(\.regions).map(\.status)
        precondition(statuses == [.matched, .missing, .conflict, .unchecked])
        precondition(Set(statuses.map(\.reason)).count == 4)
        let fitted = PanelRegionReport.fit(image: CGSize(width: 1600, height: 800), in: CGSize(width: 400, height: 400))
        precondition(fitted == CGRect(x: 0, y: 100, width: 400, height: 200))
        precondition(preview.report.position(preview.report.panels[0].regions[0], in: fitted)
                     == CGRect(x: 40, y: 120, width: 80, height: 40))
        precondition(preview.report.position(preview.report.panels[1].regions[1], in: fitted)
                     == CGRect(x: 387.5, y: 292.5, width: 12.5, height: 7.5))

        func reject(_ expected: PanelRegionPreview.Failure) {
            do {
                _ = try PanelRegionPreview.read(root: root, png: png, task: task)
                fatalError("Accepted an invalid report")
            } catch let failure as PanelRegionPreview.Failure {
                precondition(failure == expected)
            } catch {
                fatalError("Unexpected failure \(error)")
            }
        }
        try response(Data("stale".utf8), panels: panel).write(to: fixture)
        reject(.changedImage)
        try response(original, size: [800, 400], panels: panel).write(to: fixture)
        reject(.response)
        for rect in [[-1, 0, 1, 1], [1600, 0, 1, 1], [Int.max, Int.max, 8, 8], [0, 1]] {
            try response(original, panels: [
                ["screen": "enhance", "regions": [["label": "範囲", "status": "missing", "rect": rect]]]
            ]).write(to: fixture)
            reject(.response)
        }
        try response(original, panels: panel).write(to: fixture)
        let change = root.appendingPathComponent("change")
        try Data().write(to: change)
        reject(.changedImage)
        try fm.removeItem(at: change)
        try original.write(to: png)
        let changeTask = root.appendingPathComponent("change-task")
        try Data().write(to: changeTask)
        reject(.changedTask)
        try fm.removeItem(at: changeTask)
        try Data().write(to: task)
        try response(original, task: Data("job: stale".utf8), panels: panel).write(to: fixture)
        reject(.changedTask)
        try response(original, panels: panel).write(to: fixture)

        try fm.removeItem(at: png)
        precondition(mkfifo(png.path, 0o600) == 0)
        reject(.image)
        try fm.removeItem(at: png)
        try original.write(to: png)
        try fm.removeItem(at: task)
        precondition(mkfifo(task.path, 0o600) == 0)
        reject(.task)
        try fm.removeItem(at: task)
        try Data().write(to: task)

        let updated = try Data(contentsOf: alternate)
        try response(updated, panels: [["screen": "gift", "regions": []]])
            .write(to: root.appendingPathComponent("alternate.json"))
        let delay = root.appendingPathComponent("delay")
        let started = root.appendingPathComponent("started")
        try Data().write(to: delay)
        session.read()
        let superseded = try await processIDs(in: started, count: 2)
        session.chooseImage(alternate)
        session.read()
        try await wait { session.canRead }
        guard case .ready(_, let latest) = session.phase, latest.report.panels[0].screen == "gift" else {
            fatalError("New selection did not produce the matching report")
        }
        try await wait { superseded.allSatisfy(isGone) }
        try fm.removeItem(at: started)

        session.chooseImage(png)
        session.read()
        let closed = try await processIDs(in: started, count: 2)
        session.reset()
        guard case .idle = session.phase else { fatalError("Closed preview remained visible") }
        try await wait { closed.allSatisfy(isGone) }
        try fm.removeItem(at: started)
        try fm.removeItem(at: delay)

        let blocked = root.appendingPathComponent("blocked-file")
        precondition(mkfifo(blocked.path, 0o600) == 0)
        try Data().write(to: root.appendingPathComponent("block"))
        let timed = PanelRegionsSession(root: root, timeout: .milliseconds(700))
        timed.chooseImage(png)
        timed.chooseTask(task)
        timed.read()
        let stuck = try await processIDs(in: started, count: 1)
        try await wait { timed.canRead }
        guard case .failed(let message) = timed.phase else { fatalError("Blocked helper did not time out") }
        precondition(message == PanelRegionPreview.Failure.timeout.errorDescription)
        try await wait { stuck.allSatisfy(isGone) }

        try fm.removeItem(at: root.appendingPathComponent("block"))
        let errors = root.appendingPathComponent("stderr")
        let previous = dup(STDERR_FILENO)
        let recorded = Darwin.open(errors.path, O_WRONLY | O_CREAT | O_EXCL, 0o600)
        precondition(previous >= 0 && recorded >= 0)
        do {
            precondition(dup2(recorded, STDERR_FILENO) >= 0)
            Darwin.close(recorded)
            defer {
                _ = dup2(previous, STDERR_FILENO)
                Darwin.close(previous)
            }
            _ = try PanelRegionPreview.read(root: root, png: png, task: task)
        }
        let diagnostics = try Data(contentsOf: errors)
        precondition(diagnostics.isEmpty)
        try await verifyLive(root: root, png: png, task: task, panel: panel)
        precondition(!fm.fileExists(atPath: root.appendingPathComponent(".local").path))
        print("Panel overlays verify input digests, cancel child groups, and keep live geometry separate from saved images")
    }

    private static func verifyLive(root: URL, png: URL, task: URL, panel: [[String: Any]]) async throws {
        let fm = FileManager.default
        let fixture = root.appendingPathComponent("live.json")
        let savedFixture = root.appendingPathComponent("response.json")
        let originalSaved = try Data(contentsOf: savedFixture)
        let yaml = try Data(contentsOf: task)
        func live(_ size: [Int] = [1600, 800], task: Data = Data(), digest: Any? = nil) throws -> Data {
            let hash = SHA256.hash(data: task).map { String(format: "%02x", $0) }.joined()
            var contents: [String: Any] = ["live": true, "task_sha256": hash, "size": size, "panels": panel]
            if let digest { contents["sha256"] = digest }
            return try JSONSerialization.data(withJSONObject: contents)
        }
        func reject(_ expected: PanelRegionPreview.Failure) {
            do {
                _ = try PanelRegionPreview.readLive(root: root, task: task)
                fatalError("Invalid live report was accepted")
            } catch let error as PanelRegionPreview.Failure {
                precondition(error == expected)
            } catch {
                fatalError("Unexpected live diagnosis failure \(error)")
            }
        }

        let reportBytes = try live(task: yaml)
        try reportBytes.write(to: fixture)
        let session = PanelRegionsSession(root: root)
        precondition(!session.canReadLive)
        session.chooseTask(task)
        precondition(!session.canRead && session.canReadLive)
        session.readLive()
        try await wait { session.canReadLive }
        guard case .liveReady(_, let report) = session.phase else { fatalError("Live report was rejected") }
        precondition(report.live && report.sha256 == nil && report.size == [1600, 800])
        precondition(report.panels[0].regions[0].rect == [160, 80, 320, 160])
        let args = try String(contentsOf: root.appendingPathComponent("args"), encoding: .utf8)
        precondition(args.split(separator: "\n").map(String.init) == ["--live-regions", "--panel", task.path])
        try originalSaved.write(to: fixture)
        reject(.response)
        try reportBytes.write(to: savedFixture)
        do {
            _ = try PanelRegionPreview.read(root: root, png: png, task: task)
            fatalError("Saved preview accepted live report")
        } catch let error as PanelRegionPreview.Failure {
            precondition(error == .response)
        }
        try originalSaved.write(to: savedFixture)
        for size in [[319, 800], [1600, 179], [4097, 800], [1600, 2305], [16], [Int.max, Int.max], [0, 0]] {
            try live(size, task: yaml).write(to: fixture)
            reject(.response)
        }
        for sha in ["stale", NSNull()] as [Any] {
            try live(task: yaml, digest: sha).write(to: fixture)
            reject(.response)
        }
        try live(task: Data("another task".utf8)).write(to: fixture)
        reject(.changedTask)
        try reportBytes.write(to: fixture)
        let changed = root.appendingPathComponent("change-live-task")
        try Data().write(to: changed)
        reject(.changedTask)
        try fm.removeItem(at: changed)
        try yaml.write(to: task)

        try Data().write(to: root.appendingPathComponent("block-live"))
        session.readLive()
        let blocked = try await processIDs(in: root.appendingPathComponent("started-live"), count: 1)
        session.reset()
        try await wait { blocked.allSatisfy(isGone) }
        guard case .idle = session.phase else { fatalError("Live result was published after closing") }
    }

    private static func makePNG(value: CGFloat) throws -> Data {
        let context = CGContext(data: nil, width: 1600, height: 800, bitsPerComponent: 8, bytesPerRow: 0,
                                space: CGColorSpaceCreateDeviceRGB(),
                                bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        context.setFillColor(red: value, green: 0.5, blue: 0.2, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 1600, height: 800))
        let bytes = NSMutableData()
        let output = CGImageDestinationCreateWithData(bytes, "public.png" as CFString, 1, nil)!
        CGImageDestinationAddImage(output, context.makeImage()!, nil)
        precondition(CGImageDestinationFinalize(output))
        return bytes as Data
    }

    private static func response(_ png: Data, task: Data = Data(), size: [Int] = [1600, 800],
                                 panels: [[String: Any]]) throws -> Data {
        let digest = { (data: Data) in SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined() }
        return try JSONSerialization.data(withJSONObject: [
            "sha256": digest(png), "task_sha256": digest(task), "size": size, "panels": panels
        ])
    }

    private static func processIDs(in file: URL, count: Int) async throws -> [pid_t] {
        var ids: [pid_t] = []
        try await wait {
            let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
            ids = text.split(separator: " ").compactMap { pid_t($0) }
            return ids.count == count && ids.allSatisfy { $0 > 1 && kill($0, 0) == 0 }
        }
        return ids
    }

    private static func isGone(_ pid: pid_t) -> Bool {
        kill(pid, 0) == -1 && errno == ESRCH
    }

    private static func wait(_ condition: () -> Bool) async throws {
        for _ in 0..<500 {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        fatalError("Panel overlay fixture did not finish")
    }
}
