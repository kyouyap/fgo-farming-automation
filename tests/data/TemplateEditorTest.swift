import AppKit
import Foundation

@main
enum TemplateEditorTest {
    static func main() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: root) }

        let display = CGSize(width: 200, height: 100)
        let pixels = CGSize(width: 100, height: 50)
        let rect = TemplateRect.dragged(from: CGPoint(x: 117.9, y: 78.2), to: CGPoint(x: 20.8, y: 8.1),
                                        display: display, pixels: pixels)
        precondition(rect == TemplateRect(x: 10, y: 4, width: 49, height: 36))
        let clipped = TemplateRect.dragged(from: CGPoint(x: 180, y: 74), to: CGPoint(x: 250, y: 130),
                                           display: display, pixels: pixels)
        precondition(clipped == TemplateRect(x: 90, y: 37, width: 10, height: 13))
        let line = TemplateRect.dragged(from: CGPoint(x: 1, y: 1), to: CGPoint(x: 1, y: 3),
                                        display: display, pixels: pixels)
        precondition(line == nil)

        let source = root.appendingPathComponent("source.png")
        let sample = try image(width: 64, height: 48) { x, y in
            guard (18..<50).contains(x), (12..<30).contains(y) else { return [255, 255, 255, 255] }
            return y < 21 ? [255, 0, 0, 255] : [0, 0, 255, 255]
        }
        try sample.save(sample.bounds, at: source)
        let png = try TemplatePNG.read(source)
        let viewport = TemplateRect(x: 18, y: 12, width: 32, height: 18)
        let target = root.appendingPathComponent("crop.png")
        try png.save(viewport, at: target)
        let crop = try TemplatePNG.read(target)
        precondition(crop.image.width == 32 && crop.image.height == 18)
        let top = pixel(crop.image, x: 0, y: 0)
        let bottom = pixel(crop.image, x: 31, y: 17)
        precondition(top == [255, 0, 0, 255] && bottom == [0, 0, 255, 255])

        let originalData = try Data(contentsOf: target)
        do {
            try png.save(TemplateRect(x: 0, y: 0, width: 8, height: 8), at: target)
            fatalError("Existing PNG was overwritten")
        } catch let error as CocoaError {
            precondition(error.code == .fileWriteFileExists)
        }
        let alias = root.appendingPathComponent("existing-link.png")
        try FileManager.default.createSymbolicLink(at: alias, withDestinationURL: target)
        do {
            try png.save(TemplateRect(x: 0, y: 0, width: 8, height: 8), at: alias)
            fatalError("Existing PNG was overwritten through a link")
        } catch let error as CocoaError {
            precondition(error.code == .fileWriteFileExists)
        }
        let savedData = try Data(contentsOf: target)
        precondition(savedData == originalData)

        let outside = TemplateRect(x: 63, y: 10, width: 2, height: 2)
        let invalid = root.appendingPathComponent("invalid.png")
        do {
            try png.save(outside, at: invalid)
            fatalError("Out-of-bounds crop was saved")
        } catch TemplatePNG.Failure.invalidArea {}
        precondition(!FileManager.default.fileExists(atPath: invalid.path))
        try Data("not a PNG".utf8).write(to: invalid)
        do {
            _ = try TemplatePNG.read(invalid)
            fatalError("Invalid PNG was opened")
        } catch TemplatePNG.Failure.invalidPNG {}

        let battle = try png.normalized(to: .battle, viewport: viewport)
        precondition(battle.image.width == 1920 && battle.image.height == 1080)
        let battleTop = pixel(battle.image, x: 960, y: 10)
        let battleBottom = pixel(battle.image, x: 960, y: 1070)
        precondition(battleTop == top && battleBottom == bottom)
        let mirror = try image(width: 217, height: 110) { _, _ in [0, 255, 0, 255] }
        let normalizedMirror = try mirror.normalized(to: .mirror, viewport: mirror.bounds)
        precondition(normalizedMirror.image.width == 868 && normalizedMirror.image.height == 440)
        do {
            _ = try png.normalized(to: .mirror, viewport: png.bounds)
            fatalError("An unrelated aspect ratio was stretched")
        } catch TemplatePNG.Failure.invalidAspect {}

        let filename = "試作\"\\:# \n\u{85}\u{2028}.png"
        let yaml = viewport.panelYAML(filename: filename)
        let expectedImage = #"image: "試作\"\\:# \u000A\u0085\u2028.png""#
        precondition(yaml == expectedImage + "\nrect: [18, 12, 32, 18]")
        // The quoted filename uses the escape sequences shared by JSON and YAML.
        let quoted = yaml.dropFirst("image: ".count).prefix { $0 != "\n" }
        let decoded = try JSONDecoder().decode(String.self, from: Data(quoted.utf8))
        precondition(decoded == filename)

        print("PNG座標・切り出し・解像度変換・不正画像・上書き防止・YAMLのエスケープを確認")
    }

    private static func image(width: Int, height: Int, color: (Int, Int) -> [UInt8]) throws -> TemplatePNG {
        var data = Data()
        for y in 0..<height {
            for x in 0..<width { data.append(contentsOf: color(x, y)) }
        }
        guard let provider = CGDataProvider(data: data as CFData),
              let image = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32,
                                  bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                                  provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent) else {
            throw CocoaError(.fileWriteUnknown)
        }
        return TemplatePNG(image: image)
    }

    private static func pixel(_ image: CGImage, x: Int, y: Int) -> [UInt8] {
        guard let crop = image.cropping(to: CGRect(x: x, y: y, width: 1, height: 1)),
              let context = CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                      space: CGColorSpaceCreateDeviceRGB(),
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
            fatalError("Cannot read fixture pixel")
        }
        context.draw(crop, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        return Array(UnsafeBufferPointer(start: context.data!.assumingMemoryBound(to: UInt8.self), count: 4))
    }
}
