import AppKit
import CapioCore

/// The veil, the picture on its springs and the buttons under it. All in points, top left origin.
final class LookRoot: NSView {
    var onKey: (NSEvent) -> Bool = { _ in false }
    /// A click next to the picture.
    var onVeil: () -> Void = {}
    /// The picture, or its background when it has one.
    private(set) var target: CGRect = .zero

    private let veil = NSView(), mat = NSView(), shade = NSView(), frameView = Frame()
    /// The picture on its background (see `BackgroundPanel`), and how much of it is there, 0 to 100.
    private var bed: BackgroundLayout?
    private var hasMat = false
    private var spread = Spring(0)
    private var pods: NSView?
    private var shown = SpringRect(.zero)
    private var dark = Spring(0)
    private var onLand: (() -> Void)?
    private lazy var ticker = Ticker { [weak self] dt in self?.step(dt) ?? false }
    private static let gap: CGFloat = 18, radius: CGFloat = 18

    /// Cuts the picture to its round corners.
    private final class Frame: NSView {
        override var isFlipped: Bool { true }
    }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        for v in [veil, mat, shade, frameView] { v.wantsLayer = true; addSubview(v) }
        veil.layer?.backgroundColor = CGColor(srgbRed: 5 / 255, green: 17 / 255, blue: 25 / 255, alpha: 1)
        veil.alphaValue = 0
        frameView.layer?.masksToBounds = true
        frameView.layer?.cornerCurve = .continuous
        frameView.layer?.backgroundColor = .white
        shade.layer?.shadowColor = .black
        mat.layer?.masksToBounds = true
        mat.layer?.cornerCurve = .continuous
        mat.layer?.contentsGravity = .resize
        mat.alphaValue = 0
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

    // MARK: background

    /// Another place, with or without something behind the picture.
    func move(to r: CGRect, background: (layout: BackgroundLayout, fill: CGImage)?) {
        target = r
        hasMat = background != nil
        if let background {
            bed = background.layout
            if spread.value > 1, !Theme.isCalm {
                let fade = CATransition()
                fade.duration = 0.18
                mat.layer?.add(fade, forKey: "fill")
            }
            mat.layer?.contents = background.fill
        }
        spread = spread.going(to: hasMat ? 100 : 0, response: 0.36, damping: 0.95)
        shown = shown.going(to: inner(r), radius: corner(r), response: 0.36, damping: 0.86)
        movePods()
        guard !Theme.isCalm else { settle(); return }
        ticker.run(in: self)
    }

    func dropBackground() {
        hasMat = false
        spread = spread.going(to: 0, response: 0.2, damping: 0.95)
    }

    /// The picture when `r` is all of it, background and picture.
    private func inner(_ r: CGRect) -> CGRect {
        guard hasMat, let l = bed, l.size.width > 0 else { return r }
        let k = r.width / l.size.width
        return CGRect(x: r.minX + l.picture.minX * k, y: r.minY + l.picture.minY * k, width: l.picture.width * k, height: l.picture.height * k)
    }

    private func corner(_ r: CGRect) -> CGFloat { hasMat ? (bed.map { $0.corner * r.width / $0.size.width } ?? 0) : Self.radius }

    /// The buttons go along with the picture. After SwiftUI knows how high they are.
    private func movePods() {
        DispatchQueue.main.async { [weak self] in
            guard let self, let pods else { return }
            guard !Theme.isCalm else { pods.frame = podFrame; return }
            NSAnimationContext.runAnimationGroup { c in
                c.duration = 0.28
                c.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.8, 0.2, 1)
                pods.animator().frame = self.podFrame
            }
        }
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
        shown = shown.going(to: inner(r), radius: hasMat ? corner(r) : radius, response: response, damping: damping)
        dark = dark.going(to: veil, response: 0.36, damping: 0.95)
        guard !Theme.isCalm else { settle(); return }
        ticker.run(in: self)
    }

    private func settle() {
        shown = SpringRect(shown.target, radius: shown.radius.target)
        dark = Spring(dark.target)
        spread = Spring(spread.target)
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
        spread = spread.stepped(dt)
        let isDone = shown.isAtRest && spread.isAtRest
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
        put(shadow: r)
        shade.layer?.shadowPath = CGPath(roundedRect: CGRect(origin: .zero, size: r.size), cornerWidth: corner, cornerHeight: corner, transform: nil)
        veil.alphaValue = min(max(dark.value, 0), 1)
        CATransaction.commit()
    }

    /// The background round the picture, and the shadow of the picture: over the veil a wide one, on a background its own.
    private func put(shadow r: CGRect) {
        let on = min(max(spread.value / 100, 0), 1), layer = shade.layer
        shade.frame = r
        let k = bed.map { r.width / max($0.picture.width, 1) } ?? 1, own = bed?.shadows.first
        let mix = { (plain: CGFloat, mine: CGFloat) in plain + (mine - plain) * on }
        layer?.shadowOpacity = Float(mix(0.45, own?.alpha ?? 0))
        layer?.shadowRadius = mix(40, (own?.blur ?? 0) * k / 2)
        layer?.shadowOffset = CGSize(width: 0, height: -mix(26, (own?.down ?? 0) * k))
        // White under a picture with holes, unless there is something to see through them.
        let under: CGColor? = on > 0.02 ? .clear : .white
        if let content = frameView.subviews.first as? LookPicture { frameView.layer?.backgroundColor = under; content.layer?.backgroundColor = under }
        guard let l = bed, on > 0 else { mat.alphaValue = 0; return }
        mat.alphaValue = on
        mat.frame = CGRect(x: r.minX - l.picture.minX * k * on, y: r.minY - l.picture.minY * k * on, width: r.width + 2 * l.picture.minX * k * on, height: r.height + 2 * l.picture.minY * k * on)
        mat.layer?.cornerRadius = min(Self.radius, mat.frame.width / 2, mat.frame.height / 2)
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
