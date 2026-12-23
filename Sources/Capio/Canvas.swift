import AppKit
import CapioCore

@MainActor
protocol CanvasDelegate: AnyObject {
    /// A drag for a new selection began: every other screen lets go of its own.
    func canvasDidBegin(_ canvas: CanvasView)
    /// The selection came, moved, changed or went.
    func canvasDidChange(_ canvas: CanvasView)
    func canvas(_ canvas: CanvasView, pressed key: CanvasView.Key)
}

/// Selection, drawing and keys on one screen. All geometry in view points, top left origin, same as the frozen picture.
final class CanvasView: NSView {
    enum Drag {
        case none
        case selecting(CGPoint)
        case moving(CGPoint, CGRect)
        case resizing(Handle)
        case drawing
    }

    /// Return; Esc; Tab with or without Shift; W.
    enum Key { case go, back, nextMode, previousMode, timer }

    /// What the pointer is on while nothing is selected.
    struct Hover: Equatable {
        let rect: CGRect
        let name: String
        let isWindow: Bool
        /// Words or a code: `Text` goes to those.
        var isText = false
        var radius: CGFloat { isText ? 14 : isWindow ? CanvasView.windowRadius : 0 }
    }

    private(set) var frozen: FrozenScreen
    let tools: DrawModel
    /// What stands on the frozen picture; the controller has it read when somebody needs it.
    let reader = PictureReader()
    /// The private details in the selection.
    let hide = HideModel()
    /// For Text: the blocks and codes that a click takes.
    var blocks: [Hover] = []
    /// Where the pointer was last.
    private var pointed: CGPoint?
    weak var delegate: CanvasDelegate?
    /// What will be made of the selection. Marks only show on a screenshot, they are not part of anything else.
    var mode: CaptureMode = .capture {
        didSet {
            guard mode != oldValue else { return }
            commitText()
            wordsCame()
        }
    }
    /// Hands off: counting down, or another screen has the selection of a recording.
    var isLocked = false { didSet { commitText(); needsDisplay = true } }
    var isCounting = false { didSet { isLocked = isCounting } }
    /// Quick screenshot: letting go of the mouse takes the picture, no bar.
    var quick = false { didSet { needsDisplay = true } }

    private(set) var selection: CGRect?
    /// The edge as it is on screen now: on its way to the selection, or to what the pointer is on.
    private(set) var shown: SpringRect
    private(set) var hover: Hover?
    private(set) var annotations: [Annotation] = [] { didSet { undoChanged() } }
    private(set) var current: Annotation?
    private(set) var drag: Drag = .none
    /// The selection came from a click (a window or the whole screen), not from a drag. Dragging in it draws a new
    /// selection instead of moving it: a picked screen fills everything, so there would be no place left to start one.
    private(set) var picked = false
    /// What was selected before the drag that is going on; a click next to a recording's area must not lose it.
    private var before: (selection: CGRect, picked: Bool)?
    var textField: NSTextField?
    var textAnchor: CGPoint = .zero
    private lazy var ticker = Ticker { [weak self] dt in self?.move(dt) ?? false }

    init(frozen: FrozenScreen, tools: DrawModel) {
        self.frozen = frozen
        self.tools = tools
        shown = SpringRect(CGRect(origin: .zero, size: frozen.screen.frame.size))
        super.init(frame: .zero)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Drag to select an area, click to take a window")
        hide.view = self
        hide.onDraw = { [weak self] in self.map { $0.setNeedsDisplay($0.shown.rect.union($0.selection ?? .null)) } }
        hide.onChange = { [weak self] in self?.undoChanged() }
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    var isSelecting: Bool { if case .selecting = drag { return true } else { return false } }
    /// Whether what you draw is part of what will be made.
    var showsMarks: Bool { mode == .capture }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    // MARK: selection

    func clearSelection() {
        guard selection != nil || hover != nil else { return }
        commitText()
        selection = nil
        hover = nil
        picked = false
        annotations = []
        hide.reset()
        needsDisplay = true
        delegate?.canvasDidChange(self)
    }

    /// Puts the selection somewhere else, the edge glides there (Full page takes the window around it, and back).
    func place(_ r: CGRect, picked: Bool) {
        selection = r
        self.picked = picked
        glide(to: r, radius: radius, response: 0.42, damping: 0.74)
        delegate?.canvasDidChange(self)
    }

    /// The same area as last time: the edge comes in from a little outside. Nobody can move it any more.
    func snap(to r: CGRect) {
        isLocked = true
        isAgain = true
        selection = r
        jump(to: r.insetBy(dx: -34, dy: -34), radius: 10)
        glide(to: r, radius: 10, response: 0.26, damping: 0.62)
        needsDisplay = true
    }
    private(set) var isAgain = false

    /// The window the selection came from when it was picked with a click and still matches that window exactly.
    var pickedWindow: CGRect? {
        guard picked, let s = selection, frozen.windows.contains(where: { $0.intersection(bounds) == s }) else { return nil }
        return s
    }

    /// Corners of what is selected: a window has rounder ones than an area, a screen has none.
    private var radius: CGFloat { !picked ? 10 : selection == bounds ? 0 : Self.windowRadius }
    static let windowRadius: CGFloat = 16

    private func glide(to r: CGRect, radius: CGFloat, response: CGFloat = 0.3, damping: CGFloat = 0.8, kick: CGFloat = 0) {
        guard !Theme.isCalm, window != nil else { jump(to: r, radius: radius); return }
        shown = shown.going(to: r, radius: radius, response: response, damping: damping, kick: kick)
        ticker.run(in: self)
    }

    private func jump(to r: CGRect, radius: CGFloat) {
        let old = reach
        shown = SpringRect(r, radius: radius)
        setNeedsDisplay(old.union(reach))
    }

    private func move(_ dt: CGFloat) -> Bool {
        let old = reach
        shown = shown.stepped(dt)
        setNeedsDisplay(old.union(reach))
        return !shown.isAtRest
    }

    /// Everything the selection draws: its edge, the corners and the tag with the size.
    private var reach: CGRect { shown.rect.insetBy(dx: -14, dy: -14).union(tagFrame.insetBy(dx: -4, dy: -4)) }

    // MARK: mouse

    private func point(_ e: NSEvent) -> CGPoint { convert(e.locationInWindow, from: nil) }

    override func mouseMoved(with e: NSEvent) { pointer(at: point(e)) }

    override func mouseExited(with e: NSEvent) {
        guard selection == nil, hover != nil, case .none = drag else { return }
        // One can come late, from before the pointer was put here.
        if let window, bounds.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil)) { return }
        hover = nil
        needsDisplay = true
    }

    /// The pointer is here: the edge goes to the window under it, else round the whole screen.
    func pointer(at p: CGPoint) {
        pointed = p
        guard !isLocked else { NSCursor.arrow.set(); return }
        guard selection == nil else { updateCursor(at: p); return }
        NSCursor.crosshair.set()
        let next = under(p)
        guard next != hover else { return }
        // Coming from another screen everything is dark: the edge starts at the sides of this one.
        if hover == nil { shown = SpringRect(bounds); needsDisplay = true }
        hover = next
        glide(to: next.rect, radius: next.radius, response: 0.32, damping: 0.78)
    }

    /// The words are there, or something else is made of what is under the pointer.
    func pointAgain() {
        needsDisplay = true
        if let pointed, selection == nil, !isSelecting { pointer(at: pointed) }
    }

    private func under(_ p: CGPoint) -> Hover {
        if mode == .text, let block = block(at: p) { return block }
        guard let i = frozen.windows.firstIndex(where: { $0.contains(p) }) else { return Hover(rect: bounds, name: "Whole screen", isWindow: false) }
        return Hover(rect: frozen.windows[i].intersection(bounds), name: frozen.names.indices.contains(i) ? frozen.names[i] : "", isWindow: true)
    }

    private func updateCursor(at p: CGPoint) {
        guard let s = selection else { NSCursor.crosshair.set(); return }
        let tool = showsMarks ? tools.tool : nil
        if let h = SelectionMath.handle(at: p, on: s, edges: tool == nil) { cursor(for: h).set(); return }
        if let tool, s.contains(p) { (tool == .text ? NSCursor.iBeam : NSCursor.crosshair).set(); return }
        if showsMarks, s.contains(p), hide.isOver(p) { NSCursor.pointingHand.set(); return }
        (s.contains(p) && canMove ? NSCursor.openHand : NSCursor.crosshair).set()
    }

    /// A picked window or screen does not move, a drag in it draws a new selection.
    private var canMove: Bool { !picked || isWorkedOn }
    /// Something was done in it that a stray click must not throw away.
    private var isWorkedOn: Bool { showsMarks && (!annotations.isEmpty || (hide.isOn && !hide.isAuto)) }

    private func cursor(for h: Handle) -> NSCursor {
        let position: NSCursor.FrameResizePosition
        switch h {
        case .topLeft: position = .topLeft
        case .top: position = .top
        case .topRight: position = .topRight
        case .right: position = .right
        case .bottomRight: position = .bottomRight
        case .bottom: position = .bottom
        case .bottomLeft: position = .bottomLeft
        case .left: position = .left
        }
        return .frameResize(position: position, directions: .all)
    }

    override func mouseDown(with e: NSEvent) {
        let p = point(e)
        guard !isLocked else { return }
        commitText()
        tools.showsColours = false
        window?.makeFirstResponder(self)
        if let s = selection {
            let tool = showsMarks ? tools.tool : nil
            if let h = SelectionMath.handle(at: p, on: s, edges: tool == nil) { picked = false; drag = .resizing(h); return }
            if let tool, s.contains(p) { startMark(tool, at: p); return }
            if showsMarks, s.contains(p), hide.toggle(at: p) { return }
            if s.contains(p), canMove { drag = .moving(p, s); NSCursor.closedHand.set(); return }
            if isWorkedOn { return }
            before = (s, picked)
        }
        selection = nil
        hover = nil
        hide.reset()
        drag = .selecting(p)
        jump(to: CGRect(origin: p, size: .zero), radius: 0)
        delegate?.canvasDidBegin(self)
        delegate?.canvasDidChange(self)
        needsDisplay = true
    }

    override func mouseDragged(with e: NSEvent) {
        let p = point(e)
        switch drag {
        case .selecting(let start):
            follow(SelectionMath.rect(from: start, to: p, in: bounds), radius: 10)
        case .moving(let start, let original):
            follow(SelectionMath.move(original, by: CGVector(dx: p.x - start.x, dy: p.y - start.y), in: bounds), radius: radius)
        case .resizing(let h):
            if let s = selection { follow(SelectionMath.resize(s, handle: h, to: p, in: bounds), radius: 10) }
        case .drawing:
            guard let c = current, let s = selection else { break }
            let q = SelectionMath.clamp(p, to: s)
            current = c.tool == .pen ? c.with(points: c.points + [q]) : c.with(points: [c.points[0], q])
            setNeedsDisplay(s)
        case .none:
            return
        }
    }

    /// The edge is where the mouse is: no spring in between, that would feel late.
    private func follow(_ r: CGRect, radius: CGFloat) {
        selection = r
        jump(to: r, radius: min(radius, r.width / 2, r.height / 2))
        if !isSelecting { delegate?.canvasDidChange(self) }
    }

    override func mouseUp(with e: NSEvent) {
        let p = point(e)
        let ended = drag
        drag = .none
        switch ended {
        case .selecting:
            endSelecting(at: p)
        case .resizing:
            if let s = selection, s.width < SelectionMath.minSize || s.height < SelectionMath.minSize {
                follow(CGRect(x: s.minX, y: s.minY, width: max(s.width, 20), height: max(s.height, 20)).intersection(bounds), radius: 10)
            }
        case .drawing:
            if let c = current, c.isMeaningful { annotations.append(c.tool == .obfuscate ? pixelated(c) : c) }
            current = nil
            needsDisplay = true
        case .none:
            return
        case .moving:
            break
        }
        updateCursor(at: p)
        delegate?.canvasDidChange(self)
        if case .selecting = ended, quick, selection != nil { delegate?.canvas(self, pressed: .go) }
    }

    /// A drag is an area, a click takes the window under it or the screen. Next to the area of a recording a click does
    /// nothing: that area was placed with care, and the screen behind is live by now.
    private func endSelecting(at p: CGPoint) {
        defer { before = nil }
        if let s = selection, s.width >= SelectionMath.minSize, s.height >= SelectionMath.minSize {
            picked = false
            glide(to: s, radius: 10, damping: 0.6, kick: 160)
        } else if let before, mode.isRecorded {
            selection = before.selection
            picked = before.picked
            glide(to: before.selection, radius: radius)
        } else {
            let block = mode == .text ? block(at: p) : nil
            selection = block?.rect ?? SelectionMath.pick(windows: frozen.windows, at: p, in: bounds)
            picked = block == nil
            glide(to: selection ?? bounds, radius: block?.radius ?? radius, damping: 0.6)
        }
        needsDisplay = true
    }

    // MARK: marks

    private func startMark(_ tool: Tool, at p: CGPoint) {
        switch tool {
        case .number:
            let next = annotations.filter { $0.tool == .number }.count + 1
            annotations.append(Annotation(tool: .number, color: tools.inks[tool], points: [p], number: next))
            needsDisplay = true
        case .text:
            beginText(at: p)
        default:
            current = Annotation(tool: tool, color: tools.inks[tool], points: [p, p])
            drag = .drawing
        }
    }

    func add(_ a: Annotation) { annotations.append(a) }

    /// A tool got another colour: its newest mark takes it too, and so does the text being typed.
    func recolour(_ tool: Tool, _ color: RGBA) {
        if tool == .text, let textField { textField.textColor = Theme.ns(color); needsDisplay = true; return }
        guard let i = annotations.lastIndex(where: { $0.tool == tool }) else { return }
        annotations = annotations.enumerated().map { $0.offset == i ? $0.element.with(color: color) : $0.element }
        needsDisplay = true
    }

    func undo() {
        if showsMarks, hide.undo(marks: annotations.count) { return }
        guard !annotations.isEmpty else { return }
        annotations.removeLast()
        needsDisplay = true
    }

    private func undoChanged() { tools.canUndo = !annotations.isEmpty || hide.isOn }

    /// Hide, and X.
    func hidePrivate() { hide.hide(marks: annotations.count) }

    /// The selection with its drawings and covers, at full pixel size.
    func export(covers: [PrivateDetail]) -> CGImage? {
        commitText()
        guard let s = selection else { return nil }
        return Exporter.render(frozen.image, selection: s, scale: frozen.scale, annotations: annotations, covers: covers, style: hide.style)
    }

    /// Another picture of the same screen, for one that is taken later. Blur marks are made from it again.
    func refreeze(_ next: FrozenScreen) {
        frozen = next
        reader.reset()
        annotations = annotations.map { $0.tool == .obfuscate ? pixelated($0) : $0 }
    }

    // MARK: keys

    override func keyDown(with e: NSEvent) {
        let chars = e.charactersIgnoringModifiers ?? ""
        switch e.keyCode {
        case 53:
            if tools.showsColours { tools.showsColours = false } else if hide.showsMenu { hide.showsMenu = false } else { delegate?.canvas(self, pressed: .back) }
            return
        case 36, 76: delegate?.canvas(self, pressed: .go); return
        case 48: if !isLocked { delegate?.canvas(self, pressed: e.modifierFlags.contains(.shift) ? .previousMode : .nextMode) }; return
        case 123, 124, 125, 126: if !isLocked { arrow(e) }; return
        default: break
        }
        guard !isLocked, selection != nil, showsMarks else { super.keyDown(with: e); return }
        if e.modifierFlags.contains(.command) {
            if chars == "z" { tools.undo() } else if chars == "c" { delegate?.canvas(self, pressed: .go) } else { super.keyDown(with: e) }
            return
        }
        if hide.pressed(chars, marks: annotations.count) { return }
        if chars.lowercased() == "w" { delegate?.canvas(self, pressed: .timer); return }
        if chars.lowercased() == "c" { tools.showsColours.toggle(); return }
        if let t = Tool.forKey(chars) { tools.toggle(t); return }
        if let n = Int(chars), (1...Palette.all.count).contains(n) { tools.set(Palette.all[n - 1].color); return }
        super.keyDown(with: e)
    }

    /// One point, ten with Shift. With the colour panel open the arrows go through the colours instead.
    private func arrow(_ e: NSEvent) {
        let far = e.modifierFlags.contains(.shift)
        let unit: CGVector
        switch e.keyCode {
        case 123: unit = CGVector(dx: -1, dy: 0)
        case 124: unit = CGVector(dx: 1, dy: 0)
        case 125: unit = CGVector(dx: 0, dy: 1)
        default: unit = CGVector(dx: 0, dy: -1)
        }
        if tools.showsColours { tools.nudge(unit, hue: far); return }
        guard let s = selection else { return }
        let step: CGFloat = far ? 10 : 1
        picked = false
        follow(SelectionMath.move(s, by: CGVector(dx: unit.dx * step, dy: unit.dy * step), in: bounds), radius: 10)
    }

    /// Snapshot mode: put the canvas in a known state without mouse events. Without a selection `hover` is what the
    /// pointer is on, the whole screen when nil.
    func demo(selection s: CGRect?, annotations list: [Annotation], hover h: CGRect? = nil, name: String = "") {
        selection = s
        picked = false
        annotations = list.map { $0.tool == .obfuscate ? pixelated($0) : $0 }
        hover = s != nil ? nil : Hover(rect: h ?? bounds, name: h == nil ? "Whole screen" : name, isWindow: h != nil)
        jump(to: s ?? h ?? bounds, radius: s != nil ? 10 : hover?.radius ?? 0)
        needsDisplay = true
        delegate?.canvasDidChange(self)
    }
}
