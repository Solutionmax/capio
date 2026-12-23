import CoreGraphics
import CoreText

/// The solid covers over private details. Never a blur: nothing of what was there is left in the picture.
/// Live and in the file they are drawn here, in a context with a top left origin.
public enum Covers {
    private static let fill = RGBA(hex: 0xDEDEFC), edge = RGBA(hex: 0xC3C3F7), ink = RGBA(hex: 0x3A3BB4), dark = RGBA(hex: 0x23272F)
    public static let radius: CGFloat = 8

    /// The box of the words with a little room, so no letter looks out. `unit` is one point in the context.
    public static func frame(_ box: CGRect, unit: CGFloat = 1) -> CGRect { box.insetBy(dx: -3 * unit, dy: -2 * unit) }

    /// `shut`: how far it is closed, from the left (0 to 1), for the movement.
    public static func draw(_ d: PrivateDetail, style: CoverChoice, unit: CGFloat = 1, shut: CGFloat = 1, in ctx: CGContext) {
        let whole = frame(d.box, unit: unit), k = min(max(shut, 0), 1)
        let r = CGRect(x: whole.minX, y: whole.minY, width: whole.width * k, height: whole.height)
        guard r.width > 0 else { return }
        ctx.saveGState()
        defer { ctx.restoreGState() }
        ctx.addPath(AnnotationRenderer.rounded(r, radius * unit))
        ctx.setFillColor((style == .plain ? dark : fill).cgColor)
        ctx.fillPath()
        guard style == .label else { return }
        ctx.addPath(AnnotationRenderer.rounded(r.insetBy(dx: unit / 2, dy: unit / 2), radius * unit))
        ctx.setStrokeColor(edge.cgColor)
        ctx.setLineWidth(unit)
        ctx.strokePath()
        let font = AnnotationRenderer.boldFont(min(11.5 * unit, whole.height * 0.7)), line = AnnotationRenderer.makeLine(d.kind.label, font: font)
        let width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil))
        guard width + 6 * unit <= r.width else { return }
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        ctx.textPosition = CGPoint(x: r.midX - width / 2, y: r.midY + CTFontGetCapHeight(font) / 2)
        ctx.setFillColor(ink.cgColor)
        CTLineDraw(line, ctx)
    }

    public static func draw(_ list: [PrivateDetail], style: CoverChoice, unit: CGFloat = 1, in ctx: CGContext) {
        list.forEach { draw($0, style: style, unit: unit, in: ctx) }
    }
}

extension AnnotationRenderer {
    /// Marks with the covers in between: a blur patch is made from the picture itself, so it lies under them, or it would show
    /// what they hide. Everything else goes over them.
    public static func draw(_ list: [Annotation], over covers: (CGContext) -> Void, in ctx: CGContext) {
        draw(list.filter { $0.tool == .obfuscate }, in: ctx)
        covers(ctx)
        draw(list.filter { $0.tool != .obfuscate }, in: ctx)
    }
}
