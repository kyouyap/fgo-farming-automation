#if compiler(>=6.2)
import AVFoundation
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

@main
enum DiagnosticMovieTest {
    static func main() async throws {
        guard #available(macOS 26.0, *) else {
            print("Skipped diagnostic movie test. Requires macOS 26 or later.")
            return
        }
        let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true).resolvingSymlinksInPath()
        let data = root.appendingPathComponent(".local", isDirectory: true)
        let diagnostics = data.appendingPathComponent("diagnostics", isDirectory: true)
        let session = diagnostics.appendingPathComponent("capture-A1b2C3", isDirectory: true)
        let manager = FileManager.default
        for directory in [data, diagnostics, session] {
            try manager.createDirectory(at: directory, withIntermediateDirectories: false,
                                        attributes: [.posixPermissions: 0o700])
        }
        let first = session.appendingPathComponent("001-battle.png")
        let second = session.appendingPathComponent("002-cards.png")
        let manifest = session.appendingPathComponent("frames.json")
        try png(to: first, width: 320, height: 180, color: CGColor(red: 1, green: 0, blue: 0, alpha: 1))
        try png(to: second, width: 400, height: 300, color: CGColor(red: 0, green: 1, blue: 0, alpha: 1))
        let list = """
        [{"png":"001-battle.png","points":[320,180],"origin":[0,0],"delay_ms":0},
         {"png":"002-cards.png","points":[200,150],"origin":[0,0],"delay_ms":300}]
        """
        try list.write(to: manifest, atomically: true, encoding: .utf8)
        for file in [first, second, manifest] {
            try manager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
        }

        let movie = try await DiagnosticMovie.export(session: session, root: root)
        precondition(movie.deletingLastPathComponent().path == session.path)
        let preserved = try Data(contentsOf: movie)
        let outputMode = try manager.attributesOfItem(atPath: movie.path)[.posixPermissions] as? NSNumber
        precondition(outputMode?.intValue == 0o600)
        let asset = AVURLAsset(url: movie)
        let playable = try await asset.load(.isPlayable)
        let video = try await asset.loadTracks(withMediaType: .video)
        let audio = try await asset.loadTracks(withMediaType: .audio)
        let duration = try await asset.load(.duration)
        precondition(playable && video.count == 1 && audio.isEmpty)
        precondition(abs(duration.seconds - 0.9) < 0.06, "Expected explicit frame holds, got \(duration.seconds) seconds")
        let decoder = AVAssetImageGenerator(asset: asset)
        decoder.requestedTimeToleranceBefore = .zero
        decoder.requestedTimeToleranceAfter = .zero
        let red = try await decoder.image(at: .zero).image
        let green = try await decoder.image(at: CMTime(value: 5, timescale: 10)).image
        precondition(red.width == 1280 && red.height == 720)
        let firstColor = pixel(red, x: 640)
        let secondColor = pixel(green, x: 640)
        let margin = pixel(green, x: 20)
        precondition(firstColor[0] > 200 && firstColor[1] < 64 && secondColor[1] > 200 && secondColor[0] < 64,
                     "Unexpected decoded colors \(firstColor), \(secondColor)")
        precondition(margin.prefix(3).allSatisfy { $0 < 24 }, "4:3 footage should be letterboxed")

        let repeated = try await DiagnosticMovie.export(session: session, root: root)
        let original = try Data(contentsOf: movie)
        precondition(repeated != movie && original == preserved)

        for forged in ["../001-battle.png", "001-support.png", "002-battle.png"] {
            try list.replacingOccurrences(of: "001-battle.png", with: forged).write(to: manifest, atomically: true, encoding: .utf8)
            try manager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: manifest.path)
            await mustReject(session, root)
        }
        try list.write(to: manifest, atomically: true, encoding: .utf8)
        try manager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: manifest.path)
        let outside = root.appendingPathComponent("outside.png")
        try manager.moveItem(at: first, to: outside)
        let stillPrivate = try Data(contentsOf: outside)
        try manager.createSymbolicLink(at: first, withDestinationURL: outside)
        await mustReject(session, root)
        let outsideAfter = try Data(contentsOf: outside)
        precondition(outsideAfter == stillPrivate)
        try manager.removeItem(at: first)
        try manager.moveItem(at: outside, to: first)
        try manager.setAttributes([.posixPermissions: 0o644], ofItemAtPath: first.path)
        await mustReject(session, root)
        try manager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: first.path)
        let alias = diagnostics.appendingPathComponent("capture-D4e5F6")
        try manager.createSymbolicLink(at: alias, withDestinationURL: session)
        await mustReject(alias, root)
        let contents = try manager.contentsOfDirectory(atPath: session.path)
        precondition(contents.filter { $0.hasSuffix(".mp4") }.count == 2)
        precondition(!contents.contains { $0.hasPrefix(".movie-partial-") })
        print("Private MP4 decoded in order with correct frame timing; prior export preserved and unsafe inputs rejected")
    }

    @available(macOS 26.0, *)
    private static func mustReject(_ session: URL, _ root: URL) async {
        do {
            _ = try await DiagnosticMovie.export(session: session, root: root)
            fatalError("An unverified capture produced a movie")
        } catch {}
    }

    private static func png(to url: URL, width: Int, height: Int, color: CGColor) throws {
        let bitmap = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                               bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                               bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        bitmap.setFillColor(color)
        bitmap.fill(CGRect(x: 0, y: 0, width: width, height: height))
        let writer = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
        CGImageDestinationAddImage(writer, bitmap.makeImage()!, nil)
        precondition(CGImageDestinationFinalize(writer))
    }

    private static func pixel(_ image: CGImage, x: Int) -> [UInt8] {
        let crop = image.cropping(to: CGRect(x: x, y: 360, width: 1, height: 1))!
        var rgba = [UInt8](repeating: 0, count: 4)
        rgba.withUnsafeMutableBytes {
            let bitmap = CGContext(data: $0.baseAddress, width: 1, height: 1, bitsPerComponent: 8,
                                   bytesPerRow: 4, space: CGColorSpaceCreateDeviceRGB(),
                                   bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            bitmap.draw(crop, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        }
        return rgba
    }
}
#else
@main
enum DiagnosticMovieTest {
    static func main() {
        print("Skipped diagnostic movie test. Requires Swift 6.2 or later and the macOS 26 SDK or later.")
    }
}
#endif
