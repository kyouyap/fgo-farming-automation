import AppKit
import CoreGraphics
import SwiftUI

enum FgaOverlayState: Equatable {
    case stopped
    case idle
    case detecting
    case showingDialog
    case running
    case paused
    case summary
}

enum FgaRunLifecycleEvent: Equatable {
    case waiting
    case active
    case finished
}

struct FgaRunLifecycle {
    private(set) var previousRunID: String?
    private(set) var observedRunID: String?
    private(set) var finishedRunID: String?

    private var previousPID = 0

    mutating func begin(after runID: String, previousPID: Int = 0) {
        previousRunID = runID
        self.previousPID = previousPID
        observedRunID = nil
        finishedRunID = nil
    }

    func startupFailed(runID: String, pid: Int, canStart: Bool) -> Bool {
        guard let previousRunID, observedRunID == nil, canStart,
              pid > 0, pid != previousPID else { return false }
        return runID.isEmpty || runID == previousRunID
    }

    mutating func observe(
        runID: String,
        snapshotState: String,
        overlayState: FgaOverlayState
    ) -> FgaRunLifecycleEvent {
        guard let previousRunID, !runID.isEmpty, runID != previousRunID else {
            return .waiting
        }
        guard finishedRunID != runID,
              (observedRunID == nil || observedRunID == runID) else {
            return .waiting
        }

        observedRunID = runID
        switch snapshotState {
        case "実行中", "応答確認", "一時停止":
            return .active
        default:
            guard overlayState == .running || overlayState == .paused else {
                return .waiting
            }
            finishedRunID = runID
            return .finished
        }
    }
}

enum FgaOverlayGeometry {
    static func clampedOrigin(
        mirrorFrame: CGRect,
        relativeOffset: FgaPoint,
        buttonSize: CGSize
    ) -> CGPoint {
        let clampedX = max(0.0, min(1.0, relativeOffset.x))
        let clampedY = max(0.0, min(1.0, relativeOffset.y))
        let maxX = max(mirrorFrame.minX, mirrorFrame.maxX - buttonSize.width)
        let maxY = max(mirrorFrame.minY, mirrorFrame.maxY - buttonSize.height)
        let x = mirrorFrame.minX + CGFloat(clampedX) * max(0, mirrorFrame.width - buttonSize.width)
        let y = mirrorFrame.minY + CGFloat(clampedY) * max(0, mirrorFrame.height - buttonSize.height)
        return CGPoint(
            x: min(max(x, mirrorFrame.minX), maxX),
            y: min(max(y, mirrorFrame.minY), maxY)
        )
    }

    static func relativeOffset(
        origin: CGPoint,
        mirrorFrame: CGRect,
        buttonSize: CGSize
    ) -> FgaPoint {
        let spanX = max(1.0, Double(mirrorFrame.width - buttonSize.width))
        let spanY = max(1.0, Double(mirrorFrame.height - buttonSize.height))
        let rx = max(0.0, min(1.0, Double(origin.x - mirrorFrame.minX) / spanX))
        let ry = max(0.0, min(1.0, Double(origin.y - mirrorFrame.minY) / spanY))
        return FgaPoint(x: rx, y: ry)
    }

    static func shouldShowFloatingButton(
        state: FgaOverlayState,
        mirrorFrame: CGRect?,
        hidePlayButton: Bool
    ) -> Bool {
        guard state != .stopped, mirrorFrame != nil else { return false }
        if hidePlayButton && (state == .running || state == .paused) {
            return false
        }
        return true
    }

    static func dialogOrigin(
        buttonFrame: CGRect,
        mirrorFrame: CGRect,
        dialogSize: CGSize
    ) -> CGPoint {
        let spaceRight = mirrorFrame.maxX - buttonFrame.maxX
        let x: CGFloat
        if spaceRight >= dialogSize.width + 12 {
            x = buttonFrame.maxX + 10
        } else {
            x = max(mirrorFrame.minX + 8, buttonFrame.minX - dialogSize.width - 10)
        }
        let centeredY = buttonFrame.midY - dialogSize.height / 2
        let y = min(
            max(mirrorFrame.minY + 8, centeredY),
            max(mirrorFrame.minY + 8, mirrorFrame.maxY - dialogSize.height - 8)
        )
        return CGPoint(x: x, y: y)
    }
}

struct FgaDebugBox: Identifiable, Equatable {
    let id: String
    let label: String
    let normalizedRect: CGRect // x,y,w,h divided by the capture width, top-left origin
    let color: NSColor
}

extension FgaDebugBox {
    /// Rectangles in capture pixels, divided by the capture width on both
    /// axes as `FarmRecognitionArea.position` scales them. A matched check is
    /// green, an unmatched one red and a region without a check blue.
    static func boxes(
        pixelWidth: CGFloat,
        regions: [(id: String, label: String, rect: CGRect, matched: Bool?)]
    ) -> [FgaDebugBox] {
        guard pixelWidth > 0 else { return [] }
        return regions.map { region in
            FgaDebugBox(
                id: region.id,
                label: region.label,
                normalizedRect: CGRect(
                    x: region.rect.origin.x / pixelWidth,
                    y: region.rect.origin.y / pixelWidth,
                    width: region.rect.size.width / pixelWidth,
                    height: region.rect.size.height / pixelWidth
                ),
                color: region.matched.map { $0 ? NSColor.systemGreen : .systemRed } ?? .systemBlue
            )
        }
    }
}

final class FgaOverlayController: ObservableObject {
    @Published var state: FgaOverlayState = .stopped
    @Published var mirrorFrame: CGRect? = nil
    @Published var debugBoxes: [FgaDebugBox] = []

    var hidePlayButton: Bool = false
    var debugMode: Bool = false
    var relativeOffset: FgaPoint = FgaPoint(x: 0.02, y: 0.48)

    var onPlayTapped: (() -> Void)?
    var onStopTapped: (() -> Void)?
    var onPauseTapped: (() -> Void)?
    var onOffsetChanged: ((FgaPoint) -> Void)?

    private var buttonPanel: NSPanel?
    private var debugPanel: NSPanel?
    private var dialogPanel: NSPanel?
    private var pollTimer: Timer?

    private let idleButtonSize = CGSize(width: 48, height: 48)
    private let runningButtonSize = CGSize(width: 48, height: 92)

    func startService() {
        guard state == .stopped else { return }
        state = .idle
        ensureButtonPanel()
        refreshMirrorWindow()
        pollTimer?.invalidate()
        pollTimer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            self?.refreshMirrorWindow()
        }
    }

    func stopService() {
        pollTimer?.invalidate()
        pollTimer = nil
        state = .stopped
        dismissDialog()
        buttonPanel?.orderOut(nil)
        debugPanel?.orderOut(nil)
    }

    func setState(_ next: FgaOverlayState) {
        state = next
        if next != .showingDialog && next != .summary {
            dismissDialog()
        }
        syncButtonPanel()
    }

    func setDebugBoxes(_ boxes: [FgaDebugBox]) {
        debugBoxes = boxes
        syncDebugPanel()
    }

    /// Debug mode is on, the service runs, and there are boxes and a
    /// mirroring window to draw them over.
    var isShowingDebugPanel: Bool {
        debugMode && state != .stopped && !debugBoxes.isEmpty && mirrorFrame != nil
    }

    func presentDialog<Content: View>(title: String, size: CGSize = CGSize(width: 420, height: 520), @ViewBuilder content: () -> Content) {
        dismissDialog()
        let panel = NSPanel(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.titled, .closable, .nonactivatingPanel, .utilityWindow],
            backing: .buffered,
            defer: false
        )
        panel.title = title
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.isFloatingPanel = true
        panel.hidesOnDeactivate = false
        panel.contentView = NSHostingView(rootView: content())
        if let mirror = mirrorFrame, let btn = buttonPanel?.frame {
            let origin = FgaOverlayGeometry.dialogOrigin(buttonFrame: btn, mirrorFrame: mirror, dialogSize: size)
            panel.setFrameOrigin(origin)
        } else {
            panel.center()
        }
        panel.orderFrontRegardless()
        dialogPanel = panel
    }

    func dismissDialog() {
        dialogPanel?.orderOut(nil)
        dialogPanel = nil
    }

    func refreshMirrorWindow() {
        mirrorFrame = Self.locateIPhoneMirroringFrame()
        syncButtonPanel()
        syncDebugPanel()
    }

    static func locateIPhoneMirroringFrame() -> CGRect? {
        guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else {
            return nil
        }
        let primaryHeight = NSScreen.screens.first?.frame.height ?? 0
        for info in list {
            let owner = (info[kCGWindowOwnerName as String] as? String) ?? ""
            guard owner == "iPhone Mirroring" || owner == "iPhoneミラーリング" else { continue }
            let layer = (info[kCGWindowLayer as String] as? Int) ?? 0
            guard layer == 0 else { continue }
            guard let boundsDict = info[kCGWindowBounds as String] as? [String: Any],
                  let cgRect = CGRect(dictionaryRepresentation: boundsDict as CFDictionary),
                  cgRect.width >= 200, cgRect.height >= 200 else { continue }
            // Convert CoreGraphics top-left origin into AppKit bottom-left origin
            let appKitY = primaryHeight - cgRect.origin.y - cgRect.height
            return CGRect(x: cgRect.origin.x, y: appKitY, width: cgRect.width, height: cgRect.height)
        }
        return nil
    }

    private func ensureButtonPanel() {
        if buttonPanel != nil { return }
        let panel = NSPanel(
            contentRect: NSRect(origin: .zero, size: idleButtonSize),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.hidesOnDeactivate = false
        panel.isMovableByWindowBackground = true
        panel.contentView = NSHostingView(rootView: FgaFloatingButtonView(controller: self))
        buttonPanel = panel

        NotificationCenter.default.addObserver(
            forName: NSWindow.didMoveNotification,
            object: panel,
            queue: .main
        ) { [weak self] _ in
            guard let self = self, let mirror = self.mirrorFrame, let frame = self.buttonPanel?.frame else { return }
            let rel = FgaOverlayGeometry.relativeOffset(origin: frame.origin, mirrorFrame: mirror, buttonSize: frame.size)
            self.relativeOffset = rel
            self.onOffsetChanged?(rel)
        }
    }

    private func syncButtonPanel() {
        guard let panel = buttonPanel else { return }
        let visible = FgaOverlayGeometry.shouldShowFloatingButton(
            state: state,
            mirrorFrame: mirrorFrame,
            hidePlayButton: hidePlayButton
        )
        guard visible, let mirror = mirrorFrame else {
            panel.orderOut(nil)
            return
        }
        let targetSize = (state == .running || state == .paused) ? runningButtonSize : idleButtonSize
        let origin = FgaOverlayGeometry.clampedOrigin(
            mirrorFrame: mirror,
            relativeOffset: relativeOffset,
            buttonSize: targetSize
        )
        panel.setFrame(NSRect(origin: origin, size: targetSize), display: true)
        if !panel.isVisible {
            panel.orderFrontRegardless()
        }
    }

    private func syncDebugPanel() {
        guard isShowingDebugPanel, let mirror = mirrorFrame else {
            debugPanel?.orderOut(nil)
            return
        }
        if debugPanel == nil {
            let panel = NSPanel(
                contentRect: mirror,
                styleMask: [.borderless, .nonactivatingPanel],
                backing: .buffered,
                defer: false
            )
            panel.isOpaque = false
            panel.backgroundColor = .clear
            panel.ignoresMouseEvents = true
            panel.level = .floating
            panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
            panel.hidesOnDeactivate = false
            debugPanel = panel
        }
        debugPanel?.setFrame(mirror, display: true)
        debugPanel?.contentView = NSHostingView(rootView: FgaDebugOverlayView(boxes: debugBoxes))
        debugPanel?.orderFrontRegardless()
    }
}

private struct FgaFloatingButtonView: View {
    @ObservedObject var controller: FgaOverlayController

    var body: some View {
        VStack(spacing: 6) {
            if controller.state == .running || controller.state == .paused {
                Button(action: { controller.onStopTapped?() }) {
                    Image(systemName: "stop.fill")
                        .font(.system(size: 16, weight: .bold))
                        .foregroundColor(.white)
                        .frame(width: 40, height: 40)
                        .background(Circle().fill(Color.red))
                        .overlay(Circle().stroke(Color.white.opacity(0.9), lineWidth: 2))
                }
                .buttonStyle(.plain)
                .help("自動実行を停止")

                Button(action: { controller.onPauseTapped?() }) {
                    Image(systemName: controller.state == .paused ? "play.fill" : "pause.fill")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundColor(.white)
                        .frame(width: 34, height: 34)
                        .background(Circle().fill(Color.secondary.opacity(0.9)))
                        .overlay(Circle().stroke(Color.white.opacity(0.85), lineWidth: 1.5))
                }
                .buttonStyle(.plain)
                .help("一時停止・進捗・この周回で停止")
            } else {
                Button(action: { controller.onPlayTapped?() }) {
                    Group {
                        if controller.state == .detecting {
                            ProgressView()
                                .controlSize(.small)
                                .colorScheme(.dark)
                        } else {
                            Image(systemName: "play.fill")
                                .font(.system(size: 17, weight: .bold))
                                .foregroundColor(.white)
                        }
                    }
                    .frame(width: 40, height: 40)
                    .background(Circle().fill(Color.green))
                    .overlay(Circle().stroke(Color.white.opacity(0.95), lineWidth: 2))
                }
                .buttonStyle(.plain)
                .help("画面を自動判別して開始ダイアログを開く")
            }
        }
        .padding(4)
    }
}

private struct FgaDebugOverlayView: View {
    let boxes: [FgaDebugBox]

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .topLeading) {
                ForEach(boxes) { box in
                    // Boxes are normalized by the capture width on both axes.
                    let x = box.normalizedRect.origin.x * geo.size.width
                    let y = box.normalizedRect.origin.y * geo.size.width
                    let w = box.normalizedRect.size.width * geo.size.width
                    let h = box.normalizedRect.size.height * geo.size.width
                    Rectangle()
                        .stroke(Color(box.color), lineWidth: 2)
                        .frame(width: max(2, w), height: max(2, h))
                        .overlay(
                            Text(box.label)
                                .font(.system(size: 9, weight: .bold))
                                .padding(.horizontal, 3)
                                .background(Color.black.opacity(0.75))
                                .foregroundColor(.white),
                            alignment: .topLeading
                        )
                        .offset(x: x, y: y)
                }
            }
        }
        .allowsHitTesting(false)
    }
}
