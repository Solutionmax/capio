import AppKit
import CapioCore
import CoreImage

/// What the canvas draws: the dim with the selection cut out, its edge and corners, the marks, the tag and the hint.
extension CanvasView {
    private static let ci = CIContext()

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.setFillColor(CGColor(srgbRed: 4 / 255, green: 12 / 255, blue: 18 / 255, alpha: isCounting ? min(Prefs.dim.alpha, 0.34) : Prefs.dim.alpha))
        // Nothing of interest on this screen: the pointer or the selection is on another one.
        guard selection != nil || hover != nil || isSelecting else { ctx.fill(bounds); return }
        let r = shown.rect, corner = min(shown.corner, r.width / 2, r.height / 2)
        let hole = CGPath(roundedRect: r, cornerWidth: corner, cornerHeight: corner, transform: nil)
        ctx.addRect(bounds)
        ctx.addPath(hole)
        ctx.fillPath(using: .evenOdd)
        if mode == .text { drawWords(in: ctx, hole: hole) }
        if showsMarks, selection != nil {
            ctx.saveGState()
            ctx.addPath(hole)
            ctx.clip()
            // While it counts down the real screen is there, and what stood under a cover may be somewhere else by now.
            AnnotationRenderer.draw(annotations + (current.map { [$0] } ?? []), over: { if !isCounting { hide.drawCovers(in: $0) } }, in: ctx)
            drawTypingTag(in: ctx)
            if !isCounting { hide.drawLight(in: ctx, area: r) }
            ctx.restoreGState()
        }
        guard !isCounting else { return } // the countdown draws its own edge
        drawEdge(r, corner: corner, in: ctx)
        drawTag(in: ctx)
        if selection == nil, !isSelecting { drawHint() }
    }

    /// A thin white line with a dark hairline outside it, and thick rounded corners.
    private func drawEdge(_ r: CGRect, corner: CGFloat, in ctx: CGContext) {
        let line = { (inset: CGFloat, width: CGFloat, color: CGColor) in
            let q = r.insetBy(dx: -inset, dy: -inset), c = min(corner + inset, q.width / 2, q.height / 2)
            ctx.addPath(CGPath(roundedRect: q, cornerWidth: max(c, 0), cornerHeight: max(c, 0), transform: nil))
            ctx.setLineWidth(width)
            ctx.setStrokeColor(color)
            ctx.strokePath()
        }
        line(2.25, 0.5, CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.35))
        line(1, 2, CGColor(gray: 1, alpha: 0.95))
        guard r.width > 24, r.height > 24 else { return }
        ctx.saveGState()
        ctx.setShadow(offset: .zero, blur: 5, color: CGColor(srgbRed: 0, green: 0.05, blue: 0.08, alpha: 0.4))
        ctx.addPath(Self.corners(r.insetBy(dx: -2, dy: -2).intersection(bounds.insetBy(dx: 2, dy: 2)), radius: corner + 4))
        ctx.setLineWidth(4)
        ctx.setLineCap(.round)
        ctx.setStrokeColor(CGColor(gray: 1, alpha: 1))
        ctx.strokePath()
        ctx.restoreGState()
    }

    /// Four corner pieces with arms of 28 points, shorter on a small selection.
    private static func corners(_ r: CGRect, radius: CGFloat) -> CGPath {
        let path = CGMutablePath(), arm = min(28, r.width / 3, r.height / 3), c = min(radius, arm)
        for (x, y, dx, dy) in [(r.minX, r.minY, 1.0, 1.0), (r.maxX, r.minY, -1, 1), (r.maxX, r.maxY, -1, -1), (r.minX, r.maxY, 1, -1)] {
            path.move(to: CGPoint(x: x, y: y + dy * arm))
            path.addArc(tangent1End: CGPoint(x: x, y: y), tangent2End: CGPoint(x: x + dx * arm, y: y), radius: c)
            path.addLine(to: CGPoint(x: x + dx * arm, y: y))
        }
        return path
    }

    // MARK: tag

    private var tagText: NSAttributedString {
        let size = selection ?? hover?.rect ?? shown.rect
        let isAiming = selection == nil && !isSelecting
        let name = isAiming ? hover?.name ?? "" : mode == .fullPage ? "Full page" : mode == .text ? "Text" : isAgain ? "Same area" : ""
        let text = NSMutableAttributedString(string: name.isEmpty ? "" : name + "  ", attributes: [.font: NSFont.systemFont(ofSize: 13, weight: .semibold), .foregroundColor: NSColor.white])
        text.append(NSAttributedString(string: "\(Int(size.width.rounded())) × \(Int(size.height.rounded()))",
                                       attributes: [.font: NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .semibold), .foregroundColor: NSColor.white]))
        return text
    }

    /// Where the tag is now; it goes along with the edge.
    var tagFrame: CGRect { tagFrame(at: shown.rect) }

    /// Where it will be when the edge has arrived there.
    func tagFrame(at r: CGRect) -> CGRect {
        let t = tagText.size(), size = CGSize(width: ceil(t.width) + 22, height: 28)
        return CGRect(origin: BarPlace.tag(size: size, selection: r, in: bounds, top: safeAreaInsets.top).origin, size: size)
    }

    private func drawTag(in ctx: CGContext) {
        let r = tagFrame, text = tagText
        ctx.setFillColor(CGColor(srgbRed: 12 / 255, green: 20 / 255, blue: 27 / 255, alpha: 0.88))
        ctx.addPath(CGPath(roundedRect: r, cornerWidth: 14, cornerHeight: 14, transform: nil))
        ctx.fillPath()
        text.draw(at: CGPoint(x: r.minX + 11, y: r.midY - text.size().height / 2))
    }

    /// At the bottom while nothing is selected: what a drag and a click do.
    private func drawHint() {
        let target = hover?.isWindow == true ? "this window" : "the whole screen"
        let parts = mode == .text ? textHint(target)
            : [quick ? "Drag to capture an area" : "Drag to select an area", "Click to \(quick ? "capture" : "take") \(target)", "Esc to cancel"]
        let font = NSFont.systemFont(ofSize: 13.5, weight: .medium)
        let text = NSMutableAttributedString()
        for part in parts {
            if text.length > 0 {
                text.append(NSAttributedString(string: "     |     ", attributes: [.font: font, .foregroundColor: NSColor(white: 1, alpha: 0.25)]))
            }
            text.append(NSAttributedString(string: part, attributes: [.font: font, .foregroundColor: NSColor.white]))
        }
        let size = text.size()
        let r = CGRect(x: bounds.midX - size.width / 2 - 22, y: bounds.maxY - 132, width: size.width + 44, height: 40)
        NSColor(srgbRed: 12 / 255, green: 20 / 255, blue: 27 / 255, alpha: 0.88).setFill()
        NSBezierPath(roundedRect: r, xRadius: 20, yRadius: 20).fill()
        text.draw(at: CGPoint(x: r.minX + 22, y: r.midY - size.height / 2))
    }

    // MARK: blur

    /// The patch under a blur mark, pixelated from the frozen picture so the export cannot be undone.
    func pixelated(_ a: Annotation) -> Annotation {
        let r = a.rect.intersection(selection ?? bounds)
        let px = SelectionMath.pixelRect(r, scale: frozen.scale)
        guard !r.isEmpty, let crop = frozen.image.cropping(to: px) else { return a }
        let block = max(9 * frozen.scale, min(px.width, px.height) / 6)
        let input = CIImage(cgImage: crop).clampedToExtent()
        guard let filter = CIFilter(name: "CIPixellate", parameters: [
            kCIInputImageKey: input, kCIInputScaleKey: block, kCIInputCenterKey: CIVector(x: 0, y: 0),
        ]), let out = filter.outputImage,
            let cg = Self.ci.createCGImage(out, from: CGRect(origin: .zero, size: px.size)) else { return a }
        return Annotation(tool: .obfuscate, color: a.color, points: [r.origin, CGPoint(x: r.maxX, y: r.maxY)], image: cg)
    }
}

/// Typing a text mark: a text field without looks of its own, on the tag the mark will have.
extension CanvasView: NSTextFieldDelegate {
    private static let placeholder = "Type, then Return"

    func beginText(at p: CGPoint) {
        textAnchor = AnnotationRenderer.textAnchor(at: p)
        let f = NSTextField(frame: .zero)
        f.isBordered = false
        f.drawsBackground = false
        f.focusRingType = .none
        f.font = NSFont.systemFont(ofSize: AnnotationRenderer.textSize, weight: .bold)
        f.textColor = Theme.ns(tools.inks[.text])
        f.placeholderString = Self.placeholder
        f.appearance = NSAppearance(named: tools.inks[.text].isPale ? .darkAqua : .aqua)
        f.delegate = self
        f.target = self
        f.action = #selector(textDone)
        addSubview(f)
        textField = f
        fitText()
        window?.makeFirstResponder(f)
        needsDisplay = true
    }

    private var typingTag: CGRect {
        let text = textField?.stringValue ?? ""
        return AnnotationRenderer.tagRect(text.isEmpty ? Self.placeholder : text, at: textAnchor)
    }

    /// The field over the words of the tag; a text field starts its text two points in.
    private func fitText() {
        guard let f = textField else { return }
        let tag = typingTag, height = f.intrinsicContentSize.height
        f.frame = CGRect(x: textAnchor.x - 2, y: tag.midY - height / 2, width: tag.width - AnnotationRenderer.tagPadding + 8, height: height)
    }

    /// White under the words with a ring in their colour, so you see it is not done yet.
    private func drawTypingTag(in ctx: CGContext) {
        guard textField != nil else { return }
        let c = tools.inks[.text]
        ctx.addPath(CGPath(roundedRect: typingTag, cornerWidth: AnnotationRenderer.tagRadius, cornerHeight: AnnotationRenderer.tagRadius, transform: nil))
        ctx.setFillColor(c.isPale ? Palette.outline.cgColor : CGColor(gray: 1, alpha: 1))
        ctx.setStrokeColor(c.cgColor)
        ctx.setLineWidth(2)
        ctx.drawPath(using: .fillStroke)
    }

    @objc private func textDone() {
        commitText()
        window?.makeFirstResponder(self)
    }

    /// Esc while typing drops the text and goes back to the canvas.
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(NSResponder.cancelOperation(_:)) else { return false }
        textField?.removeFromSuperview()
        textField = nil
        window?.makeFirstResponder(self)
        needsDisplay = true
        return true
    }

    func controlTextDidChange(_ obj: Notification) {
        fitText()
        needsDisplay = true
    }

    func commitText() {
        guard let f = textField else { return }
        textField = nil // removing it ends the editing, which must not come back here
        let a = Annotation(tool: .text, color: tools.inks[.text], points: [textAnchor], text: f.stringValue)
        if a.isMeaningful { add(a) }
        f.removeFromSuperview()
        needsDisplay = true
    }
}
