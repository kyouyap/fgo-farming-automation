import AppKit
import Darwin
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
        // macOS exposes its system temporary directory through the /var symlink.
        guard let physicalPath = realpath(root.path, nil) else { throw CocoaError(.fileReadInvalidFileName) }
        defer { free(physicalPath) }
        try countRegistration(in: URL(fileURLWithPath: String(cString: physicalPath), isDirectory: true))
    }

    private static func countRegistration(in root: URL) throws {
        let fm = FileManager.default
        let mirrored = try image(width: 868, height: 440) { x, y in
            x == 98 && y == 39 ? [255, 0, 0, 255] : [0, 0, 0, 255]
        }
        let viewport = mirrored.calibratedCountViewport!
        precondition(viewport == TemplateRect(x: 98, y: 39, width: 697, height: 392))
        let game = try mirrored.normalized(to: .counts, viewport: viewport)
        precondition(game.bounds == TemplateRect(x: 0, y: 0, width: 697, height: 392))
        precondition(pixel(game.image, x: 0, y: 0) == [255, 0, 0, 255])
        let doubled = try image(width: 1736, height: 880) { _, _ in [0, 0, 0, 255] }
        precondition(doubled.calibratedCountViewport == TemplateRect(x: 196, y: 78, width: 1394, height: 784))

        for scale in [1,2] {
            let outer = try image(width: 868*scale, height: 440*scale) { x, y in
                let game = (182*scale..<700*scale).contains(x) && (88*scale..<373*scale).contains(y)
                return game ? [0,255,0,255] : [0,0,0,255]
            }
            let override = TemplateRect(x:105*scale,y:55*scale,width:650*scale,height:330*scale)
            precondition(outer.calibratedCountViewport != override)
            let corrected = try outer.normalized(to:.counts,viewport:override)
            precondition(pixel(corrected.image,x:100,y:80) == [0,255,0,255])
            let auto = try outer.normalized(to:.counts,viewport:outer.calibratedCountViewport!)
            precondition(pixel(auto.image,x:20,y:20) != pixel(corrected.image,x:20,y:20))
            let small = try image(width: 712*scale, height: 366*scale) { x, y in
                let inside = (108*scale..<620*scale).contains(x) && (50*scale..<325*scale).contains(y)
                return inside ? [255,0,0,255] : [0,0,0,255]
            }
            let crop = TemplateRect(x: 31*scale, y: 18*scale, width:650*scale, height:330*scale)
            let projected = try small.normalized(to:.counts, viewport:crop)
            precondition(projected.bounds == game.bounds)
            precondition(pixel(projected.image,x:348,y:196) == [255,0,0,255])
            precondition(pixel(projected.image,x:0,y:0) == [0,0,0,255])
            let drift = TemplateRect(x:crop.x,y:crop.y,width:crop.width-3,height:crop.height)
            do {
                _ = try small.normalized(to:.counts, viewport:drift)
                preconditionFailure("Invalid mirror crop")
            } catch TemplatePNG.Failure.invalidAspect {}
        }

        let calibration = Data(#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":98}}"#.utf8)
        func templates(_ name: String) throws -> URL {
            let folder = root.appendingPathComponent(name)
            try fm.createDirectory(at: folder, withIntermediateDirectories: false)
            try calibration.write(to: folder.appendingPathComponent("preview.json"))
            return folder
        }
        let folder = try templates("count references")
        let file = folder.appendingPathComponent("counts.json")
        let starter = try CountRegistration(folder: folder)
        let staleCreate = try CountRegistration(folder: folder)
        let ap = TemplateRect(x: 400, y: 20, width: 60, height: 18)
        let bronze = TemplateRect(x: 414, y: 245, width: 44, height: 16)
        let silver = TemplateRect(x: 414, y: 85, width: 44, height: 16)
        let blue = TemplateRect(x: 420, y: 166, width: 49, height: 16)
        let gold = TemplateRect(x: 420, y: 148, width: 55, height: 16)
        let quartz = TemplateRect(x: 408, y: 61, width: 110, height: 31)
        let required: [CountRegion: TemplateRect] = [.ap: ap, .bronze: bronze, .silver: silver]
        do {
            _ = try starter.save([.ap: ap])
            fatalError("Incomplete calibration was created")
        } catch CountRegistration.Failure.required(.bronze) {}
        do {
            _ = try starter.save(required.merging([.gold: bronze]) { _, new in new })
            fatalError("A different stock band was accepted for gold")
        } catch CountRegistration.Failure.invalidRegion(.gold) {}
        for outside in [TemplateRect(x: 407, y: 61, width: 110, height: 31),
                        TemplateRect(x: 408, y: 60, width: 110, height: 31),
                        TemplateRect(x: 408, y: 61, width: 111, height: 31),
                        TemplateRect(x: 408, y: 61, width: 110, height: 32), gold, silver] {
            do {
                _ = try starter.makeData(required.merging([.quartz: outside]) { _, new in new })
                fatalError("A stock band outside the Quartz row was accepted")
            } catch CountRegistration.Failure.invalidRegion(.quartz) {}
        }
        precondition(!fm.fileExists(atPath: file.path))
        let created = try starter.save(required)
        precondition(created == nil)
        let first = try Data(contentsOf: file)
        do {
            _ = try staleCreate.save(required)
            fatalError("An unreviewed file was overwritten")
        } catch CountRegistration.Failure.changed {}

        let firstObject = try JSONSerialization.jsonObject(with: first) as! [String: Any]
        for (field, rect) in required {
            precondition(field.rectangle(from: firstObject[field.rawValue]) == rect)
        }
        let stale = try CountRegistration(folder: folder)
        var otherKeys = firstObject
        otherKeys["reference"] = ["label": "keep me", "values": [1, 2, 3]]
        let withMetadata = try JSONSerialization.data(withJSONObject: otherKeys, options: [.sortedKeys])
        try withMetadata.write(to: file)
        do {
            _ = try stale.save([.blue: blue])
            fatalError("Concurrent edits were overwritten")
        } catch CountRegistration.Failure.changed {}
        let review = try CountRegistration(folder: folder)
        precondition(review.hasExistingFile && review.existing(.ap) == ap.yaml)
        let newAP = TemplateRect(x: 401, y: 20, width: 60, height: 18)
        let backup = try review.save([.ap: newAP, .blue: blue, .gold: gold, .quartz: quartz])
        let backupData = try Data(contentsOf: backup!)
        precondition(backupData == withMetadata)
        let updated = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as! [String: Any]
        precondition((updated["reference"] as? NSDictionary) == (otherKeys["reference"] as? NSDictionary))
        precondition(CountRegion.ap.rectangle(from: updated["ap"]) == newAP)
        precondition(CountRegion.blue.rectangle(from: updated["blue"]) == blue)
        precondition(CountRegion.gold.rectangle(from: updated["gold"]) == gold)
        precondition(CountRegion.quartz.rectangle(from: updated["quartz"]) == quartz)
        precondition(CountRegion.bronze.rectangle(from: updated["bronze"]) == bronze)
        precondition(CountRegion.silver.rectangle(from: updated["silver"]) == silver)
        let previewFile = folder.appendingPathComponent("preview.json")
        let originalPreview = try Data(contentsOf: previewFile)
        precondition(originalPreview == calibration)
        let previewReview = try CountRegistration(folder: folder)
        try (calibration + Data([0x0A])).write(to: previewFile)
        do {
            _ = try previewReview.save([.ap: ap])
            fatalError("A changed preview calibration was ignored")
        } catch CountRegistration.Failure.changed {}
        let mismatched = try templates("different calibration")
        try Data(#"{"size":[868,440],"viewport":[99,39,697,392]}"#.utf8)
            .write(to: mismatched.appendingPathComponent("preview.json"))
        do {
            _ = try CountRegistration(folder: mismatched)
            fatalError("An incompatible viewport was accepted")
        } catch CountRegistration.Failure.calibration {}

        let aliases = try templates("linked files")
        try fm.createSymbolicLink(at: aliases.appendingPathComponent("counts.json"), withDestinationURL: file)
        do {
            _ = try CountRegistration(folder: aliases)
            fatalError("Symlink counts.json was accepted")
        } catch CountRegistration.Failure.unsafePath {}
        let alias = root.appendingPathComponent("linked parent")
        try fm.createSymbolicLink(at: alias, withDestinationURL: folder)
        do {
            _ = try CountRegistration(folder: alias)
            fatalError("Symlink directory was accepted")
        } catch CountRegistration.Failure.unsafePath {}

        let duplicateFolder = try templates("duplicate keys")
        let duplicate = Data(#"{"other":1,"\u006fther":2}"#.utf8)
        try duplicate.write(to: duplicateFolder.appendingPathComponent("counts.json"))
        do {
            _ = try CountRegistration(folder: duplicateFolder)
            fatalError("Duplicate keys were accepted")
        } catch CountRegistration.Failure.invalidJSON {}
        print("AP and stock registration verifies the viewport, preserves metadata and refuses stale or linked files")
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
