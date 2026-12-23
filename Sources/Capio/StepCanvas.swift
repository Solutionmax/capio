import AppKit
import CapioCore
import SwiftUI

/// A step (or the name of the guide) on the screen, drawn by the same function as the files. A click on a text turns it
/// into a field that lies exactly on the drawn words.
struct StepCanvas: NSViewRepresentable {
    enum Content: Equatable { case head(String), step(StepItem, StepBlock) }

    let model: StepModel
    /// Nil is the name of the guide.
    let step: GuideStep?
    let content: Content
    let typing: StepText?
    /// Changes when the picture has to be made again.
    let covers: [PrivateDetail]

    /// Room above a step for the edge of its number, which is a little higher than its first line.
    static let over: CGFloat = 8

    func makeNSView(context: Context) -> StepCanvasView { StepCanvasView(model: model) }
    func updateNSView(_ v: StepCanvasView, context: Context) { v.show(self) }
}

final class StepCanvasView: NSView {
    private let model: StepModel
    private var shown: StepCanvas?
    private var picture: CGImage?
    /// What `picture` was made of.
    private var made: PictureKey?
    private var over: StepText? { didSet { if over != oldValue { needsDisplay = true } } }
    private var editor: StepEditor?

    private struct PictureKey: Equatable { let id: UUID; let part: CGRect; let covers: [PrivateDetail]; let pixels: Int }

    init(model: StepModel) {
        self.model = model
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    func show(_ next: StepCanvas) {
        let old = shown
        shown = next
        if old?.content != next.content || old?.typing != next.typing { needsDisplay = true }
        makePicture()
        if next.typing != old?.typing {
            editor?.close()
            editor = nil
            if let kind = next.typing { startTyping(kind) }
        }
        placeEditor()
    }

    // MARK: drawing

    override func draw(_ dirtyRect: NSRect) {
        guard let shown, let ctx = NSGraphicsContext.current?.cgContext else { return }
        if let over, let r = frame(of: over) {
            ctx.addPath(CGPath(roundedRect: r.insetBy(dx: -8, dy: -2), cornerWidth: 9, cornerHeight: 9, transform: nil))
            ctx.setFillColor(CGColor(srgbRed: 0.08, green: 0.1, blue: 0.12, alpha: 0.05))
            ctx.fillPath()
        }
        switch shown.content {
        case .head(let text):
            guard shown.typing == nil else { return }
            if text.isEmpty { StepText.head.draw("Step guide", in: StepPage.head(" "), color: RGBA(hex: 0xB3BAC1), ctx) } else { StepPage.draw(head: text, in: ctx) }
        case .step(let item, let block):
            ctx.translateBy(x: 0, y: StepCanvas.over)
            StepPage.draw(item, block, picture: picture, accent: Prefs.accentChoice.base, skips: shown.typing, in: ctx)
            if item.title.isEmpty, shown.typing != .title { StepText.title.draw("What to do", in: block.title, color: RGBA(hex: 0xB3BAC1), ctx) }
        }
    }

    /// Off the main thread; the old one stays until the new one is there.
    private func makePicture() {
        guard let shown, let step = shown.step else { return }
        let scale = window?.backingScaleFactor ?? 2, key = PictureKey(id: step.id, part: model.part(step), covers: shown.covers, pixels: Int(StepPage.column * scale))
        guard key != made else { return }
        if made?.id != key.id { picture = nil }
        made = key
        let shot = step.shot, style = model.covers
        Task { [weak self] in
            let image = await Task.detached(priority: .userInitiated) {
                shot.image().flatMap { StepPage.shot($0, size: shot.size, part: key.part, covers: key.covers, style: style, pixels: key.pixels) }
            }.value
            guard let self, self.made == key else { return }
            self.picture = image
            self.needsDisplay = true
        }
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard window != nil else { return }
        // A scroller with a place of its own would take that from the page, which is as wide as the window.
        enclosingScrollView?.scrollerStyle = .overlay
        makePicture()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        makePicture()
        needsDisplay = true
    }

    // MARK: the texts

    /// In this view.
    private func frame(of kind: StepText) -> CGRect? {
        switch (shown?.content, kind) {
        case (.head(let text), .head): return StepPage.head(text.isEmpty ? " " : text)
        case (.step(_, let b), .title): return b.title.offsetBy(dx: 0, dy: StepCanvas.over)
        case (.step(_, let b), .note): return b.note?.offsetBy(dx: 0, dy: StepCanvas.over)
        default: return nil
        }
    }

    private func text(at p: CGPoint) -> StepText? { [.head, .title, .note].first { frame(of: $0)?.insetBy(dx: -8, dy: -2).contains(p) ?? false } }

    private func startTyping(_ kind: StepText) {
        guard let shown, let r = frame(of: kind) else { return }
        let text: String
        switch shown.content {
        case .head(let t): text = t
        case .step(let item, _): text = kind == .title ? item.title : item.note.trimmingCharacters(in: .whitespaces)
        }
        let e = StepEditor(kind, text: text, width: r.width)
        e.onChange = { [weak self] in self?.model.typed($0) }
        e.onEnd = { [weak self] next in self?.ended(kind, next) }
        addSubview(e)
        editor = e
        window?.makeFirstResponder(e)
    }

    /// `next`: Tab went on to the text after this one.
    private func ended(_ kind: StepText, _ next: Bool) {
        // Another text may be the one that is typed by now.
        guard let typing = model.typing, typing == StepModel.Typing(step: shown?.step?.id, kind: kind) else { return }
        model.endTyping()
        window?.makeFirstResponder(nil)
        guard next else { return }
        let steps = model.guide.steps
        switch typing.kind {
        case .head: if let first = steps.first { model.type(.title, in: first.id) }
        case .title: model.type(.note, in: typing.step)
        case .note: if let i = typing.step.flatMap(model.index), steps.indices.contains(i + 1) { model.type(.title, in: steps[i + 1].id) }
        }
    }

    private func placeEditor() {
        guard let editor, let r = frame(of: editor.kind) else { return }
        editor.place(in: r)
    }

    // MARK: mouse

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInActiveApp, .inVisibleRect], owner: self))
    }

    override func mouseMoved(with e: NSEvent) {
        let p = convert(e.locationInWindow, from: nil), kind = text(at: p)
        over = kind == shown?.typing ? nil : kind
        if over != nil { NSCursor.iBeam.set() } else if cover(at: p) != nil { NSCursor.pointingHand.set() } else if kind == nil { NSCursor.arrow.set() }
    }

    override func mouseExited(with e: NSEvent) { over = nil; NSCursor.arrow.set() }

    override func mouseDown(with e: NSEvent) {
        let p = convert(e.locationInWindow, from: nil)
        if let kind = text(at: p) {
            over = nil
            model.type(kind, in: shown?.step?.id)
            // The field comes with the next update; the caret goes where was clicked.
            DispatchQueue.main.async { [weak self] in self?.editor?.putCaret(at: e.locationInWindow) }
            return
        }
        model.endTyping()
        window?.makeFirstResponder(nil)
        guard let id = shown?.step?.id else { return }
        if let d = cover(at: p) { model.toggle(d, of: id) }
        model.picked = id
    }

    private func cover(at p: CGPoint) -> PrivateDetail? {
        guard let shown, let step = shown.step, case .step(_, let b) = shown.content else { return nil }
        let r = b.picture.offsetBy(dx: 0, dy: StepCanvas.over), part = model.part(step)
        guard r.contains(p) else { return nil }
        return model.cover(at: CGPoint(x: (p.x - r.minX) / b.zoom + part.minX, y: (p.y - r.minY) / b.zoom + part.minY), of: step.id)
    }
}

/// The field on the page: no looks of its own, every letter where it is drawn when nobody types.
final class StepEditor: NSTextView, NSTextViewDelegate {
    let kind: StepText
    var onChange: (String) -> Void = { _ in }
    var onEnd: (Bool) -> Void = { _ in }
    private var isClosed = false
    /// A text view keeps its parts, but not the storage they hang on.
    private let words: NSTextStorage

    init(_ kind: StepText, text: String, width: CGFloat) {
        self.kind = kind
        let line = NSMutableParagraphStyle()
        line.minimumLineHeight = kind.lineHeight
        line.maximumLineHeight = kind.lineHeight
        let looks: [NSAttributedString.Key: Any] = [.font: kind.font as NSFont, .foregroundColor: Theme.ns(kind.color), .kern: kind.tracking, .paragraphStyle: line]
        let storage = NSTextStorage(string: text, attributes: looks), layout = NSLayoutManager(), box = NSTextContainer(size: CGSize(width: width, height: .greatestFiniteMagnitude))
        box.lineFragmentPadding = 0
        storage.addLayoutManager(layout)
        layout.addTextContainer(box)
        words = storage
        super.init(frame: CGRect(x: 0, y: 0, width: width, height: kind.lineHeight), textContainer: box)
        textContainerInset = .zero
        isRichText = false
        importsGraphics = false
        drawsBackground = false
        allowsUndo = true
        isVerticallyResizable = false
        typingAttributes = looks
        insertionPointColor = Theme.accent
        isAutomaticQuoteSubstitutionEnabled = false
        isAutomaticDashSubstitutionEnabled = false
        delegate = self
        setAccessibilityLabel(kind == .head ? "Name of the guide" : kind == .title ? "What to do" : "Note")
        selectedTextAttributes = [.backgroundColor: Theme.accent.withAlphaComponent(0.22)]
        setSelectedRange(NSRange(location: (text as NSString).length, length: 0))
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    /// How much lower the text system puts the letters in a line of this height than the page does.
    private static func shift(_ kind: StepText) -> CGFloat {
        let e = StepEditor(kind, text: "Hg", width: 200)
        e.isClosed = true
        guard let layout = e.layoutManager, let box = e.textContainer else { return 0 }
        layout.ensureLayout(for: box)
        return kind.baseline - layout.location(forGlyphAt: 0).y
    }

    private static var shifts: [CGFloat: CGFloat] = [:]
    private var shift: CGFloat {
        if let known = Self.shifts[kind.size] { return known }
        let s = Self.shift(kind)
        Self.shifts[kind.size] = s
        return s
    }

    func place(in r: CGRect) { frame = CGRect(x: r.minX, y: r.minY + shift, width: r.width, height: r.height) }

    func putCaret(at p: NSPoint) { setSelectedRange(NSRange(location: characterIndexForInsertion(at: convert(p, from: nil)), length: 0)) }

    /// Taken off the page by the page itself: nothing more to tell.
    func close() {
        isClosed = true
        removeFromSuperview()
    }

    func textDidChange(_ notification: Notification) { onChange(string) }

    func textDidEndEditing(_ notification: Notification) {
        guard !isClosed else { return }
        isClosed = true
        // Not in the middle of the change of keyboard this comes from.
        DispatchQueue.main.async { [onEnd] in onEnd(false) }
    }

    func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        switch selector {
        case #selector(insertNewline(_:)) where kind != .note, #selector(cancelOperation(_:)): end(false)
        case #selector(insertTab(_:)): end(true)
        default: return false
        }
        return true
    }

    /// ⌘Return is done, also in a note, where Return is a new line.
    override func keyDown(with e: NSEvent) {
        if [36, 76].contains(e.keyCode), e.modifierFlags.contains(.command) { end(false) } else { super.keyDown(with: e) }
    }

    private func end(_ next: Bool) {
        guard !isClosed else { return }
        isClosed = true
        onEnd(next)
    }
}
