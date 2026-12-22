import AppKit
import CapioCore

/// Capio's own glyph in the menu bar: viewfinder corners around a dot.
@MainActor
final class MenuBarIcon {
    /// The one in the menu bar; nil in a test run without one.
    private(set) static weak var current: MenuBarIcon?
    private let button: NSStatusBarButton
    /// 0 is the plain glyph, 1 has its corners closed round a dot in the accent.
    private var shut = Spring(0)
    private lazy var ticker = Ticker { [weak self] dt in self?.step(dt) ?? false }
    private var opening: DispatchWorkItem?

    init(button: NSStatusBarButton) {
        self.button = button
        Self.current = self
        rest()
    }

    /// The plain glyph.
    func rest() {
        opening?.cancel()
        ticker.stop()
        shut = Spring(0)
        draw()
    }

    /// A capture landed: the corners close for a moment and the dot goes to the accent.
    func captured() {
        guard button.image != nil else { return } // the time of a recording is there
        opening?.cancel()
        go(to: 1)
        let work = DispatchWorkItem { MainActor.assumeIsolated { [weak self] in self?.go(to: 0) } }
        opening = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.6, execute: work)
    }

    /// A small badge while an update waits.
    var hasUpdate = false { didSet { if hasUpdate != oldValue, button.image != nil { draw() } } }

    private func go(to end: CGFloat) {
        shut = Theme.isCalm ? Spring(end) : shut.going(to: end, response: 0.34, damping: 0.5)
        if Theme.isCalm { draw() } else { ticker.run(in: button) }
    }

    private func step(_ dt: CGFloat) -> Bool {
        guard button.image != nil else { return false }
        shut = shut.stepped(dt)
        draw()
        return !shut.isAtRest
    }

    private func draw() {
        let isPlain = shut.isAtRest && shut.value == 0 && !hasUpdate
        button.image = isPlain ? Theme.menuBarIcon : Self.glyph(shut: shut.value, badge: hasUpdate)
    }

    /// With colour in it macOS no longer tints the glyph, so the corners take the menu bar's own text colour here.
    static func glyph(shut: CGFloat, badge: Bool) -> NSImage {
        let accent = Theme.accent
        return NSImage(size: NSSize(width: 18, height: 18), flipped: true) { _ in
            guard let ctx = NSGraphicsContext.current?.cgContext else { return false }
            let ink = NSColor.labelColor, c: CGFloat = 9, reach = 6 * (1 - 0.14 * shut), arm: CGFloat = 4.5
            ctx.setLineWidth(1.7)
            ctx.setLineCap(.round)
            ctx.setLineJoin(.round)
            ctx.setStrokeColor(ink.cgColor)
            for (sx, sy) in [(-1.0, -1.0), (1, -1), (1, 1), (-1, 1)] as [(CGFloat, CGFloat)] {
                let x = c + sx * reach, y = c + sy * reach
                ctx.move(to: CGPoint(x: x, y: y - sy * arm))
                ctx.addLine(to: CGPoint(x: x, y: y))
                ctx.addLine(to: CGPoint(x: x - sx * arm, y: y))
            }
            ctx.strokePath()
            let t = min(max(shut, 0), 1), r = 2.6 + 0.8 * shut
            let dot = ink.usingColorSpace(.sRGB)?.blended(withFraction: t, of: accent) ?? accent
            ctx.setFillColor(dot.cgColor)
            ctx.fillEllipse(in: CGRect(x: c - r, y: c - r, width: 2 * r, height: 2 * r))
            guard badge else { return true }
            // Its edge is cut out of the glyph, so it reads on any menu bar.
            let spot = CGRect(x: 11.5, y: 0, width: 6.5, height: 6.5)
            ctx.setBlendMode(.clear)
            ctx.fillEllipse(in: spot.insetBy(dx: -1.4, dy: -1.4))
            ctx.setBlendMode(.normal)
            ctx.setFillColor(accent.cgColor)
            ctx.fillEllipse(in: spot)
            return true
        }
    }
}
