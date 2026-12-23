import CoreGraphics
import CoreText
import Foundation

/// One step as it is on the page.
public struct StepItem: Equatable, Sendable {
    public let number: Int
    public let title: String
    /// Empty: no line for it.
    public let note: String
    /// The part of the screen in the picture, in points, and where in it was clicked.
    public let picture: CGSize
    public let click: CGPoint
    /// The words that were clicked.
    public let label: CGRect?
    /// The window in the picture: where its corners are the corners of the picture, those are rounder.
    public let window: CGRect?
    /// See `StepArrow.busy`.
    public let busy: [CGFloat]

    public init(number: Int, title: String, note: String = "", picture: CGSize, click: CGPoint, label: CGRect? = nil, window: CGRect? = nil, busy: [CGFloat] = []) {
        self.number = number; self.title = title; self.note = note; self.picture = picture
        self.click = click; self.label = label; self.window = window; self.busy = busy
    }
}

/// Where everything of a step is, from the top left of its own block.
public struct StepBlock: Equatable, Sendable {
    public let height: CGFloat
    public let badge: CGPoint
    public let title: CGRect
    public let note: CGRect?
    public let picture: CGRect
    /// Page points for a point of the screen.
    public let zoom: CGFloat
    public let arrow: StepArrow
}

/// The page of a guide: white, one column, the numbers hanging to the left of it. This is what is on the screen, in the
/// picture and in the PDF: all three are drawn here, in a context with a top left origin, in points of a page of 860 wide.
public enum StepPage {
    public static let width: CGFloat = 860
    /// The one line everything starts on; the numbers are left of it.
    public static let left: CGFloat = 76
    public static let column: CGFloat = 728
    public static let top: CGFloat = 60, bottom: CGFloat = 68
    /// Between two steps.
    public static let gap: CGFloat = 56
    /// Under the name of the guide, on top of the first step.
    static let underHead: CGFloat = 38
    static let overNote: CGFloat = 5, overPicture: CGFloat = 17
    static let tallest: CGFloat = 700
    static let radius: CGFloat = 12

    // MARK: places

    /// The place for the name of the guide; `height` 0 without one.
    public static func head(_ text: String) -> CGRect { CGRect(x: left, y: top, width: column, height: StepText.head.height(text, width: column)) }

    /// From the top of the page to the first step.
    public static func start(_ head: String) -> CGFloat { head.isEmpty ? top : self.head(head).maxY + underHead }

    /// `squeeze`: pictures this much smaller, to fit a sheet of paper.
    public static func block(_ s: StepItem, squeeze: CGFloat = 1) -> StepBlock {
        let title = CGRect(x: left, y: 0, width: column, height: StepText.title.height(s.title, width: column))
        let note = s.note.isEmpty ? nil : CGRect(x: left, y: title.maxY + overNote, width: column, height: StepText.note.height(s.note, width: column))
        let size = CGSize(width: max(s.picture.width, 1), height: max(s.picture.height, 1))
        // Never larger than it was on the screen.
        let zoom = min(1, column / size.width, tallest / size.height) * squeeze
        let picture = CGRect(x: left, y: ((note ?? title).maxY + overPicture).rounded(), width: (size.width * zoom).rounded(), height: (size.height * zoom).rounded())
        let at = { (p: CGPoint) in CGPoint(x: picture.minX + p.x * zoom, y: picture.minY + p.y * zoom) }
        let label = s.label.map { CGRect(origin: at($0.origin), size: CGSize(width: $0.width * zoom, height: $0.height * zoom)) }
        return StepBlock(height: picture.maxY, badge: CGPoint(x: left - 36, y: StepText.title.lineHeight / 2), title: title, note: note, picture: picture,
                         zoom: zoom, arrow: StepArrow.place(click: at(s.click), label: label, in: picture, busy: s.busy))
    }

    public static func height(_ head: String, _ steps: [StepItem]) -> CGFloat {
        start(head) + steps.map { block($0).height }.reduce(0, +) + gap * CGFloat(max(steps.count - 1, 0)) + bottom
    }

    // MARK: drawing

    public static func draw(head text: String, in ctx: CGContext) { StepText.head.draw(text, in: head(text), ctx) }

    /// A step from the top of its block. `skips`: the text that is being typed on the screen, which is drawn there.
    public static func draw(_ s: StepItem, _ b: StepBlock, picture: CGImage?, accent: RGBA, skips: StepText? = nil, in ctx: CGContext) {
        AnnotationRenderer.drawNumber(s.number, at: b.badge, color: accent, in: ctx)
        if skips != .title { StepText.title.draw(s.title, in: b.title, ctx) }
        if let note = b.note, skips != .note { StepText.note.draw(s.note, in: note, ctx) }
        draw(picture, s, b, in: ctx)
        ctx.saveGState()
        ctx.addPath(outline(s, b))
        ctx.clip()
        AnnotationRenderer.draw(Annotation(tool: .arrow, color: accent, points: [b.arrow.tail, b.arrow.tip]), in: ctx)
        AnnotationRenderer.drawNumber(s.number, at: b.arrow.badge, color: accent, in: ctx)
        ctx.restoreGState()
    }

    /// With a soft shadow under it and a thin line round it, so a white window does not run into the page.
    private static func draw(_ picture: CGImage?, _ s: StepItem, _ b: StepBlock, in ctx: CGContext) {
        let path = outline(s, b), k = max(hypot(ctx.ctm.a, ctx.ctm.b), 0.01), white = CGColor(gray: 1, alpha: 1)
        for (down, blur, alpha) in [(9.0, 26.0, 0.13), (1.0, 3.0, 0.10)] {
            ctx.saveGState()
            ctx.setShadow(offset: CGSize(width: 0, height: -down * k), blur: blur * k, color: CGColor(srgbRed: 0.05, green: 0.09, blue: 0.14, alpha: alpha))
            ctx.addPath(path)
            ctx.setFillColor(white)
            ctx.fillPath()
            ctx.restoreGState()
        }
        ctx.saveGState()
        ctx.addPath(path)
        ctx.clip()
        if let picture {
            ctx.interpolationQuality = .high
            ctx.translateBy(x: b.picture.minX, y: b.picture.maxY)
            ctx.scaleBy(x: 1, y: -1)
            ctx.draw(picture, in: CGRect(origin: .zero, size: b.picture.size))
        } else {
            ctx.setFillColor(RGBA(hex: 0xF0F2F4).cgColor)
            ctx.fill(b.picture)
        }
        ctx.restoreGState()
        ctx.addPath(path)
        ctx.setStrokeColor(RGBA(hex: 0x14181D).with(alpha: 0.16).cgColor)
        ctx.setLineWidth(1)
        ctx.strokePath()
    }

    /// The edge of a picture. The corners of a window are rounder than those of a piece cut out of one.
    public static func outline(_ s: StepItem, _ b: StepBlock) -> CGPath {
        let r = b.picture, most = min(r.width, r.height) / 2
        let isCorner = { (x: CGFloat, y: CGFloat) in s.window.map { w in [w.minX, w.maxX].contains { abs($0 - x) < 2 } && [w.minY, w.maxY].contains { abs($0 - y) < 2 } } ?? false }
        let radius = { (x: CGFloat, y: CGFloat) in min(isCorner(x, y) ? max(windowRadius * b.zoom, Self.radius) : Self.radius, most) }
        let path = CGMutablePath(), w = s.picture.width, h = s.picture.height
        path.move(to: CGPoint(x: r.midX, y: r.minY))
        path.addArc(tangent1End: CGPoint(x: r.maxX, y: r.minY), tangent2End: CGPoint(x: r.maxX, y: r.midY), radius: radius(w, 0))
        path.addArc(tangent1End: CGPoint(x: r.maxX, y: r.maxY), tangent2End: CGPoint(x: r.midX, y: r.maxY), radius: radius(w, h))
        path.addArc(tangent1End: CGPoint(x: r.minX, y: r.maxY), tangent2End: CGPoint(x: r.minX, y: r.midY), radius: radius(0, h))
        path.addArc(tangent1End: CGPoint(x: r.minX, y: r.minY), tangent2End: CGPoint(x: r.midX, y: r.minY), radius: radius(0, 0))
        path.closeSubpath()
        return path
    }

    /// Of the windows of macOS 26. A window with smaller corners loses nothing that matters.
    static let windowRadius: CGFloat = 26
}
