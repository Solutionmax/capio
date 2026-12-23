import AppKit
import Carbon.HIToolbox
import CapioCore

/// The countdown over the area: a large number in a dark circle, and a line that runs round the area once while it
/// counts, so you see the time without looking at the number. Part of the overlay, which is gone before the first frame.
final class CountdownView: NSView {
    /// The area in the overlay's points, and the radius of its corners.
    var selection: CGRect = .zero { didSet { needsDisplay = true } }
    var radius: CGFloat = 10
    var number = 3
    /// Red only records.
    var line = Theme.record
    /// How far this second is, and the whole countdown, 0 to 1.
    private var second = 0.3
    private var all = 0.0

    static let diameter: CGFloat = 190

    override var isFlipped: Bool { true }
    /// Clicks go through to the canvas (which ignores them while counting down).
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func show(number: Int, second: Double, all: Double) {
        self.number = number
        self.second = second
        self.all = all
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        drawLine(in: ctx)
        // The circle fits in a small area too.
        let size = min(Self.diameter, max(min(selection.width, selection.height) - 16, 84)), c = CGPoint(x: selection.midX, y: selection.midY)
        ctx.setFillColor(CGColor(srgbRed: 10 / 255, green: 20 / 255, blue: 28 / 255, alpha: 0.62))
        ctx.fillEllipse(in: CGRect(x: c.x - size / 2, y: c.y - size / 2, width: size, height: size))
        // A new number comes in large and falls into place; at the end of its second it fades.
        let calm = Theme.isCalm, scale = calm ? 1 : 1 + 0.5 * pow(max(1 - second * 4, 0), 3), alpha = calm ? 1 : second > 0.82 ? 1 - (second - 0.82) / 0.18 : min(second * 8, 1)
        let font = NSFont.systemFont(ofSize: size * 0.59 * scale, weight: .bold)
        let digits = NSAttributedString(string: "\(number)", attributes: [
            .font: font.fontDescriptor.withDesign(.rounded).flatMap { NSFont(descriptor: $0, size: font.pointSize) } ?? font,
            .foregroundColor: NSColor(white: 1, alpha: alpha),
        ])
        let box = digits.size()
        digits.draw(at: CGPoint(x: c.x - box.width / 2, y: c.y - box.height / 2))
    }

    private func drawLine(in ctx: CGContext) {
        let r = selection.insetBy(dx: -2, dy: -2).intersection(bounds.insetBy(dx: 2.5, dy: 2.5)), corner = max(min(radius + 2, r.width / 2, r.height / 2), 0)
        ctx.setLineWidth(2)
        ctx.setStrokeColor(CGColor(gray: 1, alpha: 0.55))
        ctx.addPath(CGPath(roundedRect: r, cornerWidth: corner, cornerHeight: corner, transform: nil))
        ctx.strokePath()
        guard all > 0 else { return }
        // Clockwise from the middle of the top.
        let path = CGMutablePath()
        path.move(to: CGPoint(x: r.midX, y: r.minY))
        for (a, b) in [(CGPoint(x: r.maxX, y: r.minY), CGPoint(x: r.maxX, y: r.maxY)), (CGPoint(x: r.maxX, y: r.maxY), CGPoint(x: r.minX, y: r.maxY)),
                       (CGPoint(x: r.minX, y: r.maxY), CGPoint(x: r.minX, y: r.minY)), (CGPoint(x: r.minX, y: r.minY), CGPoint(x: r.midX, y: r.minY))] {
            path.addArc(tangent1End: a, tangent2End: b, radius: corner)
        }
        path.addLine(to: CGPoint(x: r.midX, y: r.minY))
        let length = 2 * (r.width + r.height) - 8 * corner + 2 * .pi * corner
        ctx.setLineDash(phase: 0, lengths: [length * min(all, 1), length * 2])
        ctx.setLineWidth(5)
        ctx.setLineCap(.round)
        ctx.setStrokeColor(line.cgColor)
        ctx.addPath(path)
        ctx.strokePath()
        ctx.setLineDash(phase: 0, lengths: [])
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
        // Return, keypad Enter, Esc. A key another app holds is skipped; the overlay still hears it while it has the keyboard.
        register([(kVK_Return, 1), (kVK_ANSI_KeypadEnter, 2), (kVK_Escape, 3)])
    }

    /// Only Esc: Return stays with the app in front.
    init(escape: @escaping () -> Void) {
        onReturn = {}
        onEscape = escape
        register([(kVK_Escape, 3)])
    }

    private func register(_ keys: [(code: Int, id: Int)]) {
        Self.installHandlerOnce()
        Self.current = self
        for (code, id) in keys {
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
