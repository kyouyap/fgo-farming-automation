import CoreGraphics
import Foundation

@main
enum FgaOverlayLogicTest {
    static func main() {
        do {
            try runAll()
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
}
