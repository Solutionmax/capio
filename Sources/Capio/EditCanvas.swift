import AppKit
import CapioCore
import CoreImage

/// The picture in the Edit Image window, with new drawings on top. Drawings are kept in picture points
/// (top left origin), the space `Exporter.render` uses, so the saved file looks like the window at any size.
/// Old drawings are part of the picture: they can be drawn over, not moved.
final class EditCanvas: NSView, NSTextFieldDelegate {
    let image: CGImage
    /// Pixels per picture point, from the file's density.
    let scale: CGFloat
    /// The picture in points.
    let size: CGSize
    private(set) var tool: Tool = .arrow
    private(set) var color: RGBA = Prefs.drawColor
    private(set) var annotations: [Annotation] = []
    private var current: Annotation?
    private var textField: NSTextField?
    private var textAnchor: CGPoint = .zero
    var onChange: (() -> Void)?
    var onCancel: (() -> Void)?
    var onSave: (() -> Void)?
    private static let ci = CIContext()

    init(image: CGImage, scale: CGFloat) {
        self.image = image
        self.scale = max(scale, 1)
        size = CGSize(width: CGFloat(image.width) / self.scale, height: CGFloat(image.height) / self.scale)
        super.init(frame: .zero)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    var canUndo: Bool { !annotations.isEmpty }
    /// Something to save: a drawing, or text still being typed.
    var hasChanges: Bool { !annotations.isEmpty || !(textField?.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true) }

    /// Where the picture sits: fitted into the view, centred, never enlarged.
    var pictureRect: CGRect {
        guard size.width > 0, size.height > 0 else { return .zero }
        let fit = min(bounds.width / size.width, bounds.height / size.height, 1)
        let w = (size.width * fit).rounded(), h = (size.height * fit).rounded()
        return CGRect(x: ((bounds.width - w) / 2).rounded(), y: ((bounds.height - h) / 2).rounded(), width: w, height: h)
    }

    private var zoom: CGFloat { size.width > 0 ? pictureRect.width / size.width : 1 }
    private var pictureBounds: CGRect { CGRect(origin: .zero, size: size) }

    private func toPicture(_ v: CGPoint) -> CGPoint {
        let r = pictureRect
        return CGPoint(x: (v.x - r.minX) / zoom, y: (v.y - r.minY) / zoom)
    }

    private func toView(_ p: CGPoint) -> CGPoint {
        let r = pictureRect
        return CGPoint(x: r.minX + p.x * zoom, y: r.minY + p.y * zoom)
    }

    override func setFrameSize(_ newSize: NSSize) {
        commitText()
        super.setFrameSize(newSize)
        window?.invalidateCursorRects(for: self)
    }

    // MARK: drawing

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let r = pictureRect
        ctx.saveGState()
        ctx.translateBy(x: r.minX, y: r.maxY)
        ctx.scaleBy(x: 1, y: -1)
        ctx.interpolationQuality = .high
        ctx.draw(image, in: CGRect(origin: .zero, size: r.size))
        ctx.restoreGState()

        ctx.saveGState()
        ctx.clip(to: r)
        ctx.translateBy(x: r.minX, y: r.minY)
        ctx.scaleBy(x: zoom, y: zoom)
        AnnotationRenderer.draw(annotations + (current.map { [$0] } ?? []), in: ctx)
        ctx.restoreGState()

        ctx.setStrokeColor(CGColor(gray: 0, alpha: 0.25))
        ctx.setLineWidth(1)
        ctx.stroke(r.insetBy(dx: -0.5, dy: -0.5))
    }

    override func resetCursorRects() {
        addCursorRect(pictureRect, cursor: tool == .text ? .iBeam : .crosshair)
    }

    // MARK: mouse

    override func mouseDown(with e: NSEvent) {
        commitText()
        window?.makeFirstResponder(self)
        let v = convert(e.locationInWindow, from: nil)
        guard pictureRect.contains(v) else { return }
        let p = SelectionMath.clamp(toPicture(v), to: pictureBounds)
        switch tool {
        case .number:
            let next = annotations.filter { $0.tool == .number }.count + 1
            annotations.append(Annotation(tool: .number, color: color, points: [p], number: next))
            changed()
        case .text:
            beginText(at: p)
        case .highlight:
            current = Annotation(tool: .highlight, color: color == Palette.indigo ? Palette.yellow : color, points: [p, p])
        default:
            current = Annotation(tool: tool, color: color, points: [p, p])
        }
    }

    override func mouseDragged(with e: NSEvent) {
        guard let c = current else { return }
        let q = SelectionMath.clamp(toPicture(convert(e.locationInWindow, from: nil)), to: pictureBounds)
        current = c.tool == .pen ? c.with(points: c.points + [q]) : c.with(points: [c.points[0], q])
        needsDisplay = true
    }

    override func mouseUp(with e: NSEvent) {
        guard let c = current else { return }
        current = nil
        if c.isMeaningful { annotations.append(c.tool == .obfuscate ? pixelated(c) : c) }
        changed()
    }

    /// The patch under an obfuscate mark, pixelated from the picture itself so the saved file cannot be undone.
    private func pixelated(_ a: Annotation) -> Annotation {
        let r = a.rect.intersection(pictureBounds)
        let px = SelectionMath.pixelRect(r, scale: scale)
        guard !r.isEmpty, let crop = image.cropping(to: px) else { return a }
        let block = max(9 * scale, min(px.width, px.height) / 6)
        guard let filter = CIFilter(name: "CIPixellate", parameters: [
            kCIInputImageKey: CIImage(cgImage: crop).clampedToExtent(), kCIInputScaleKey: block, kCIInputCenterKey: CIVector(x: 0, y: 0),
        ]), let out = filter.outputImage,
            let cg = Self.ci.createCGImage(out, from: CGRect(origin: .zero, size: px.size)) else { return a }
        return Annotation(tool: .obfuscate, color: a.color, points: [r.origin, CGPoint(x: r.maxX, y: r.maxY)], image: cg)
    }

    // MARK: text

    private func beginText(at p: CGPoint) {
        let v = toView(p)
        let f = NSTextField(frame: NSRect(x: v.x - 3, y: v.y - 3, width: 280, height: AnnotationRenderer.textSize * zoom + 10))
        f.isBordered = false
        f.drawsBackground = false
        f.focusRingType = .none
        f.font = NSFont.systemFont(ofSize: AnnotationRenderer.textSize * zoom, weight: .bold)
        f.textColor = Theme.ns(color)
        f.placeholderString = "Type, then Return"
        f.delegate = self
        f.target = self
        f.action = #selector(textDone)
        addSubview(f)
        window?.makeFirstResponder(f)
        textField = f
        textAnchor = p
    }

    @objc private func textDone() {
        commitText()
        window?.makeFirstResponder(self)
    }

    /// Esc while typing drops the text and goes back to the picture.
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(NSResponder.cancelOperation(_:)) else { return false }
        textField?.removeFromSuperview()
        textField = nil
        window?.makeFirstResponder(self)
        changed()
        return true
    }

    func controlTextDidChange(_ obj: Notification) {
        guard let f = textField else { return }
        f.sizeToFit()
        f.frame.size.width = max(f.frame.width + 20, 120)
        onChange?()
    }

    private func commitText() {
        guard let f = textField else { return }
        let a = Annotation(tool: .text, color: color, points: [textAnchor], text: f.stringValue)
        if a.isMeaningful { annotations.append(a) }
        f.removeFromSuperview()
        textField = nil
        changed()
    }

    // MARK: keys, tools, colours

    /// The overlay's keys: a tool letter, 1 to 5 for a colour, ⌘Z. Return saves, Esc cancels.
    override func keyDown(with e: NSEvent) {
        switch e.keyCode {
        case 53: onCancel?(); return
        case 36, 76: onSave?(); return
        default: break
        }
        let chars = e.charactersIgnoringModifiers ?? ""
        if e.modifierFlags.contains(.command) {
            if chars == "z" { undoLast() } else { super.keyDown(with: e) }
            return
        }
        if let t = Tool.forKey(chars) { pick(tool: t); return }
        if let n = Int(chars), (1...Palette.all.count).contains(n) { pick(color: Palette.all[n - 1].color); return }
        super.keyDown(with: e)
    }

    /// ⌘Z through the Edit menu reaches the canvas here.
    @objc func undo(_ sender: Any?) { undoLast() }

    /// From the strip or a key. The keys stay with the picture afterwards, also after a click in the strip.
    func pick(tool t: Tool) {
        commitText()
        tool = t
        window?.invalidateCursorRects(for: self)
        window?.makeFirstResponder(self)
        changed()
    }

    /// While typing, the text takes the new colour and keeps the keyboard.
    func pick(color c: RGBA) {
        color = c
        if let f = textField { f.textColor = Theme.ns(c) } else { window?.makeFirstResponder(self) }
        changed()
    }

    func undoLast() {
        guard !annotations.isEmpty else { return }
        annotations.removeLast()
        if textField == nil { window?.makeFirstResponder(self) }
        changed()
    }

    private func changed() {
        needsDisplay = true
        onChange?()
    }

    /// Snapshot run: drawings without the mouse.
    func demo(annotations list: [Annotation], tool t: Tool) {
        annotations = list.map { $0.tool == .obfuscate ? pixelated($0) : $0 }
        tool = t
        changed()
    }

    /// The picture with the new drawings burnt in, at full pixel size.
    func export() -> CGImage? {
        commitText()
        return Exporter.render(image, selection: pictureBounds, scale: scale, annotations: annotations)
    }
}
