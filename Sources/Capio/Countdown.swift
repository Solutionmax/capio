import AppKit
import Carbon.HIToolbox
import CapioCore

/// The countdown over the selection: a big number in a dark circle with a red ring that runs round each second,
/// and the keys under it. Part of the overlay, which is gone before the capture starts, so it is never in the video.
final class CountdownView: NSView {
    /// The selection, in the overlay's points.
    var selection: CGRect = .zero { didSet { needsDisplay = true } }
    var number = 3 { didSet { needsDisplay = true } }
    /// How far the ring has run through this second, 0 to 1.
    var progress: CGFloat = 0 { didSet { needsDisplay = true } }

    static let diameter: CGFloat = 130

    override var isFlipped: Bool { true }
    /// Clicks go through to the canvas (which ignores them while counting down).
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let c = CGPoint(x: selection.midX, y: selection.midY)
        let r = Self.diameter / 2
        let circle = CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r)
        ctx.setFillColor(CGColor(srgbRed: 20 / 255, green: 20 / 255, blue: 24 / 255, alpha: 0.62))
        ctx.fillEllipse(in: circle)
        ctx.setStrokeColor(CGColor(gray: 1, alpha: 0.18))
        ctx.setLineWidth(5)
        ctx.strokeEllipse(in: circle.insetBy(dx: 2.5, dy: 2.5))
        if progress > 0 {
            // From twelve o'clock, clockwise on screen (the view is flipped).
            ctx.setStrokeColor(NSColor.systemRed.cgColor)
            ctx.setLineCap(.round)
            ctx.addArc(center: c, radius: r - 2.5, startAngle: -.pi / 2, endAngle: -.pi / 2 + 2 * .pi * min(progress, 1), clockwise: false)
            ctx.strokePath()
        }
        let digits = NSAttributedString(string: "\(number)", attributes: [
            .font: NSFont.systemFont(ofSize: 64, weight: .heavy), .foregroundColor: NSColor.white,
        ])
        let size = digits.size()
        digits.draw(at: CGPoint(x: c.x - size.width / 2, y: c.y - size.height / 2))
        drawNote(under: circle, centerX: c.x)
    }

    /// "Recording starts in 3 · ⏎ now · Esc cancel", the keys in light caps: under the selection on the dim, as in
    /// the mockup. Without room there it goes inside, under the circle, on a dark pill so it reads on any content.
    private func drawNote(under circle: CGRect, centerX: CGFloat) {
        let shadow = NSShadow()
        shadow.shadowBlurRadius = 3
        shadow.shadowOffset = NSSize(width: 0, height: -1)
        shadow.shadowColor = NSColor(white: 0, alpha: 0.6)
        let text: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 14, weight: .semibold), .foregroundColor: NSColor.white, .shadow: shadow]
        let key: [NSAttributedString.Key: Any] = [.font: NSFont.monospacedSystemFont(ofSize: 12, weight: .semibold), .foregroundColor: NSColor.white]
        let parts: [(String, Bool)] = [("Recording starts in \(number) · ", false), ("⏎", true), (" now · ", false), ("Esc", true), (" cancel", false)]
        let pieces = parts.map { NSAttributedString(string: $0.0, attributes: $0.1 ? key : text) }
        let capPad: CGFloat = 6
        let widths = zip(pieces, parts).map { $0.size().width + ($1.1 ? 2 * capPad : 0) }
        let total = widths.reduce(0, +)
        var x = centerX - total / 2
        let lineHeight = pieces[0].size().height
        let below = selection.maxY + 16
        let fits = below + lineHeight + 8 <= bounds.maxY
        let top = fits ? below : min(circle.maxY + 22, selection.maxY - lineHeight - 14)
        if !fits {
            NSColor(srgbRed: 20 / 255, green: 20 / 255, blue: 24 / 255, alpha: 0.62).setFill()
            let pill = CGRect(x: x - 14, y: top - 7, width: total + 28, height: lineHeight + 14)
            NSBezierPath(roundedRect: pill, xRadius: pill.height / 2, yRadius: pill.height / 2).fill()
        }
        for ((piece, part), width) in zip(zip(pieces, parts), widths) {
            if part.1 {
                let cap = CGRect(x: x, y: top - 2, width: width, height: lineHeight + 4)
                NSColor(white: 1, alpha: 0.2).setFill()
                NSBezierPath(roundedRect: cap, xRadius: 5, yRadius: 5).fill()
                piece.draw(at: CGPoint(x: x + capPad, y: top + (lineHeight - piece.size().height) / 2))
            } else {
                piece.draw(at: CGPoint(x: x, y: top))
            }
            x += width
        }
    }
}

/// Return and Esc for the whole system while the countdown runs, so they still work after a click in another app
/// (the overlay lets clicks through then). Carbon hot keys need no permission; they are let go when the countdown ends.
/// 'CAPD', apart from Capio's own shortcuts ('CAPI').
private let countdownKeySignature = OSType(0x4341_5044)

@MainActor
final class CountdownKeys {
    private static var handler: EventHandlerRef?
    private static weak var current: CountdownKeys?
    private var refs: [EventHotKeyRef] = []
    private let onReturn: () -> Void
    private let onEscape: () -> Void

    init(onReturn: @escaping () -> Void, onEscape: @escaping () -> Void) {
        self.onReturn = onReturn
        self.onEscape = onEscape
        Self.installHandlerOnce()
        Self.current = self
        // Return, keypad Enter, Esc. A key another app holds is skipped; the overlay still hears it while it has the keyboard.
        for (code, id) in [(kVK_Return, 1), (kVK_ANSI_KeypadEnter, 2), (kVK_Escape, 3)] {
            var ref: EventHotKeyRef?
            let status = RegisterEventHotKey(UInt32(code), 0, EventHotKeyID(signature: countdownKeySignature, id: UInt32(id)),
                                             GetApplicationEventTarget(), 0, &ref)
            if status == noErr, let ref { refs.append(ref) } else { log.info("countdown key \(code) not registered (status \(status))") }
        }
    }

    func release() {
        refs.forEach { UnregisterEventHotKey($0) }
        refs = []
        if Self.current === self { Self.current = nil }
    }

    private func fire(_ id: UInt32) {
        if id == 3 { onEscape() } else { onReturn() }
    }

    /// Installed after Capio's own handler, so it sees hot keys first and passes on the ones that are not its own.
    private static func installHandlerOnce() {
        guard handler == nil else { return }
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
            var id = EventHotKeyID()
            GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID),
                              nil, MemoryLayout<EventHotKeyID>.size, nil, &id)
            guard id.signature == countdownKeySignature else { return OSStatus(eventNotHandledErr) }
            let pressed = id.id
            DispatchQueue.main.async { MainActor.assumeIsolated { CountdownKeys.current?.fire(pressed) } }
            return noErr
        }, 1, &spec, nil, &handler)
    }
}
