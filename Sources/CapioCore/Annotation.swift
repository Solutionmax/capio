import CoreGraphics
import CoreText
import Foundation

public enum Tool: String, CaseIterable, Codable, Sendable {
    case arrow, rectangle, pen, text, highlight, number, obfuscate

    /// Single letter shortcut, as in the tool tip.
    public var key: String {
        switch self {
        case .arrow: return "a"
        case .rectangle: return "r"
        case .pen: return "p"
        case .text: return "t"
        case .highlight: return "h"
        case .number: return "n"
        case .obfuscate: return "b"
        }
    }

    public var title: String { self == .obfuscate ? "Blur" : rawValue.prefix(1).uppercased() + rawValue.dropFirst() }

    /// SF Symbol for the tool buttons.
    public var symbol: String {
        switch self {
        case .arrow: return "arrow.up.right"
        case .rectangle: return "rectangle"
        case .pen: return "scribble"
        case .text: return "character"
        case .highlight: return "highlighter"
        case .number: return "1.circle"
        case .obfuscate: return "drop"
        }
    }

    /// O is what blur was called before 1.0 (obfuscate); it keeps working.
    public static func forKey(_ k: String) -> Tool? { k.lowercased() == "o" ? .obfuscate : allCases.first { $0.key == k.lowercased() } }
}

public struct RGBA: Equatable, Codable, Sendable {
    public let r: CGFloat, g: CGFloat, b: CGFloat, a: CGFloat

    public init(r: CGFloat, g: CGFloat, b: CGFloat, a: CGFloat = 1) {
        self.r = r; self.g = g; self.b = b; self.a = a
    }

    public init(hex: UInt32) {
        self.init(r: CGFloat((hex >> 16) & 0xFF) / 255, g: CGFloat((hex >> 8) & 0xFF) / 255, b: CGFloat(hex & 0xFF) / 255)
    }

    public func with(alpha: CGFloat) -> RGBA { RGBA(r: r, g: g, b: b, a: alpha) }
    /// Perceived brightness, 0 to 1.
    public var luminance: CGFloat { 0.299 * r + 0.587 * g + 0.114 * b }
    /// So light that white next to it can not be read: such a mark gets dark around it.
    public var isPale: Bool { luminance > 0.647 }
    public var cgColor: CGColor { CGColor(srgbRed: r, green: g, blue: b, alpha: a) }
}

public enum Palette {
    public static let indigo = RGBA(hex: 0x5B5CF0)
    public static let red = RGBA(hex: 0xF2364A)
    public static let yellow = RGBA(hex: 0xFFD23F)
    public static let green = RGBA(hex: 0x22C993)
    public static let pink = RGBA(hex: 0xFF3D8B)
    public static let all: [(name: String, color: RGBA)] = [
        ("Indigo", indigo), ("Red", red), ("Yellow", yellow), ("Green", green), ("Pink", pink),
    ]
    public static let outline = RGBA(hex: 0x17181B)
}

/// One mark on a capture, in view points (top left origin).
public struct Annotation {
    public let tool: Tool
    public let color: RGBA
    /// arrow, rectangle, highlight, obfuscate: start and end. pen: the stroke. text, number: the anchor.
    public let points: [CGPoint]
    public let text: String
    public let number: Int
    /// obfuscate: the pixelated patch that covers `rect`.
    public let image: CGImage?

    public init(tool: Tool, color: RGBA, points: [CGPoint], text: String = "", number: Int = 0, image: CGImage? = nil) {
        self.tool = tool; self.color = color; self.points = points
        self.text = text; self.number = number; self.image = image
    }

    public func with(points: [CGPoint]) -> Annotation {
        Annotation(tool: tool, color: color, points: points, text: text, number: number, image: image)
    }

    public func with(color: RGBA) -> Annotation {
        Annotation(tool: tool, color: color, points: points, text: text, number: number, image: image)
    }

    public func with(image: CGImage?) -> Annotation {
        Annotation(tool: tool, color: color, points: points, text: text, number: number, image: image)
    }

    public var rect: CGRect {
        guard let a = points.first, let b = points.last else { return .null }
        return CGRect(x: min(a.x, b.x), y: min(a.y, b.y), width: abs(a.x - b.x), height: abs(a.y - b.y))
    }

    /// A stray click with a drag tool should not leave a dot behind.
    public var isMeaningful: Bool {
        switch tool {
        case .text: return !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        case .number: return !points.isEmpty
        case .pen: return points.count > 1
        case .arrow:
            guard let a = points.first, let b = points.last else { return false }
            return hypot(b.x - a.x, b.y - a.y) >= 8
        case .rectangle, .highlight, .obfuscate:
            return rect.width >= 3 && rect.height >= 3
        }
    }
}

/// Draws annotations into a context whose user space is view points with a top left origin.
/// The live overlay and the exported PNG both go through here, so what you see is what you get.
public enum AnnotationRenderer {
    public static let lineWidth: CGFloat = 5
    /// The white around a line, seen as half of what is left on both sides.
    public static let edgeWidth: CGFloat = 10
    public static let textSize: CGFloat = 20
    public static let numberRadius: CGFloat = 15
    /// Around the text of a text mark.
    public static let tagPadding: CGFloat = 11
    public static let tagHeight: CGFloat = 32
    public static let tagRadius: CGFloat = 12

    public static func draw(_ list: [Annotation], in ctx: CGContext) {
        list.forEach { draw($0, in: ctx) }
    }

    public static func draw(_ a: Annotation, in ctx: CGContext) {
        ctx.saveGState()
        defer { ctx.restoreGState() }
        switch a.tool {
        case .highlight:
            ctx.setBlendMode(.multiply)
            ctx.setFillColor(a.color.with(alpha: 0.45).cgColor)
            ctx.addPath(rounded(a.rect, 3))
            ctx.fillPath()
        case .obfuscate:
            drawPatch(a, in: ctx)
        case .rectangle:
            line(rounded(a.rect, 7), a.color, in: ctx)
        case .arrow:
            guard let p = a.points.first, let q = a.points.last else { return }
            line(arrowPath(from: p, to: q), a.color, in: ctx)
        case .pen:
            line(penPath(a.points), a.color, in: ctx)
        case .number:
            guard let c = a.points.first else { return }
            drawNumber(a.number, at: c, color: a.color, in: ctx)
        case .text:
            guard let anchor = a.points.first else { return }
            drawText(a.text, at: anchor, color: a.color, in: ctx)
        }
    }

    /// A line in its colour with a white edge (a dark one under a pale colour), so it reads on any picture.
    static func line(_ path: CGPath, _ color: RGBA, in ctx: CGContext) {
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        ctx.addPath(path)
        ctx.setLineWidth(edgeWidth)
        ctx.setStrokeColor((color.isPale ? Palette.outline : RGBA(r: 1, g: 1, b: 1)).with(alpha: 0.94).cgColor)
        ctx.strokePath()
        ctx.addPath(path)
        ctx.setLineWidth(lineWidth)
        ctx.setStrokeColor(color.cgColor)
        ctx.strokePath()
    }

    /// A rounded rectangle whose corners never ask for more than there is.
    public static func rounded(_ r: CGRect, _ radius: CGFloat) -> CGPath {
        let c = min(radius, r.width / 2, r.height / 2)
        return CGPath(roundedRect: r, cornerWidth: c, cornerHeight: c, transform: nil)
    }

    /// A shaft from `p` to `q` and an open head at `q`; to be stroked.
    public static func arrowPath(from p: CGPoint, to q: CGPoint) -> CGPath {
        let length = hypot(q.x - p.x, q.y - p.y), angle = atan2(q.y - p.y, q.x - p.x)
        let head = min(24, 8 + length * 0.14)
        let wing = { (turn: CGFloat) in CGPoint(x: q.x - cos(angle + turn) * head, y: q.y - sin(angle + turn) * head) }
        let path = CGMutablePath()
        path.move(to: p)
        path.addLine(to: q)
        path.move(to: wing(0.56))
        path.addLine(to: q)
        path.addLine(to: wing(-0.56))
        return path
    }

    /// The stroke of the pen, with the corners between the points of the mouse taken off.
    static func penPath(_ points: [CGPoint]) -> CGPath {
        let path = CGMutablePath()
        guard let first = points.first else { return path }
        path.move(to: first)
        for (a, b) in zip(points, points.dropFirst()) {
            path.addQuadCurve(to: CGPoint(x: (a.x + b.x) / 2, y: (a.y + b.y) / 2), control: a)
        }
        if let last = points.last { path.addLine(to: last) }
        return path
    }

    /// The words of a text mark; the tag around them is `tagRect`.
    public static func textBounds(_ text: String, at anchor: CGPoint) -> CGRect {
        let m = metrics(makeLine(text))
        return CGRect(x: anchor.x, y: anchor.y, width: m.width, height: m.ascent + m.descent)
    }

    /// The rounded tag of a text mark whose words start at `anchor` (top left of the words).
    public static func tagRect(_ text: String, at anchor: CGPoint) -> CGRect {
        let t = textBounds(text, at: anchor)
        return CGRect(x: t.minX - tagPadding, y: t.midY - tagHeight / 2, width: t.width + 2 * tagPadding, height: tagHeight)
    }

    /// Where the words start when their left end, halfway up, is at `p`: a click puts the text next to the pointer.
    public static func textAnchor(at p: CGPoint) -> CGPoint {
        CGPoint(x: p.x, y: p.y - textBounds("Hg", at: .zero).height / 2)
    }

    static func drawPatch(_ a: Annotation, in ctx: CGContext) {
        let r = a.rect
        ctx.addPath(rounded(r, 4))
        ctx.clip()
        guard let img = a.image else {
            ctx.setFillColor(CGColor(gray: 0.55, alpha: 1))
            ctx.fill(r)
            return
        }
        ctx.translateBy(x: r.minX, y: r.maxY)
        ctx.scaleBy(x: 1, y: -1)
        ctx.interpolationQuality = .high
        ctx.draw(img, in: CGRect(origin: .zero, size: r.size))
    }

    static func drawNumber(_ n: Int, at c: CGPoint, color: RGBA, in ctx: CGContext) {
        let circle = CGRect(x: c.x - numberRadius, y: c.y - numberRadius, width: numberRadius * 2, height: numberRadius * 2)
        ctx.setFillColor(color.cgColor)
        ctx.fillEllipse(in: circle)
        ctx.setStrokeColor(CGColor(gray: 1, alpha: 1))
        ctx.setLineWidth(2.5)
        ctx.strokeEllipse(in: circle)
        let font = boldFont(n < 100 ? 15 : 12)
        let line = makeLine(String(n), font: font)
        write(line, at: CGPoint(x: c.x - metrics(line).width / 2, y: c.y + CTFontGetCapHeight(font) / 2),
              color: color.isPale ? Palette.outline : RGBA(r: 1, g: 1, b: 1), in: ctx)
    }

    static func drawText(_ text: String, at anchor: CGPoint, color: RGBA, in ctx: CGContext) {
        let line = makeLine(text)
        ctx.saveGState()
        // A shadow does not follow the scale of the context by itself. Its y runs up, whatever the context does.
        let k = max(hypot(ctx.ctm.a, ctx.ctm.b), 0.01)
        ctx.setShadow(offset: CGSize(width: 0, height: -2 * k), blur: 8 * k, color: CGColor(srgbRed: 8 / 255, green: 22 / 255, blue: 30 / 255, alpha: 0.26))
        ctx.setFillColor((color.isPale ? Palette.outline : RGBA(r: 1, g: 1, b: 1)).cgColor)
        ctx.addPath(rounded(tagRect(text, at: anchor), tagRadius))
        ctx.fillPath()
        ctx.restoreGState()
        write(line, at: CGPoint(x: anchor.x, y: anchor.y + metrics(line).ascent), color: color, in: ctx)
    }

    /// `baseline` is where the words start, on the line they stand on.
    private static func write(_ line: CTLine, at baseline: CGPoint, color: RGBA, in ctx: CGContext) {
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        ctx.textPosition = baseline
        ctx.setFillColor(color.cgColor)
        ctx.setTextDrawingMode(.fill)
        CTLineDraw(line, ctx)
    }

    private static func metrics(_ line: CTLine) -> (width: CGFloat, ascent: CGFloat, descent: CGFloat) {
        var ascent: CGFloat = 0, descent: CGFloat = 0, leading: CGFloat = 0
        let width = CTLineGetTypographicBounds(line, &ascent, &descent, &leading)
        return (CGFloat(width), ascent, descent)
    }

    static func boldFont(_ size: CGFloat) -> CTFont {
        CTFontCreateUIFontForLanguage(.emphasizedSystem, size, nil) ?? CTFontCreateWithName("Helvetica-Bold" as CFString, size, nil)
    }

    static func makeLine(_ text: String, font: CTFont = boldFont(textSize)) -> CTLine {
        let attrs: [CFString: Any] = [kCTFontAttributeName: font, kCTForegroundColorFromContextAttributeName: true]
        return CTLineCreateWithAttributedString(CFAttributedStringCreate(nil, text as CFString, attrs as CFDictionary))
    }
}
