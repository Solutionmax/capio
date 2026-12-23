import CoreGraphics
import CoreText
import Foundation

/// The three kinds of text on the page of a guide. On the screen they are typed in a text view that lies exactly on the
/// drawn words, so what that needs (font, height of a line, colour) is public.
public enum StepText: Sendable {
    case head, title, note

    public var size: CGFloat { self == .head ? 36 : self == .title ? 22 : 17 }
    /// From one line to the next.
    public var lineHeight: CGFloat { self == .head ? 43 : self == .title ? 29 : 25 }
    public var tracking: CGFloat { self == .head ? -0.4 : 0 }
    public var color: RGBA { self == .note ? RGBA(hex: 0x47515B) : RGBA(hex: 0x14181D) }

    public var font: CTFont {
        let plain = CTFontCreateUIFontForLanguage(.system, size, nil) ?? CTFontCreateWithName("Helvetica" as CFString, size, nil)
        guard self != .note else { return plain }
        let weight: CGFloat = self == .head ? 0.4 : 0.3 // bold and semibold
        let traits = [kCTFontTraitsAttribute: [kCTFontWeightTrait: weight]] as CFDictionary
        return CTFontCreateCopyWithAttributes(plain, size, nil, CTFontDescriptorCreateWithAttributes(traits))
    }

    /// From the top of a line to where its letters stand.
    public var baseline: CGFloat {
        let f = font, up = CTFontGetAscent(f), down = CTFontGetDescent(f)
        return ((lineHeight - up - down) / 2 + up).rounded()
    }

    /// The words as they fit in `width`. A Return starts a new line.
    func lines(_ text: String, width: CGFloat) -> [CTLine] {
        let attrs: [CFString: Any] = [kCTFontAttributeName: font, kCTKernAttributeName: tracking, kCTForegroundColorFromContextAttributeName: true]
        return text.components(separatedBy: "\n").flatMap { part -> [CTLine] in
            guard let words = CFAttributedStringCreate(nil, part as CFString, attrs as CFDictionary) else { return [] }
            let setter = CTTypesetterCreateWithAttributedString(words), all = CFAttributedStringGetLength(words)
            guard all > 0 else { return [CTTypesetterCreateLine(setter, CFRange(location: 0, length: 0))] }
            var out: [CTLine] = [], at = 0
            while at < all {
                let n = max(CTTypesetterSuggestLineBreak(setter, at, Double(width)), 1)
                out.append(CTTypesetterCreateLine(setter, CFRange(location: at, length: n)))
                at += n
            }
            return out
        }
    }

    public func height(_ text: String, width: CGFloat) -> CGFloat { CGFloat(max(lines(text, width: width).count, 1)) * lineHeight }

    /// In a context with a top left origin.
    public func draw(_ text: String, in r: CGRect, color: RGBA? = nil, _ ctx: CGContext) {
        ctx.saveGState()
        defer { ctx.restoreGState() }
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        ctx.setTextDrawingMode(.fill)
        ctx.setFillColor((color ?? self.color).cgColor)
        for (i, line) in lines(text, width: r.width).enumerated() {
            ctx.textPosition = CGPoint(x: r.minX, y: r.minY + CGFloat(i) * lineHeight + baseline)
            CTLineDraw(line, ctx)
        }
    }
}
