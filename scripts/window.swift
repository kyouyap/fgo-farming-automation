// Read only the visible mirroring window identity. No device input or capture.
import AppKit
import CoreGraphics
let apps = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.ScreenContinuity")
guard apps.count == 1, !apps[0].isHidden,
      let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], 0) as? [[String:Any]]
else {exit(1)}
// On Mission Control the same window ID denotes a scaled thumbnail.
// Detect the paired full-display Dock surfaces even during entry and exit.
if let dock = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.dock").first {
    var layers = [String: Set<Int>]()
    for row in list {
        guard (row[kCGWindowOwnerPID as String] as? Int32) == dock.processIdentifier,
              let layer = row[kCGWindowLayer as String] as? Int, layer == 18 || layer == 20,
              let bounds = row[kCGWindowBounds as String] as? [String: Any],
              let rectangle = CGRect(dictionaryRepresentation: bounds as CFDictionary),
              rectangle.width >= 500, rectangle.height >= 300 else { continue }
        let key = NSStringFromRect(rectangle)
        layers[key, default: []].insert(layer)
        if layers[key]?.count == 2 { exit(75) }
    }
}
let rows = list.filter {
    // ScreenContinuity also publishes a 66x20 sharing badge at layer zero.
    // Never choose between multiple phone-sized windows.
    guard ($0[kCGWindowOwnerPID as String] as? Int32) == apps[0].processIdentifier,
          ($0[kCGWindowLayer as String] as? Int) == 0,
          let bounds = $0[kCGWindowBounds as String] as? [String: Any],
          let width = bounds["Width"] as? Int, let height = bounds["Height"] as? Int
    else { return false }
    return min(width, height) >= 100
}
guard rows.count == 1, let number = rows[0][kCGWindowNumber as String] as? UInt32 else {exit(1)}
print(number)
