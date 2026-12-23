import AppKit
import CapioCore
import CoreImage

/// The picture in the large view, with new marks on top. Marks are kept in picture points (top left origin), the space
/// `Exporter.render` uses, so what is saved looks like what is on the screen at any size. Marks that were saved before
/// are part of the picture: they can be drawn over, not moved.
final class LookPicture: NSView {
    /// Pixels per picture point, from the density of the file.
    let scale: CGFloat
    /// The picture in points.
    let size: CGSize
    let tools: DrawModel
    /// Nil until it is read; until then a small version stands in for it.
    private(set) var image: CGImage?
    private(set) var annotations: [Annotation] = [] { didSet { changed() } }
    /// What is private in it. Covers that were saved before are part of the picture, like marks.
    let hide = HideModel()
    let reader = PictureReader()
    private(set) var current: Annotation?
    /// How far a long picture is scrolled, in picture points.
    private(set) var scrolled: CGFloat = 0
    var textField: NSTextField?
    var textAnchor: CGPoint = .zero
    /// Marks came or went, or text is being typed.
    var onChange: () -> Void = {}
    /// Follows a long picture; off while it flies.
    var isLive = false { didSet { layoutParts() } }

    private var tiles: [Tile] = []
    private let marks = Marks()
    private let thumb = NSView()
    private static let ci = CIContext()

    /// `pixels`: the size of the picture; `small` is what shows until `show(_:)`.
    init(pixels: CGSize, scale: CGFloat, small: CGImage?, tools: DrawModel) {
        self.scale = max(scale, 1)
        self.tools = tools
        size = CGSize(width: max(pixels.width, 1) / self.scale, height: max(pixels.height, 1) / self.scale)
        super.init(frame: .zero)
        wantsLayer = true
        layer?.backgroundColor = .white
        marks.owner = self
        thumb.wantsLayer = true
        thumb.layer?.backgroundColor = CGColor(srgbRed: 0.08, green: 0.1, blue: 0.13, alpha: 0.45)
        thumb.layer?.cornerRadius = 3
        addSubview(marks)
        addSubview(thumb)
        if let small { setTiles([Tile(small, part: CGRect(x: 0, y: 0, width: 1, height: 1))]) }
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel("Screenshot")
        tools.onTool = { [weak self] _ in self?.commitText(); self?.updateCursor() }
        tools.onColor = { [weak self] tool, color in self?.recolour(tool, color) }
        tools.onUndo = { [weak self] in self?.undo() }
        hide.view = self
        hide.onDraw = { [weak self] in self?.redrawMarks() }
        hide.onChange = { [weak self] in self?.changed() }
    }

    private func changed() {
        tools.canUndo = !annotations.isEmpty || hide.isOn
        onChange()
    }

    /// Hide, and X.
    func hidePrivate() { hide.hide(marks: annotations.count) }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// The picture itself is read. In pieces: one very long picture is more than the graphics card takes at once.
    func show(_ full: CGImage) {
        image = full
        let piece = 4_096, h = full.height
        setTiles(stride(from: 0, to: h, by: piece).compactMap { y in
            let r = CGRect(x: 0, y: y, width: full.width, height: min(piece, h - y))
            return full.cropping(to: r).map { Tile($0, part: CGRect(x: 0, y: r.minY / CGFloat(h), width: 1, height: r.height / CGFloat(h))) }
        })
    }

    private func setTiles(_ next: [Tile]) {
        let old = tiles
        tiles = next
        next.forEach { addSubview($0, positioned: .below, relativeTo: marks) }
        layoutParts()
        old.forEach { $0.removeFromSuperview() }
    }

    // MARK: where things are

    /// View points per picture point: the picture fills the view, from the top.
    var zoom: CGFloat { max(bounds.width / size.width, bounds.height / size.height, 0.001) }
    /// How much taller the picture is than what shows of it, in picture points.
    private var below: CGFloat { max(size.height - bounds.height / zoom, 0) }
    var isLong: Bool { below > 1 }
    var pictureBounds: CGRect { CGRect(origin: .zero, size: size) }
    /// The part that shows, in picture points.
    private var visiblePart: CGRect { CGRect(x: 0, y: scrolled, width: size.width, height: min(bounds.height / zoom, size.height)) }
    private var sideways: CGFloat { (bounds.width - size.width * zoom) / 2 }

    func toPicture(_ v: CGPoint) -> CGPoint { CGPoint(x: (v.x - sideways) / zoom, y: v.y / zoom + scrolled) }
    func toView(_ p: CGPoint) -> CGPoint { CGPoint(x: p.x * zoom + sideways, y: (p.y - scrolled) * zoom) }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        layoutParts()
    }

    private func layoutParts() {
        // Before it is in a window it has no size, and nothing has a place.
        guard bounds.width > 0, bounds.height > 0 else { return }
        let k = zoom, unit = window?.backingScaleFactor ?? 2
        // On whole pixels, else a line shows between two pieces.
        let edge = { (y: CGFloat) in (((y * self.size.height - self.scrolled) * k) * unit).rounded() / unit }
        for t in tiles {
            let top = edge(t.part.minY), bottom = edge(t.part.maxY)
            t.frame = CGRect(x: sideways, y: top, width: size.width * k, height: bottom - top)
        }
        marks.frame = bounds
        marks.needsDisplay = true
        let share = size.height > 0 ? bounds.height / zoom / size.height : 1
        thumb.isHidden = !isLive || !isLong
        thumb.frame = CGRect(x: bounds.width - 11, y: 6 + scrolled * zoom * share, width: 6, height: max(bounds.height * share - 12, 24))
    }

    /// `d` in view points.
    func scroll(by d: CGFloat) {
        guard isLong else { return }
        commitText()
        scrolled = min(max(scrolled + d / zoom, 0), below)
        layoutParts()
    }

    /// Back at the top, where the card starts too.
    func scrollToTop() { scrolled = 0; layoutParts() }

    override func scrollWheel(with e: NSEvent) { scroll(by: -e.scrollingDeltaY * (e.hasPreciseScrollingDeltas ? 1 : 20)) }

    // MARK: mouse

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseMoved(with e: NSEvent) { updateCursor() }
    override func mouseExited(with e: NSEvent) { NSCursor.arrow.set() }

    private func updateCursor() {
        guard isLive, let window, case let p = convert(window.mouseLocationOutsideOfEventStream, from: nil), bounds.contains(p) else { NSCursor.arrow.set(); return }
        guard let tool = tools.tool else { (hide.isOver(toPicture(p)) ? NSCursor.pointingHand : .arrow).set(); return }
        (tool == .text ? NSCursor.iBeam : NSCursor.crosshair).set()
    }

    override func mouseDown(with e: NSEvent) {
        commitText()
        tools.showsColours = false
        guard isLive else { return }
        guard let tool = tools.tool else { _ = hide.toggle(at: toPicture(convert(e.locationInWindow, from: nil))); return }
        let p = SelectionMath.clamp(toPicture(convert(e.locationInWindow, from: nil)), to: visiblePart)
        switch tool {
        case .number:
            annotations.append(Annotation(tool: .number, color: tools.inks[tool], points: [p], number: annotations.filter { $0.tool == .number }.count + 1))
            marks.needsDisplay = true
        case .text:
            beginText(at: p)
        default:
            current = Annotation(tool: tool, color: tools.inks[tool], points: [p, p])
        }
    }

    override func mouseDragged(with e: NSEvent) {
        guard let c = current else { return }
        let q = SelectionMath.clamp(toPicture(convert(e.locationInWindow, from: nil)), to: visiblePart)
        current = c.tool == .pen ? c.with(points: c.points + [q]) : c.with(points: [c.points[0], q])
        marks.needsDisplay = true
    }

    override func mouseUp(with e: NSEvent) {
        guard let c = current else { return }
        current = nil
        if c.isMeaningful { annotations.append(c.tool == .obfuscate ? pixelated(c) : c) }
        marks.needsDisplay = true
    }

    // MARK: marks

    func add(_ a: Annotation) { annotations.append(a) }

    /// A tool got another colour: its newest mark takes it too, and so does the text being typed.
    private func recolour(_ tool: Tool, _ color: RGBA) {
        defer { marks.needsDisplay = true }
        if tool == .text, let textField { textField.textColor = Theme.ns(color); return }
        guard let i = annotations.lastIndex(where: { $0.tool == tool }) else { return }
        annotations = annotations.enumerated().map { $0.offset == i ? $0.element.with(color: color) : $0.element }
    }

    private func undo() {
        if hide.undo(marks: annotations.count) { return }
        guard !annotations.isEmpty else { return }
        annotations.removeLast()
        marks.needsDisplay = true
    }

    func redrawMarks() { marks.needsDisplay = true }

    /// The patch under a blur mark, pixelated from the picture itself so the saved file cannot be undone.
    private func pixelated(_ a: Annotation) -> Annotation {
        let r = a.rect.intersection(pictureBounds)
        let px = SelectionMath.pixelRect(r, scale: scale)
        guard !r.isEmpty, let crop = image?.cropping(to: px) else { return a }
        let block = max(9 * scale, min(px.width, px.height) / 6)
        guard let filter = CIFilter(name: "CIPixellate", parameters: [
            kCIInputImageKey: CIImage(cgImage: crop).clampedToExtent(), kCIInputScaleKey: block, kCIInputCenterKey: CIVector(x: 0, y: 0),
        ]), let out = filter.outputImage,
            let cg = Self.ci.createCGImage(out, from: CGRect(origin: .zero, size: px.size)) else { return a }
        return Annotation(tool: .obfuscate, color: a.color, points: [r.origin, CGPoint(x: r.maxX, y: r.maxY)], image: cg)
    }

    /// Snapshot run and scenes: marks without the mouse.
    func demo(_ list: [Annotation]) {
        annotations = list.map { $0.tool == .obfuscate ? pixelated($0) : $0 }
        marks.needsDisplay = true
    }

    /// Something to save: a mark, a cover, or text still being typed.
    var hasMarks: Bool { !annotations.isEmpty || !hide.covered.isEmpty || !(textField?.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true) }

    /// The picture with the new marks and covers burnt in, at full pixel size.
    func export() -> CGImage? {
        commitText()
        guard let image else { return nil }
        let covers = hide.covered
        return annotations.isEmpty && covers.isEmpty ? image
            : Exporter.render(image, selection: pictureBounds, scale: scale, annotations: annotations, covers: covers, style: hide.style)
    }

    // MARK: parts

    /// A piece of the picture; the graphics card does the scaling.
    private final class Tile: NSView {
        let image: CGImage
        /// Which part of the whole, 0 to 1 from the top.
        let part: CGRect

        init(_ image: CGImage, part: CGRect) {
            self.image = image
            self.part = part
            super.init(frame: .zero)
            wantsLayer = true
            layerContentsRedrawPolicy = .onSetNeedsDisplay
            layerContentsPlacement = .scaleAxesIndependently
        }

        required init?(coder: NSCoder) { fatalError("not used") }
        override var wantsUpdateLayer: Bool { true }
        override func updateLayer() {
            layer?.contents = image
            layer?.minificationFilter = .trilinear
        }
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }

    /// Only the marks: drawing one does not touch the picture under it.
    private final class Marks: NSView {
        weak var owner: LookPicture?
        override var isFlipped: Bool { true }
        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func draw(_ dirtyRect: NSRect) {
            guard let owner, let ctx = NSGraphicsContext.current?.cgContext else { return }
            let o = owner.toView(.zero)
            ctx.translateBy(x: o.x, y: o.y)
            ctx.scaleBy(x: owner.zoom, y: owner.zoom)
            AnnotationRenderer.draw(owner.annotations + (owner.current.map { [$0] } ?? []), over: owner.hide.drawCovers, in: ctx)
            owner.drawTypingTag(in: ctx)
            owner.hide.drawLight(in: ctx, area: owner.pictureBounds, line: 1 / owner.zoom)
        }
    }
}

/// Typing a text mark: a text field without looks of its own, on the tag the mark will have.
extension LookPicture: NSTextFieldDelegate {
    private static let placeholder = "Type, then Return"

    private func beginText(at p: CGPoint) {
        textAnchor = AnnotationRenderer.textAnchor(at: p)
        let f = NSTextField(frame: .zero)
        f.isBordered = false
        f.drawsBackground = false
        f.focusRingType = .none
        f.font = NSFont.systemFont(ofSize: AnnotationRenderer.textSize * zoom, weight: .bold)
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
        redrawMarks()
    }

    private var typingTag: CGRect {
        let text = textField?.stringValue ?? ""
        return AnnotationRenderer.tagRect(text.isEmpty ? Self.placeholder : text, at: textAnchor)
    }

    /// The field over the words of the tag; a text field starts its text two points in.
    private func fitText() {
        guard let f = textField else { return }
        let tag = typingTag, height = f.intrinsicContentSize.height, at = toView(CGPoint(x: textAnchor.x, y: tag.midY))
        f.frame = CGRect(x: at.x - 2, y: at.y - height / 2, width: (tag.width - AnnotationRenderer.tagPadding) * zoom + 8, height: height)
    }

    /// White under the words with a ring in their colour, so you see it is not done yet.
    fileprivate func drawTypingTag(in ctx: CGContext) {
        guard textField != nil else { return }
        let c = tools.inks[.text]
        ctx.addPath(CGPath(roundedRect: typingTag, cornerWidth: AnnotationRenderer.tagRadius, cornerHeight: AnnotationRenderer.tagRadius, transform: nil))
        ctx.setFillColor(c.isPale ? Palette.outline.cgColor : CGColor(gray: 1, alpha: 1))
        ctx.setStrokeColor(c.cgColor)
        ctx.setLineWidth(2)
        ctx.drawPath(using: .fillStroke)
    }

    @objc private func textDone() { commitText() }

    /// Esc while typing drops the text and goes back to the picture.
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(NSResponder.cancelOperation(_:)) else { return false }
        endText()
        return true
    }

    func controlTextDidChange(_ obj: Notification) {
        fitText()
        redrawMarks()
        onChange()
    }

    func commitText() {
        guard let f = textField else { return }
        let a = Annotation(tool: .text, color: tools.inks[.text], points: [textAnchor], text: f.stringValue)
        endText()
        if a.isMeaningful { add(a) }
    }

    private func endText() {
        guard let f = textField else { return }
        textField = nil // removing it ends the editing, which must not come back here
        window?.makeFirstResponder(superview?.superview)
        f.removeFromSuperview()
        redrawMarks()
        onChange()
    }
}
