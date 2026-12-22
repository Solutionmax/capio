import AppKit
import CapioCore

/// The veil, the picture on its springs and the buttons under it. All in points, top left origin.
final class LookRoot: NSView {
    var onKey: (NSEvent) -> Bool = { _ in false }
    /// A click next to the picture.
    var onVeil: () -> Void = {}
    private(set) var target: CGRect = .zero

    private let veil = NSView(), shade = NSView(), frameView = Frame()
    private var pods: NSView?
    private var shown = SpringRect(.zero)
    private var dark = Spring(0)
    private var onLand: (() -> Void)?
    private lazy var ticker = Ticker { [weak self] dt in self?.step(dt) ?? false }
    private static let gap: CGFloat = 18

    /// Cuts the picture to its round corners.
    private final class Frame: NSView {
        override var isFlipped: Bool { true }
    }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        for v in [veil, shade, frameView] { v.wantsLayer = true; addSubview(v) }
        veil.layer?.backgroundColor = CGColor(srgbRed: 5 / 255, green: 17 / 255, blue: 25 / 255, alpha: 1)
        veil.alphaValue = 0
        frameView.layer?.masksToBounds = true
        frameView.layer?.cornerCurve = .continuous
        frameView.layer?.backgroundColor = .white
        shade.layer?.shadowColor = .black
        shade.layer?.shadowOpacity = 0.45
        shade.layer?.shadowRadius = 40
        shade.layer?.shadowOffset = CGSize(width: 0, height: -26)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func keyDown(with e: NSEvent) { if !onKey(e) { super.keyDown(with: e) } }

    /// ⌘C and ⌘Z are in Capio's menu, which would come first.
    override func performKeyEquivalent(with e: NSEvent) -> Bool {
        guard window?.firstResponder === self, e.modifierFlags.contains(.command) else { return super.performKeyEquivalent(with: e) }
        return onKey(e) || super.performKeyEquivalent(with: e)
    }

    override func mouseDown(with e: NSEvent) {
        let p = convert(e.locationInWindow, from: nil)
        // Between the picture and its buttons a click is a miss, not a wish to leave.
        if !target.union(podFrame.insetBy(dx: HUD.room, dy: HUD.room)).insetBy(dx: -12, dy: -12).contains(p) { onVeil() }
    }

    override func scrollWheel(with e: NSEvent) { frameView.subviews.first?.scrollWheel(with: e) }

    /// `still` lies behind a video until its first picture is there.
    func show(_ content: NSView, still: CGImage? = nil) {
        if content is LookPicture == false { frameView.layer?.backgroundColor = .black }
        frameView.layer?.contents = still
        content.frame = frameView.bounds
        content.autoresizingMask = [.width, .height]
        frameView.addSubview(content)
    }

    func place(from: CGRect, radius: CGFloat, to: CGRect, pods: NSView) {
        target = to
        shown = SpringRect(from, radius: radius)
        self.pods = pods
        addSubview(pods)
        apply()
    }

    private var podFrame: CGRect {
        let size = pods?.fittingSize ?? .zero
        // Never below the screen: on a small one the buttons lie over the picture's edge.
        let y = min(target.maxY + Self.gap, bounds.height - size.height + 2 * HUD.room - 12)
        return CGRect(x: (bounds.width - size.width) / 2, y: y - HUD.room, width: size.width, height: size.height)
    }

    override func layout() {
        super.layout()
        veil.frame = bounds
        pods?.frame = podFrame
    }

    func fly(to r: CGRect, radius: CGFloat, veil: CGFloat, response: CGFloat = 0.42, damping: CGFloat = 0.8, then: @escaping () -> Void) {
        onLand = then
        shown = shown.going(to: r, radius: radius, response: response, damping: damping)
        dark = dark.going(to: veil, response: 0.36, damping: 0.95)
        guard !Theme.isCalm else { settle(); return }
        ticker.run(in: self)
    }

    private func settle() {
        shown = SpringRect(shown.target, radius: shown.radius.target)
        dark = Spring(dark.target)
        apply()
        land()
    }

    private func land() {
        let then = onLand
        onLand = nil
        then?()
    }

    private func step(_ dt: CGFloat) -> Bool {
        shown = shown.stepped(dt)
        // The veil is a share, not points: its spring rests by its own measure.
        dark = dark.stepped(dt)
        let isDone = shown.isAtRest
        if isDone { dark = Spring(dark.target) }
        apply()
        if isDone { land() }
        return !isDone
    }

    private func apply() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let r = shown.rect
        frameView.frame = r
        let corner = max(min(shown.corner, r.width / 2, r.height / 2), 0) // CGPath stops the app for a corner that does not fit
        frameView.layer?.cornerRadius = corner
        shade.frame = r
        shade.layer?.shadowPath = CGPath(roundedRect: CGRect(origin: .zero, size: r.size), cornerWidth: corner, cornerHeight: corner, transform: nil)
        veil.alphaValue = min(max(dark.value, 0), 1)
        CATransaction.commit()
    }

    /// Thrown away, or nowhere to go back to: it only disappears.
    func fade(then: @escaping () -> Void) {
        ticker.stop()
        guard !Theme.isCalm else { then(); return }
        NSAnimationContext.runAnimationGroup { c in
            c.duration = 0.2
            animator().alphaValue = 0
        } completionHandler: { MainActor.assumeIsolated(then) }
    }

    func stop() { ticker.stop() }
}
