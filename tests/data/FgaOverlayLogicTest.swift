import AppKit
import CoreGraphics
import Foundation

@main
enum FgaOverlayLogicTest {
    static func main() {
        do {
            try runAll()
            try debugBoxesUseTheCaptureWidth()
            try debugModeOffHidesThePanel()
            print("FgaOverlayLogicTest passed")
        } catch {
            fputs("FgaOverlayLogicTest failed: \(error)\n", stderr)
            exit(1)
        }
    }

    static func expect(_ cond: Bool, _ msg: String) throws {
        guard cond else {
            throw NSError(domain: "FgaOverlayLogicTest", code: 1, userInfo: [NSLocalizedDescriptionKey: msg])
        }
    }

    static func runAll() throws {
        let mirror = CGRect(x: 400, y: 200, width: 868, height: 440)
        let btn = CGSize(width: 48, height: 48)

        // 1. Clamping out-of-range offsets stays strictly inside mirror bounds
        let low = FgaOverlayGeometry.clampedOrigin(mirrorFrame: mirror, relativeOffset: FgaPoint(x: -0.5, y: -1.0), buttonSize: btn)
        try expect(low == CGPoint(x: 400, y: 200), "low clamp mismatch: \(low)")

        let high = FgaOverlayGeometry.clampedOrigin(mirrorFrame: mirror, relativeOffset: FgaPoint(x: 2.0, y: 1.5), buttonSize: btn)
        try expect(high == CGPoint(x: 400 + 868 - 48, y: 200 + 440 - 48), "high clamp mismatch: \(high)")

        // 2. Relative offset round-trip across mirroring resize/move
        let initialOffset = FgaPoint(x: 0.25, y: 0.5)
        let origin1 = FgaOverlayGeometry.clampedOrigin(mirrorFrame: mirror, relativeOffset: initialOffset, buttonSize: btn)
        let recovered = FgaOverlayGeometry.relativeOffset(origin: origin1, mirrorFrame: mirror, buttonSize: btn)
        try expect(abs(recovered.x - initialOffset.x) < 0.001 && abs(recovered.y - initialOffset.y) < 0.001, "offset round-trip mismatch")

        let movedMirror = CGRect(x: 100, y: 50, width: 678, height: 344)
        let origin2 = FgaOverlayGeometry.clampedOrigin(mirrorFrame: movedMirror, relativeOffset: recovered, buttonSize: btn)
        try expect(origin2.x >= movedMirror.minX && origin2.x <= movedMirror.maxX - btn.width, "moved x out of bounds")
        try expect(origin2.y >= movedMirror.minY && origin2.y <= movedMirror.maxY - btn.height, "moved y out of bounds")

        // 3. Visibility rules (mirroring hidden & hidePlayButton)
        try expect(!FgaOverlayGeometry.shouldShowFloatingButton(state: .stopped, mirrorFrame: mirror, hidePlayButton: false), "stopped should hide")
        try expect(!FgaOverlayGeometry.shouldShowFloatingButton(state: .idle, mirrorFrame: nil, hidePlayButton: false), "missing mirror should hide")
        try expect(FgaOverlayGeometry.shouldShowFloatingButton(state: .idle, mirrorFrame: mirror, hidePlayButton: true), "idle should show even when hidePlayButton is true")
        try expect(!FgaOverlayGeometry.shouldShowFloatingButton(state: .running, mirrorFrame: mirror, hidePlayButton: true), "running should hide when hidePlayButton is true")
        try expect(FgaOverlayGeometry.shouldShowFloatingButton(state: .running, mirrorFrame: mirror, hidePlayButton: false), "running should show when hidePlayButton is false")

        // 4. An old terminal snapshot must not finish a run that has not started yet.
        var lifecycle = FgaRunLifecycle()
        lifecycle.begin(after: "previous-run")
        try expect(lifecycle.observe(runID: "previous-run", snapshotState: "終了", overlayState: .running) == .waiting,
                   "previous run's terminal snapshot must not finish the new run")
        try expect(lifecycle.observe(runID: "previous-run", snapshotState: "実行中", overlayState: .running) == .waiting,
                   "a stale running snapshot from the previous run must be ignored")
        try expect(lifecycle.observe(runID: "new-run", snapshotState: "実行中", overlayState: .running) == .active,
                   "the new run should be recognized as active")
        try expect(lifecycle.observe(runID: "new-run", snapshotState: "応答確認", overlayState: .running) == .active,
                   "an unresponsive but live run must not show its completion summary")
        try expect(lifecycle.observe(runID: "new-run", snapshotState: "停止", overlayState: .running) == .finished,
                   "a terminal snapshot for the new run should finish it")
        try expect(lifecycle.observe(runID: "new-run", snapshotState: "実行中", overlayState: .summary) == .waiting,
                   "late snapshots must not reopen a completed run")

        var failedStart = FgaRunLifecycle()
        failedStart.begin(after: "", previousPID: 123)
        try expect(!failedStart.startupFailed(runID: "", pid: 123, canStart: true),
                   "a stale failed startup must not reset a newly clicked start")
        try expect(!failedStart.startupFailed(runID: "", pid: 456, canStart: false),
                   "a live process with no ledger row yet must not reset the overlay")
        try expect(failedStart.startupFailed(runID: "", pid: 456, canStart: true),
                   "a new process that already exited before creating a run must reset the overlay")

        var fastLifecycle = FgaRunLifecycle()
        fastLifecycle.begin(after: "previous-run")
        try expect(fastLifecycle.observe(runID: "fast-run", snapshotState: "終了", overlayState: .running) == .finished,
                   "a short run that finishes between polls must still be recognized")
    }

    /// Capture pixels scale by the capture width on both axes, as
    /// `FarmRecognitionArea.position` does.
    static func debugBoxesUseTheCaptureWidth() throws {
        let width: CGFloat = 1736
        let viewport = CGRect(x: 196, y: 78, width: 1394, height: 784)
        let boxes = FgaDebugBox.boxes(pixelWidth: width, regions: [
            (id: "viewport", label: "ゲーム領域", rect: viewport, matched: nil),
            (id: "check.support", label: "サポート選択", rect: CGRect(x: 0, y: 0, width: 868, height: 434), matched: true),
            (id: "check.loot", label: "戦利品", rect: CGRect(x: 10, y: 20, width: 30, height: 40), matched: false)
        ])
        try expect(boxes.map(\.id) == ["viewport", "check.support", "check.loot"], "box ids: \(boxes.map(\.id))")
        try expect(boxes[0].label == "ゲーム領域", "box label: \(boxes[0].label)")
        let expected = CGRect(x: CGFloat(196) / 1736, y: CGFloat(78) / 1736,
                              width: CGFloat(1394) / 1736, height: CGFloat(784) / 1736)
        try expect(boxes[0].normalizedRect == expected, "width-based rect: \(boxes[0].normalizedRect)")
        try expect(boxes[1].normalizedRect == CGRect(x: 0, y: 0, width: 0.5, height: 0.25),
                   "the height also divides by the width: \(boxes[1].normalizedRect)")
        try expect(boxes[0].color == .systemBlue, "an unchecked region is blue")
        try expect(boxes[1].color == .systemGreen, "a matched check is green")
        try expect(boxes[2].color == .systemRed, "an unmatched check is red")
        try expect(FgaDebugBox.boxes(pixelWidth: width, regions: []).isEmpty, "no regions, no boxes")
        try expect(FgaDebugBox.boxes(pixelWidth: 0, regions: [(id: "viewport", label: "ゲーム領域", rect: viewport, matched: nil)]).isEmpty,
                   "a zero capture width draws nothing")
        try expect(FgaDebugBox.boxes(pixelWidth: -1, regions: [(id: "viewport", label: "ゲーム領域", rect: viewport, matched: nil)]).isEmpty,
                   "a negative capture width draws nothing")
    }

    static func debugModeOffHidesThePanel() throws {
        let overlay = FgaOverlayController()
        let box = FgaDebugBox.boxes(pixelWidth: 100, regions: [
            (id: "viewport", label: "ゲーム領域", rect: CGRect(x: 10, y: 10, width: 50, height: 25), matched: nil)
        ])
        overlay.state = .running
        overlay.mirrorFrame = CGRect(x: 400, y: 200, width: 868, height: 440)
        overlay.debugMode = false
        overlay.setDebugBoxes(box)
        try expect(!overlay.isShowingDebugPanel, "debug mode off must not show the recognition area")
        // Checked without syncing, so no window opens in the harness.
        overlay.debugMode = true
        try expect(overlay.isShowingDebugPanel, "debug mode on shows the boxes over the mirroring window")
        overlay.mirrorFrame = nil
        try expect(!overlay.isShowingDebugPanel, "no mirroring window, no panel")
        overlay.debugMode = false
        overlay.setDebugBoxes([])
        overlay.debugMode = true
        overlay.mirrorFrame = CGRect(x: 400, y: 200, width: 868, height: 440)
        try expect(!overlay.isShowingDebugPanel, "no boxes, no panel")
    }
}
