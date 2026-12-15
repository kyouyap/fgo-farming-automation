import AppKit
import SwiftUI

extension PanelSession {
    fileprivate func displayTestOffer(_ offer: PanelOffer, file: URL) {
        phase = .preview(Preview(file: file, offer: offer))
    }
}

extension PanelRegionsSession {
    fileprivate func displayTestPreview(_ preview: PanelRegionPreview) {
        phase = .ready(UUID(), preview)
    }
}
extension PanelRegions {
    fileprivate init(testSession: PanelRegionsSession) {
        _session = StateObject(wrappedValue: testSession)
    }
}

extension SupportImageSession {
    fileprivate func displayTestCrops(_ crops: [SupportImages.Crop]) {
        phase = .preview(UUID(), crops)
    }
}

extension ModeDetectionSession {
    fileprivate func displayTestSuggestion(_ suggestion: ModeSuggestion) {
        phase = .suggested(suggestion, readStartedAt: nil)
    }
}

extension ModeDetector {
    fileprivate init(testSession: ModeDetectionSession) {
        _session = StateObject(wrappedValue: testSession)
    }
}

private struct HostingFailure: Error, CustomStringConvertible {
    let description: String
}

private func require(_ condition: @autoclosure () -> Bool, _ description: String) throws {
    guard condition() else { throw HostingFailure(description: description) }
}

private final class Measurements {
    var fitted: CGSize?
    var placed: CGRect?
}

private struct LayoutProbe: Layout {
    let width: CGFloat
    let measurements: Measurements

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let fitted = subviews[0].sizeThatFits(ProposedViewSize(width: width, height: nil))
        measurements.fitted = fitted
        return CGSize(width: width, height: fitted.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        measurements.placed = bounds
        subviews[0].place(at: bounds.origin, anchor: .topLeading,
                          proposal: ProposedViewSize(width: width, height: bounds.height))
    }
}

@main
@MainActor
enum MonitorHostingTest {
    static func main() {
        do {
            let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
            try panel(root: root)
            try detection(root: root)
            try registration(root: root)
            try regions(root: root)
        } catch {
            FileHandle.standardError.write(Data("Hosting test failed. \(error)\n".utf8))
            exit(1)
        }
    }

    private static func measure<V: View>(_ name: String, width: CGFloat, _ content: V) throws -> CGSize {
        let measurements = Measurements()
        let host = NSHostingView(rootView: LayoutProbe(width: width, measurements: measurements) { content })
        let fitting = host.fittingSize
        host.frame = CGRect(origin: .zero, size: fitting)
        host.layoutSubtreeIfNeeded()

        try require(host.window == nil, "\(name) must remain detached from windows")
        try require(abs(fitting.width - width) < 1, "\(name) host ignored the width proposal")
        guard let size = measurements.fitted, let bounds = measurements.placed else {
            throw HostingFailure(description: "\(name) SwiftUI content was not measured and placed")
        }
        try require(size.width.isFinite && size.width > 0 && size.width <= width + 0.5,
                    "\(name) content width \(size.width) overflows \(width)pt")
        try require(size.height.isFinite && size.height > 0 && size.height <= bounds.height + 0.5,
                    "\(name) content height \(size.height) overflows its layout bounds \(bounds)")
        try require(abs(bounds.width - width) < 1, "\(name) content was placed at a different width")
        print("\(name) laid out at \(Int(width))pt")
        return size
    }

    private static func regions(root: URL) throws {
        let session = PanelRegionsSession(root: root)
        guard let image = CGContext(data: nil, width: 868, height: 440, bitsPerComponent: 8,
            bytesPerRow: 0, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0)?.makeImage()
        else { throw HostingFailure(description: "Cannot create overlay fixture") }
        let report = try JSONDecoder().decode(PanelRegionReport.self, from: Data("""
        {"size":[868,440],"sha256":"png","task_sha256":"yaml","panels":[
        {"screen":"gift_list","regions":[{"label":"受取行1 選択済み","status":"conflict","rect":[852,424,16,16]}]}]}
        """.utf8))
        session.displayTestPreview(PanelRegionPreview(image: image, report: report))
        for width: CGFloat in [730, 920] {
            _ = try measure("Saved panel overlay", width: width, PanelRegions(testSession: session))
        }
    }

    private static func panel(root: URL) throws {
        let session = PanelSession(root: root, permissionIssue: { _ in
            fatalError("Layout must not ask for permissions")
        })
        let view = PanelDashboard(root: root, session: session, choose: {
            fatalError("Layout must not open a file picker")
        })
        try require(!session.canPreview, "A new panel has no selected profile")
        _ = try measure("Panel without profile", width: 580, view)

        let file = root.appendingPathComponent("fixture-霊基再臨.yaml")
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        guard case .offer(let offer) = try decoder.decode(PanelResponse.self, from: Data(offerJSON.utf8)) else {
            throw HostingFailure(description: "Fixture must produce a real panel offer")
        }
        session.choose(file)
        session.setRun(offer.run)
        session.displayTestOffer(offer, file: file)
        for width: CGFloat in [580, 920] {
            _ = try measure("Panel ascension preview", width: width, view)
        }

        guard case .preview(let preview) = session.phase else {
            throw HostingFailure(description: "Panel preview was not retained")
        }
        let details = PanelOfferDetails(preview: preview)
        let narrow = try measure("Material and budget details", width: 526, details)
        let wide = try measure("Material and budget details", width: 880, details)
        try require(narrow.height > wide.height, "Long confirmation guidance should wrap at the narrower width")
        let once = PanelOffer(summary: offer.summary, confirmation: offer.confirmation,
                              projected: offer.projected, run: .once, token: offer.token, opensDialog: false)
        let onceDetails = PanelOfferDetails(preview: PanelSession.Preview(file: file, offer: once))
        let direct = try measure("Single confirmation details", width: 526, onceDetails)
        try require(narrow.height > direct.height, "Batch and dialog warnings must add to the visible details")

        session.requestApproval(preview.id)
        session.approve(preview.id, reviewed: false)
        try require(session.approval?.id == preview.id, "Unreviewed approval must stay open")
        let sheet = PanelApprovalSheet(preview: preview, cancel: {
            fatalError("Layout must not cancel approval")
        }, send: { _, _ in
            fatalError("Layout must not send an operation")
        })
        let sheetSize = try measure("Unchecked approval sheet", width: 570, sheet)
        try require(abs(sheetSize.height - 500) < 1, "Approval sheet content doesn't fit its fixed height")
        session.dismissApproval()
        try require(session.approval == nil, "Dismissal must clear approval")

        guard case .offer(let combined) = try decoder.decode(PanelResponse.self, from: Data(batchGifts.utf8)) else {
            throw HostingFailure(description: "Fixture must produce a gift batch")
        }
        try require(combined.confirmation.giftPlan.map(\.quantity) == [2, 5], "The offer lost a gift")
        let approval = PanelApprovalSheet(preview: PanelSession.Preview(file: file, offer: combined),
            cancel: { fatalError("Layout cancelled approval") },
            send: { _, _ in fatalError("Layout approved gifts") })
        let combinedSize = try measure("Multi-row gift approval", width: 570, approval)
        try require(abs(combinedSize.height - 500) < 1, "Gift plan must fit approval sheet")

        guard case .offer(let scrolling) = try decoder.decode(PanelResponse.self, from: Data(scrollJSON.utf8)) else {
            throw HostingFailure(description: "Fixture must produce a scroll offer")
        }
        let scrollPreview = PanelSession.Preview(file: file, offer: scrolling)
        let scrollDetails = PanelOfferDetails(preview: scrollPreview)
        _ = try measure("Gift scroll preview with visible rows and budget", width: 526, scrollDetails)
        let scrollSheet = PanelApprovalSheet(preview: scrollPreview, cancel: {
            fatalError("Layout must not cancel approval")
        }, send: { _, _ in
            fatalError("Layout must not send a scroll")
        })
        let scrollSize = try measure("Gift scroll approval sheet", width: 570, scrollSheet)
        try require(abs(scrollSize.height - 500) < 1, "Gift scroll approval must fit the sheet")
    }

    private static func registration(root: URL) throws {
        let profile = root.appendingPathComponent(String(repeating: "長い周回名", count: 8) + ".yaml")
        let session = SupportImageSession(root: root, profile: profile)
        let view = SupportImageRegistration(session: session)
        _ = try measure("Registration source picker", width: 550, view)
        guard let bitmap = CGContext(data: nil, width: 180, height: 21, bitsPerComponent: 8,
                                     bytesPerRow: 0, space: CGColorSpaceCreateDeviceGray(),
                                     bitmapInfo: CGImageAlphaInfo.none.rawValue)?.makeImage() else {
            throw HostingFailure(description: "Missing fixture crop")
        }
        let crops = (1...12).map { i in
            SupportImages.Crop(server: "jp", id: String(i), kind: "player", label: "登録名",
                               registration: "未登録", image: bitmap, normalizedPNG: nil)
        }
        session.displayTestCrops(crops)
        for width: CGFloat in [550, 590] {
            let size = try measure("Support registration preview", width: width, view)
            try require(size.height <= 670, "Preview must fit the initial registration window")
        }
    }

    private static func detection(root: URL) throws {
        let session = ModeDetectionSession(root: root) { _ in
            fatalError("Layout must not open support registration")
        }
        let view = ModeDetector(testSession: session)
        try require(!session.canDetect, "Detection starts without any selected files")
        _ = try measure("Saved PNG detector without selection", width: 550, view)

        session.chooseImage(root.appendingPathComponent("fixture-support.png"))
        let file = root.appendingPathComponent("fixture-サポートの長い設定ファイル名.yaml").resolvingSymlinksInPath()
        session.chooseProfiles([file], kind: .quest)
        session.setSupportImages(true)
        try require(session.canDetect && session.supportImages, "The saved PNG and quest profile should enable detection")
        let suggestion = ModeSuggestion(mode: .supportImageMaker, screen: "support", profile: file.path, recognitionOnly: nil)
        session.displayTestSuggestion(suggestion)
        try require(session.supportRegistrationProfile == file, "The suggestion should offer registration for the matched profile")
        for width: CGFloat in [550, 920] {
            _ = try measure("Saved PNG detector suggestion", width: width, view)
        }
    }

    private static let batchGifts = """
    {
      "job":"fixture-multiple",
      "policy":{"mode":"gifts","item":"種火","max_stack":5,"max_total":7,"select_gifts":true,"max_gift_rows":2},
      "usage":{"count":0,"spent":0,"resets":0,"materials":{}},
      "projected":{"count":0,"spent":0,"resets":0,"materials":{},"selected_gift":{"row":"r1","item":"種火","quantity":2}},
      "confirmation":{"screen":"select_gift","free_slots":7,"selected_total":0,
        "gift":{"row":"r1","item":"種火","quantity":2},
        "gift_plan":[{"row":"r1","item":"種火","quantity":2},{"row":"r2","item":"種火","quantity":5}]},
      "approve_batch":"\(String(repeating: "b", count: 64))","batch_limit":3,"sent":false
    }
    """

    private static let scrollJSON = """
    {
      "job": "fixture-scroll",
      "policy": {"mode":"gifts","item":"種火","max_stack":9,"max_total":20,"max_scrolls":2},
      "usage": {"count":0,"spent":0,"resets":0,"materials":{}},
      "projected": {"count":0,"spent":0,"resets":0,"materials":{},"scrolls":1},
      "confirmation": {"screen":"scroll_gifts","free_slots":7,"rows":[
        {"row":"r3","item":"種火","quantity":9},{"row":"r2","item":"別の品目","quantity":6}
      ]},
      "approve_once": "\(String(repeating: "a", count: 64))",
      "sent": false
    }
    """

    private static let offerJSON = """
    {
      "job": "fixture-ascension",
      "policy": {"mode":"enhance","target":{"kind":"servant","id":"検証用サーヴァント"},
        "goal":70,"max_qp":75000,"ascend_to":2,
        "materials":{"検証用の強化素材":40,"別の検証用素材":25}},
      "usage": {"count":0,"spent":0,"resets":0,"stage":1,"cap":60,"level":60,"materials":{}},
      "projected": {"count":0,"spent":15000,"resets":0,"stage":2,"cap":70,"level":60,
        "materials":{"検証用の強化素材":3,"別の検証用素材":2}},
      "confirmation": {"screen":"ascend","target":{"kind":"servant","id":"検証用サーヴァント"},
        "current":60,"level_cap":60,"stage":1,"next_cap":70,"selected_total":5,
        "cost":15000,"qp":123456789,
        "selected":[
          {"item":"検証用の強化素材","quantity":3,"stock":100,"protected":false,"equipped":false},
          {"item":"別の検証用素材","quantity":2,"stock":80,"protected":false,"equipped":false}
        ]},
      "approve_batch": "\(String(repeating: "a", count: 64))",
      "batch_limit": 8,
      "opens_dialog": true,
      "sent": false
    }
    """
}
