import AppKit

/// What is round the recorded area while it is recorded: the rest of the screen a little darker and a red edge, just
/// outside the area. Clicks go through it, and it is not in the video.
final class RecordingEdge: NSPanel {
    /// `area` in the screen's view points (top left origin), `radius` of its corners.
    init(screen: NSRect, area: CGRect, radius: CGFloat) {
        super.init(contentRect: screen, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        level = .statusBar
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        contentView = EdgeView(area: area, radius: radius)
    }

    func show() {
        alphaValue = Theme.isCalm ? 1 : 0
        orderFrontRegardless()
        NSAnimationContext.runAnimationGroup { $0.duration = 0.25; animator().alphaValue = 1 }
    }
}

private final class EdgeView: NSView {
    private let area: CGRect
    private let radius: CGFloat

    init(area: CGRect, radius: CGFloat) {
        self.area = area
        self.radius = min(radius, area.width / 2, area.height / 2)
        super.init(frame: .zero)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.setFillColor(CGColor(srgbRed: 4 / 255, green: 12 / 255, blue: 18 / 255, alpha: 0.24))
        ctx.addRect(bounds)
        ctx.addPath(CGPath(roundedRect: area, cornerWidth: radius, cornerHeight: radius, transform: nil))
        ctx.fillPath(using: .evenOdd)
        // Outside the area; along the side of the screen where there is no outside.
        let line = area.insetBy(dx: -2, dy: -2).intersection(bounds.insetBy(dx: 2, dy: 2))
        ctx.setShadow(offset: .zero, blur: 8, color: Theme.record.withAlphaComponent(0.5).cgColor)
        ctx.setStrokeColor(Theme.record.cgColor)
        ctx.setLineWidth(4)
        ctx.addPath(CGPath(roundedRect: line, cornerWidth: radius + 2, cornerHeight: radius + 2, transform: nil))
        ctx.strokePath()
    }
}

/// Transparent, click-through layer over the area; a ring grows where you click (it is in the video).
final class ClickLayer: NSPanel {
    init(frame: NSRect) {
        super.init(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        level = .statusBar
        isReleasedWhenClosed = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        contentView = NSView(frame: NSRect(origin: .zero, size: frame.size))
        contentView?.wantsLayer = true
    }

    func ring(at p: NSPoint) {
        guard let host = contentView?.layer else { return }
        let ring = CAShapeLayer()
        ring.path = CGPath(ellipseIn: CGRect(x: -22, y: -22, width: 44, height: 44), transform: nil)
        ring.position = p
        ring.fillColor = Theme.accent.withAlphaComponent(0.25).cgColor
        ring.strokeColor = Theme.accent.cgColor
        ring.lineWidth = 2.5
        host.addSublayer(ring)
        let grow = CABasicAnimation(keyPath: "transform.scale")
        grow.fromValue = 0.3
        grow.toValue = 1.2
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 1
        fade.toValue = 0
        let group = CAAnimationGroup()
        group.animations = [grow, fade]
        group.duration = 0.6
        group.timingFunction = CAMediaTimingFunction(controlPoints: 0.16, 1, 0.3, 1)
        ring.opacity = 0
        ring.add(group, forKey: "ring")
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) { ring.removeFromSuperlayer() }
    }
}
