import AppKit
import CapioCore

/// A new picture on its way from where it was taken to the card at the top right.
@MainActor
enum Flight {
    private static var sheet: FlyingSheet?
    /// Where the newest picture was taken, and the app it was taken of.
    private(set) static var source: SourceApp?

    /// `rect` in Cocoa screen coordinates. Call it before the capture is saved; the card waits for it to land.
    static func launch(_ image: CGImage, from rect: CGRect, radius: CGFloat = 10) {
        source = ScreenGrabber.app(under: rect)
        cancel()
        guard !Theme.isCalm, let screen = NSScreen.screens.first(where: { $0.frame.contains(CGPoint(x: rect.midX, y: rect.midY)) }) else { return }
        let s = FlyingSheet(image, from: rect, radius: radius, screen: screen)
        sheet = s
        // Saving failed without a word, or took for ever: it does not hang there.
        DispatchQueue.main.asyncAfter(deadline: .now() + 6) { if sheet === s, !s.isLanding { cancel() } }
    }

    /// Whether a picture is in the air; it then goes to `rect` and calls back when it is there.
    static func land(on rect: CGRect, then: @escaping () -> Void) -> Bool {
        guard let s = sheet, !s.isLanding else { return false }
        guard s.screen.frame.contains(rect) else { cancel(); return false } // the card is on another screen
        s.land(on: rect, radius: CardView.radius) {
            then()
            // The card shows the picture from the next frame on; until then this one stays over it.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { if sheet === s { sheet = nil }; s.close() }
        }
        return true
    }

    static func cancel() {
        sheet?.fade()
        sheet = nil
    }
}

/// The picture with its white edge, in a panel of its own over the whole screen. Clicks go through it.
@MainActor
private final class FlyingSheet {
    let screen: NSScreen
    private(set) var isLanding = false
    private let panel = GlassPanel(level: NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1))
    private let edge = CALayer(), clip = CALayer(), picture = CALayer()
    private let natural: CGSize
    private var x: Spring, y: Spring, w: Spring, h: Spring, radius: Spring, lift = Spring(0)
    private var age: CGFloat = 0, landed: (() -> Void)?
    private lazy var ticker = Ticker { [weak self] dt in self?.step(dt) ?? false }
    private static let landing: CGFloat = 0.5

    init(_ image: CGImage, from rect: CGRect, radius r: CGFloat, screen: NSScreen) {
        self.screen = screen
        let from = rect.offsetBy(dx: -screen.frame.minX, dy: -screen.frame.minY)
        // Places are kept by the top edge: a long picture shows its top on the card.
        x = Spring(from.minX); y = Spring(from.maxY); w = Spring(from.width); h = Spring(from.height); radius = Spring(r)
        natural = CGSize(width: image.width, height: image.height)
        panel.ignoresMouseEvents = true
        let view = NSView(frame: NSRect(origin: .zero, size: screen.frame.size))
        view.wantsLayer = true
        panel.contentView = view
        panel.setFrame(screen.frame, display: false)
        edge.backgroundColor = CGColor(gray: 1, alpha: 1)
        edge.shadowOpacity = 0.42
        edge.shadowRadius = 30
        edge.shadowOffset = CGSize(width: 0, height: -20)
        clip.masksToBounds = true
        clip.backgroundColor = CGColor(gray: 1, alpha: 1)
        // Too large for one texture, and only seen small.
        picture.contents = max(image.width, image.height) > 8_000 ? Exporter.small(image, width: 600) : image
        picture.contentsGravity = .resize
        clip.addSublayer(picture)
        view.layer?.addSublayer(edge)
        view.layer?.addSublayer(clip)
        put()
        panel.orderFrontRegardless()
        lift = lift.going(to: 1.4, response: 0.3, damping: 0.5)
        ticker.run(in: view)
    }

    func land(on rect: CGRect, radius r: CGFloat, then: @escaping () -> Void) {
        isLanding = true
        landed = then
        // It comes loose first, also when the file was saved in no time.
        DispatchQueue.main.asyncAfter(deadline: .now() + max(0, 0.25 - Double(age))) { [self] in
            let to = rect.offsetBy(dx: -screen.frame.minX, dy: -screen.frame.minY), t = Self.landing
            // Across and down have their own pace, so the path bends a little.
            x = x.going(to: to.minX, response: t * 1.1, damping: 0.9)
            y = y.going(to: to.maxY, response: t * 0.86, damping: 0.9)
            w = w.going(to: to.width, response: t, damping: 0.92)
            h = h.going(to: to.height, response: t, damping: 0.92)
            radius = radius.going(to: r, response: t, damping: 0.95)
            lift = lift.going(to: 0, response: 0.5, damping: 0.8)
            if let view = panel.contentView { ticker.run(in: view) }
            DispatchQueue.main.asyncAfter(deadline: .now() + Double(t) * 1.45) { [self] in
                landed?()
                landed = nil
            }
        }
    }

    private func step(_ dt: CGFloat) -> Bool {
        age += dt
        x = x.stepped(dt); y = y.stepped(dt); w = w.stepped(dt); h = h.stepped(dt); radius = radius.stepped(dt); lift = lift.stepped(dt)
        put()
        return ![x, y, w, h, radius, lift].allSatisfy(\.isAtRest)
    }

    private func put() {
        let up = 1 + 0.022 * lift.value, width = max(w.value, 1) * up, height = max(h.value, 1) * up
        let r = CGRect(x: x.value - (width - w.value) / 2, y: y.value - h.value - (height - h.value) / 2, width: width, height: height)
        let k = max(width / natural.width, height / natural.height), size = CGSize(width: natural.width * k, height: natural.height * k)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        edge.frame = r.insetBy(dx: -3, dy: -3)
        edge.cornerRadius = max(radius.value, 0) + 3
        edge.shadowPath = CGPath(roundedRect: edge.bounds, cornerWidth: min(edge.cornerRadius, edge.bounds.width / 2), cornerHeight: min(edge.cornerRadius, edge.bounds.height / 2), transform: nil)
        clip.frame = r
        clip.cornerRadius = max(radius.value, 0)
        picture.frame = CGRect(x: (width - size.width) / 2, y: height - size.height, width: size.width, height: size.height)
        CATransaction.commit()
    }

    func fade() {
        ticker.stop()
        let panel = panel
        NSAnimationContext.runAnimationGroup({ $0.duration = 0.2; panel.animator().alphaValue = 0 }, completionHandler: { panel.orderOut(nil) })
    }

    func close() {
        ticker.stop()
        panel.orderOut(nil)
    }
}
