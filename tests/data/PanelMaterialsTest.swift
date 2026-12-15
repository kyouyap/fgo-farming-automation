import CoreGraphics
import CryptoKit
import Darwin
import Foundation
import ImageIO
import UniformTypeIdentifiers

@main
@MainActor
enum PanelMaterialsTest {
    static func main() async throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString).resolvingSymlinksInPath()
        let helper = root.appendingPathComponent("target/debug/fgo")
        try fm.createDirectory(at: helper.deletingLastPathComponent(), withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: root) }

        let png = root.appendingPathComponent("saved loot.png")
        let alternate = root.appendingPathComponent("alternate loot.png")
        let drawable = root.appendingPathComponent("FGA drawable")
        let destination = root.appendingPathComponent("icons")
        let fixture = root.appendingPathComponent("response.json")
        try fm.createDirectory(at: drawable, withIntermediateDirectories: false)
        try fm.createDirectory(at: destination, withIntermediateDirectories: false)
        let original = makePNG(width: 697, height: 392, value: 0.3)
        try original.write(to: png)
        try makePNG(width: 1394, height: 784, value: 0.7).write(to: alternate)
        try """
        #!/bin/sh
        printf '%s\\n' "$@" > args
        printf '%s\\n' 'mock private path' >&2
        if [ -f block ]; then
            printf '%s' "$$" > started
            exec /bin/sleep 60
        fi
        if [ -f change ]; then /bin/cp 'alternate loot.png' "$2"; fi
        exec /bin/cat response.json
        """.write(to: helper, atomically: true, encoding: .utf8)
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: helper.path)
        let icon = makePNG(width: 112, height: 96, value: 0.5)
        let match: [String: Any] = [
            "material": "GhostLantern", "key": "ghost_lantern", "row": 1, "column": 2,
            "score": 0.967, "icon_png": icon.base64EncodedString()
        ]
        func writeReport(_ candidates: [[String: Any]], sha: Data = original) throws {
            let digest = SHA256.hash(data: sha).map { String(format: "%02x", $0) }.joined()
            try JSONSerialization.data(withJSONObject: ["sha256": digest, "candidates": candidates]).write(to: fixture)
        }
        func reject(_ expected: PanelMaterialPreview.Failure) throws {
            do {
                _ = try PanelMaterialPreview.read(root: root, png: png, drawable: drawable)
                fatalError("Accepted an invalid material report")
            } catch let failure as PanelMaterialPreview.Failure {
                precondition(failure == expected, "Expected \(expected), got \(failure)")
            }
        }
        func rejectSave(_ expected: PanelMaterialPreview.Failure, _ action: () throws -> URL) throws {
            do {
                _ = try action()
                fatalError("Saved an invalid material selection")
            } catch let failure as PanelMaterialPreview.Failure {
                precondition(failure == expected, "Expected \(expected), got \(failure)")
            }
        }

        try writeReport([match])
        let session = PanelMaterialSession(root: root)
        session.chooseImage(png)
        precondition(!session.canRead)
        session.chooseDrawable(drawable)
        precondition(session.canRead)
        session.read()
        try await wait { session.canRead }
        guard case .ready(let id, let preview) = session.phase, preview.candidates.count == 1 else {
            fatalError("Valid material report was rejected")
        }
        let args = try String(contentsOf: root.appendingPathComponent("args"), encoding: .utf8)
        precondition(args.split(separator: "\n").map(String.init) == ["material-candidates", png.path, drawable.path])
        let candidate = preview.candidates[0]
        precondition(candidate.material == "GhostLantern" && candidate.key == "ghost_lantern")
        precondition(candidate.row == 1 && candidate.column == 2 && candidate.score == 0.967)
        precondition(candidate.image.width == 112 && candidate.image.height == 96)
        let beforeSave = try fm.contentsOfDirectory(atPath: destination.path)
        precondition(beforeSave.isEmpty)
        try rejectSave(.selection) { try session.save(candidate.id, from: UUID(), to: destination) }
        try rejectSave(.selection) { try session.save(.init(row: 2, column: 2), from: id, to: destination) }

        let expected = destination.appendingPathComponent("loot-ghost_lantern-icon.png")
        let untouched = root.appendingPathComponent("untouched.png")
        try original.write(to: untouched)
        try fm.createSymbolicLink(at: expected, withDestinationURL: untouched)
        try rejectSave(.exists) { try session.save(candidate.id, from: id, to: destination) }
        let unchanged = try Data(contentsOf: untouched)
        precondition(unchanged == original)
        try fm.removeItem(at: expected)

        try original.write(to: expected)
        try rejectSave(.exists) { try session.save(candidate.id, from: id, to: destination) }
        let priorBytes = try Data(contentsOf: expected)
        let afterCollision = try fm.contentsOfDirectory(atPath: destination.path)
        precondition(priorBytes == original && afterCollision == [expected.lastPathComponent])
        try fm.removeItem(at: expected)

        let saved = try session.save(candidate.id, from: id, to: destination)
        let savedBytes = try Data(contentsOf: saved)
        precondition(saved.lastPathComponent == expected.lastPathComponent && savedBytes == icon)
        let expectedBytes = try Data(contentsOf: expected)
        precondition(expectedBytes == icon)
        let attrs = try fm.attributesOfItem(atPath: saved.path)
        precondition(attrs[.posixPermissions] as? Int == 0o600)
        try rejectSave(.exists) { try session.save(candidate.id, from: id, to: destination) }
        let paths = try fm.contentsOfDirectory(atPath: destination.path)
        precondition(paths == [expected.lastPathComponent])

        let rejectedFields: [[String: Any]] = [
            ["key": "../outside"], ["key": "素材"], ["key": "not__safe"], ["key": "Upper"],
            ["row": 0], ["row": 3], ["column": 8], ["column": -1], ["score": 1.001], ["score": -0.1],
            ["material": " "], ["icon_png": makePNG(width: 111, height: 96, value: 0.5).base64EncodedString()],
            ["icon_png": "not base64"], ["icon_png": makePNG(width: 112, height: 96, value: 0.5, grayscale: false).base64EncodedString()]
        ]
        for fields in rejectedFields {
            try writeReport([match.merging(fields) { _, new in new }])
            try reject(.response)
        }
        try writeReport([match, match])
        try reject(.response)
        try writeReport(Array(repeating: match, count: 15))
        try reject(.response)
        try writeReport([match], sha: Data("stale".utf8))
        try reject(.changedImage)
        try writeReport([match])
        let change = root.appendingPathComponent("change")
        try Data().write(to: change)
        try reject(.changedImage)
        try fm.removeItem(at: change)
        try makePNG(width: 868, height: 440, value: 0.5).write(to: png)
        try reject(.image)
        let compact = makePNG(width: 643, height: 363, value: 0.5)
        try compact.write(to: png)
        try writeReport([match], sha: compact)
        let smaller = try PanelMaterialPreview.read(root: root, png: png, drawable: drawable)
        precondition(smaller.candidates.first?.key == "ghost_lantern")
        try original.write(to: png)
        try writeReport([])
        let empty = try PanelMaterialPreview.read(root: root, png: png, drawable: drawable)
        precondition(empty.candidates.isEmpty)

        let block = root.appendingPathComponent("block")
        let started = root.appendingPathComponent("started")
        try Data().write(to: block)
        session.read()
        try await wait { (try? String(contentsOf: started, encoding: .utf8)).flatMap(Int32.init) != nil }
        let pid = try Int32(String(contentsOf: started, encoding: .utf8))!
        session.chooseImage(alternate)
        try await wait { kill(pid, 0) == -1 && errno == ESRCH }
        guard case .idle = session.phase else { fatalError("Cancelled response replaced the new selection") }
        try rejectSave(.selection) { try session.save(candidate.id, from: id, to: destination) }
        try fm.removeItem(at: started)

        let timed = PanelMaterialSession(root: root, timeout: .seconds(1))
        timed.chooseImage(png)
        timed.chooseDrawable(drawable)
        timed.read()
        try await wait { timed.canRead }
        guard case .failed(let reason) = timed.phase,
              reason == PanelMaterialPreview.Failure.timeout.localizedDescription else {
            fatalError("Unbounded helper did not report a timeout")
        }
        let expired = try Int32(String(contentsOf: started, encoding: .utf8))!
        precondition(kill(expired, 0) == -1 && errno == ESRCH)
        print("Saved loot material candidates, validation, private save and cancellation passed")
    }

    private static func wait(_ done: () -> Bool) async throws {
        let deadline = ContinuousClock.now + .seconds(5)
        while !done() {
            precondition(ContinuousClock.now < deadline, "Timed out waiting for mock test")
            try await Task.sleep(for: .milliseconds(10))
        }
    }

    private static func makePNG(width: Int, height: Int, value: CGFloat, grayscale: Bool = true) -> Data {
        let space = grayscale ? CGColorSpaceCreateDeviceGray() : CGColorSpaceCreateDeviceRGB()
        let alpha = grayscale ? CGImageAlphaInfo.none : CGImageAlphaInfo.noneSkipLast
        let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                space: space, bitmapInfo: alpha.rawValue)!
        if grayscale {
            context.setFillColor(gray: value, alpha: 1)
        } else {
            context.setFillColor(red: value, green: 0.1, blue: 0.8, alpha: 1)
        }
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let png = NSMutableData()
        let destination = CGImageDestinationCreateWithData(png, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(destination, context.makeImage()!, nil)
        precondition(CGImageDestinationFinalize(destination))
        return png as Data
    }
}
