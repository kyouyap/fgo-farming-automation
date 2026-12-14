// Read only the visible mirroring window identity. No device input or capture.
import AppKit
import CoreGraphics
let apps = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.ScreenContinuity")
guard apps.count == 1, !apps[0].isHidden,
      let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], 0) as? [[String:Any]]
else {exit(1)}
let rows = list.filter {
    ($0[kCGWindowOwnerPID as String] as? Int32) == apps[0].processIdentifier &&
    ($0[kCGWindowLayer as String] as? Int) == 0
}
guard rows.count == 1, let number = rows[0][kCGWindowNumber as String] as? UInt32 else {exit(1)}
print(number)
