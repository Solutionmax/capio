import CoreGraphics
import CoreText
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// The page of a guide as one long picture, and as sheets of A4.
extension StepPage {
    // MARK: the picture of a step

    /// What is on the page of one step: the part that is shown, with the covers in its pixels, no wider than `pixels`.
    /// `covers` are in points of the whole picture.
    public static func shot(_ image: CGImage, size: CGSize, part: CGRect, covers: [PrivateDetail], style: CoverChoice, pixels: Int) -> CGImage? {
        guard part.width >= 1, part.height >= 1, size.width >= 1, size.height >= 1 else { return nil }
        let own = CGFloat(image.width) / size.width, k = min(own, CGFloat(pixels) / part.width)
        let w = Int((part.width * k).rounded()), h = Int((part.height * k).rounded())
        guard w > 0, h > 0, let space = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
        ctx.interpolationQuality = .high
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.scaleBy(x: CGFloat(w) / part.width, y: CGFloat(h) / part.height)
        ctx.draw(image, in: CGRect(x: -part.minX, y: part.maxY - size.height, width: size.width, height: size.height))
        ctx.translateBy(x: 0, y: part.height)
        ctx.scaleBy(x: 1, y: -1)
        ctx.translateBy(x: -part.minX, y: -part.minY)
        Covers.draw(covers, style: style, in: ctx)
        return ctx.makeImage()
    }

    // MARK: one long picture

    /// Pixels for a point: 2, or less for a very long guide. Nil: too long for one picture.
    public static func scale(height: CGFloat, limit: Int = PageStitcher.maxHeight) -> CGFloat? {
        [2, 1.5, 1].first { height * $0 <= CGFloat(limit) }
    }

    /// `picture` is asked for one step at a time, so a long guide does not have all of them in memory.
    public static func image(head: String, steps: [StepItem], accent: RGBA, picture: (Int) -> CGImage?) -> (image: CGImage, scale: CGFloat)? {
        let height = height(head, steps)
        guard !steps.isEmpty, let k = scale(height: height), let space = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(data: nil, width: Int(width * k), height: Int((height * k).rounded()), bitsPerComponent: 8, bytesPerRow: 0, space: space,
                                  bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: ctx.width, height: ctx.height))
        ctx.translateBy(x: 0, y: CGFloat(ctx.height))
        ctx.scaleBy(x: k, y: -k)
        if !head.isEmpty { draw(head: head, in: ctx) }
        var y = start(head)
        for (i, s) in steps.enumerated() {
            let b = block(s)
            autoreleasepool { at(y, in: ctx) { draw(s, b, picture: picture(i), accent: accent, in: ctx) } }
            y += b.height + gap
        }
        return ctx.makeImage().map { ($0, k) }
    }

    private static func at(_ y: CGFloat, in ctx: CGContext, _ body: () -> Void) {
        ctx.saveGState()
        ctx.translateBy(x: 0, y: y)
        body()
        ctx.restoreGState()
    }

    // MARK: sheets of A4

    /// The steps on one sheet. `squeeze`: how much smaller their pictures are, `zoom`: everything, for a step that is longer than a sheet.
    public struct Sheet: Equatable, Sendable {
        public let steps: Range<Int>
        public let squeeze: CGFloat
        public let zoom: CGFloat
    }

    static let paper = CGSize(width: 595.28, height: 841.89)
    /// The height of a sheet in points of the page.
    static let sheetHeight = paper.height / paper.width * width
    /// Smaller is fine when one more step then fits on the sheet: two whole windows with the name of the guide over them do.
    static let leastSqueeze: CGFloat = 0.72

    /// Divides the steps over the sheets: a step is never split.
    public static func sheets(head: String, steps: [StepItem]) -> [Sheet] {
        var out: [Sheet] = [], from = 0
        while from < steps.count {
            let room = sheetHeight - (out.isEmpty ? start(head) : top) - bottom
            var end = from, texts: CGFloat = 0, pictures: CGFloat = 0
            while end < steps.count {
                let b = block(steps[end]), more = b.height - b.picture.height + (end > from ? gap : 0)
                if end > from, texts + more + (pictures + b.picture.height) * leastSqueeze > room { break }
                texts += more
                pictures += b.picture.height
                end += 1
            }
            let squeeze = min(1, max((room - texts) / pictures, 0.3)), all = texts + pictures * squeeze
            out.append(Sheet(steps: from..<end, squeeze: squeeze, zoom: min(1, room / all)))
            from = end
        }
        // The pictures of all sheets the same width, when that is only a little less.
        let even = out.map(\.squeeze).filter { $0 >= leastSqueeze }.min() ?? 1
        return out.map { Sheet(steps: $0.steps, squeeze: min($0.squeeze, even), zoom: $0.zoom) }
    }

    /// Words stay words; the pictures go in as JPEG, or a guide of twenty steps is too large for a mail.
    public static func pdf(head: String, steps: [StepItem], accent: RGBA, picture: (Int) -> CGImage?) -> Data? {
        let data = NSMutableData(), all = sheets(head: head, steps: steps)
        var box = CGRect(origin: .zero, size: paper)
        let info = head.isEmpty ? nil : [kCGPDFContextTitle: head] as CFDictionary
        guard !all.isEmpty, let to = CGDataConsumer(data: data), let ctx = CGContext(consumer: to, mediaBox: &box, info) else { return nil }
        for (n, sheet) in all.enumerated() {
            ctx.beginPDFPage(nil)
            ctx.translateBy(x: 0, y: paper.height)
            ctx.scaleBy(x: paper.width / width, y: -paper.width / width)
            if n == 0, !head.isEmpty { draw(head: head, in: ctx) }
            var y = n == 0 ? start(head) : top
            for i in sheet.steps {
                let b = block(steps[i], squeeze: sheet.squeeze)
                autoreleasepool {
                    at(y, in: ctx) {
                        ctx.scaleBy(x: sheet.zoom, y: sheet.zoom)
                        draw(steps[i], b, picture: picture(i).map { jpeg($0) ?? $0 }, accent: accent, in: ctx)
                    }
                }
                y += b.height * sheet.zoom + gap
            }
            if all.count > 1 { drawPage(n + 1, of: all.count, in: ctx) }
            ctx.endPDFPage()
        }
        ctx.closePDF()
        return data as Data
    }

    private static func drawPage(_ n: Int, of all: Int, in ctx: CGContext) {
        let font = CTFontCreateUIFontForLanguage(.system, 13, nil) ?? CTFontCreateWithName("Helvetica" as CFString, 13, nil)
        let line = AnnotationRenderer.makeLine("\(n) / \(all)", font: font), w = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        ctx.textPosition = CGPoint(x: left + column - w, y: sheetHeight - 32)
        ctx.setFillColor(RGBA(hex: 0x7A838C).cgColor)
        CTLineDraw(line, ctx)
    }

    /// The same picture, but one a PDF takes over as it is.
    private static func jpeg(_ image: CGImage) -> CGImage? {
        let data = NSMutableData()
        guard let to = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(to, image, [kCGImageDestinationLossyCompressionQuality: 0.88] as CFDictionary)
        guard CGImageDestinationFinalize(to), let from = CGDataProvider(data: data) else { return nil }
        return CGImage(jpegDataProviderSource: from, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    // MARK: names

    /// The name of the guide as the name of a file; the date when it has none.
    public static func fileName(_ head: String, date: Date, isTaken: (String) -> Bool) -> String {
        let bad = CharacterSet(charactersIn: "/:\\").union(.controlCharacters).union(.newlines)
        let words = head.components(separatedBy: bad).joined(separator: " ").split(separator: " ").joined(separator: " ")
        let name = String(words.drop { $0 == "." }.prefix(80)).trimmingCharacters(in: .whitespaces)
        let stem = name.isEmpty ? "Step guide \(CaptureNaming.formatter.string(from: date))" : name
        guard isTaken("\(stem).pdf") else { return "\(stem).pdf" }
        let n = (2...).first { !isTaken("\(stem) (\($0)).pdf") } ?? 2
        return "\(stem) (\(n)).pdf"
    }
}
