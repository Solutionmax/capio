import AppKit
import CapioCore

/// Text: every word that was read lights up, and the edge goes to the block of words or the code under the pointer.
extension CanvasView {
    private static let room: CGFloat = 10, near: CGFloat = 24

    /// The reading is done, or something else is made.
    func wordsCame() {
        if mode == .text, blocks.isEmpty, let read = reader.result {
            blocks = read.codes.map { Hover(rect: $0.box.insetBy(dx: -Self.room, dy: -Self.room).intersection(bounds), name: $0.isSquare ? "QR code" : "Barcode", isWindow: false, isText: true) }
                + ReadText.blocks(read.lines).map { Hover(rect: ReadText.box(of: $0).insetBy(dx: -Self.room, dy: -Self.room).intersection(bounds), name: "Text", isWindow: false, isText: true) }
        }
        pointAgain()
    }

    /// The smallest one here, else the nearest one close by: words are thin, you do not have to be exactly on them.
    func block(at p: CGPoint) -> Hover? {
        let here = blocks.filter { $0.rect.contains(p) }.min { $0.rect.width * $0.rect.height < $1.rect.width * $1.rect.height }
        func distance(_ r: CGRect) -> CGFloat { hypot(max(r.minX - p.x, 0, p.x - r.maxX), max(r.minY - p.y, 0, p.y - r.maxY)) }
        return here ?? blocks.map { ($0, distance($0.rect)) }.filter { $0.1 <= Self.near }.min { $0.1 < $1.1 }?.0
    }

    func drawWords(in ctx: CGContext, hole: CGPath) {
        guard let read = reader.result else { return }
        for isInside in [false, true] {
            ctx.saveGState()
            if !isInside { ctx.addRect(bounds) }
            ctx.addPath(hole)
            ctx.clip(using: isInside ? .winding : .evenOdd)
            ctx.setFillColor(Theme.accent.withAlphaComponent(isInside ? 0.28 : 0.34).cgColor)
            for word in read.lines.lazy.flatMap(\.words) { ctx.addPath(AnnotationRenderer.rounded(word.box.insetBy(dx: -2, dy: -1), 5)) }
            for code in read.codes { ctx.addPath(AnnotationRenderer.rounded(code.box.insetBy(dx: -4, dy: -4), 8)) }
            ctx.fillPath()
            ctx.restoreGState()
        }
    }

    func textHint(_ target: String) -> [String] {
        guard reader.result != nil else { return ["Reading the text", "Drag over what you want", "Esc to cancel"] }
        let what = hover?.isText == true ? hover?.name == "Text" ? "this text" : "what is in this code" : "all text in \(target)"
        return ["Drag over the text you want", "Click to copy \(what)", "Esc to cancel"]
    }

    /// What was read in this area.
    static func inside(_ area: CGRect, _ read: Reading) -> (lines: [TextLine], codes: [ReadCode]) {
        (ReadText.lines(read.lines, in: area), read.codes.filter { area.contains(CGPoint(x: $0.box.midX, y: $0.box.midY)) })
    }
}
