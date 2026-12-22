import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// The webcam in a corner of the recorded area; it is in the video. You drag it to another corner. With the pointer on it
/// a strip of buttons shows, which is a window of its own and stays out of the video, like the ring that moves with your voice.
final class CameraBubble: NSPanel {
    let feed: CameraFeed
    /// The recorded area in Cocoa screen coordinates; the bubble stays in it.
    private(set) var area: NSRect
    /// The cross on the strip.
    var onClose: (() -> Void)?

    private var shape = CamShape(stored: Prefs.defaults.string(forKey: Prefs.Key.camShape))
    private var size = CamPlace.size(stored: Prefs.defaults.double(forKey: Prefs.Key.camSize))
    private var corner = CamPlace.Corner()
    private var place: SpringRect
    private lazy var ticker = Ticker { [weak self] dt in self?.move(dt) ?? false }
    /// Where in the bubble it is held, and the last places of the pointer for the speed it is let go with.
    private var hold: NSPoint?
    private var trail: [(time: TimeInterval, point: NSPoint)] = []
    private let halo = NSPanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
    private let ring = CALayer()
    private var voice: CGFloat = 0
    private var strip: CameraStrip?
    private var watch: Timer?
    /// Shown when the camera gives no picture, so the bubble does not just stay black.
    private let note = NSTextField(wrappingLabelWithString: "No picture from this camera")
    /// How long a camera gets to give its first frame.
    static let patience: TimeInterval = 2
    private static let haloRoom: CGFloat = 12

    /// In its corner of `area`, as large and in the shape it had last time.
    convenience init(area: NSRect, feed: CameraFeed) {
        self.init(frame: area, area: area, feed: feed)
        let box = CamPlace.box(shape, size: size, in: area.size)
        place = SpringRect(CamPlace.frame(box.size, in: area, corner: corner), radius: box.radius)
        put()
    }

    /// At exactly this place, for a picture of it.
    convenience init(frame: NSRect, device: AVCaptureDevice?) { self.init(frame: frame, area: frame, feed: CameraFeed(device: device)) }

    private init(frame: NSRect, area: NSRect, feed: CameraFeed) {
        self.feed = feed
        self.area = area
        place = SpringRect(frame, radius: min(frame.width, frame.height) / 2)
        super.init(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        for w in [self, halo] {
            w.isOpaque = false
            w.backgroundColor = .clear
            w.level = .statusBar
            w.isReleasedWhenClosed = false
            w.hidesOnDeactivate = false
            w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        }
        hasShadow = true
        halo.hasShadow = false
        halo.ignoresMouseEvents = true
        halo.contentView = NSView()
        halo.contentView?.wantsLayer = true
        ring.borderColor = Theme.ns(Prefs.accentChoice.lit).withAlphaComponent(0.8).cgColor
        halo.contentView?.layer?.addSublayer(ring)
        contentView = BubbleView(feed: feed, note: note)
        put()
        feed.onFirstPicture = { [weak self] in self?.note.isHidden = true }
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.patience) { [weak self] in
            guard let self, !self.feed.hasPicture else { return }
            self.note.isHidden = false
        }
    }

    /// On screen, above the overlay or (while recording) above everything else.
    func show(level: NSWindow.Level) {
        self.level = level
        halo.level = level
        strip?.level = level
        orderFrontRegardless()
        halo.order(.below, relativeTo: windowNumber)
        guard watch == nil else { return }
        let t = Timer(timeInterval: 1.0 / 30, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.look() } }
        RunLoop.main.add(t, forMode: .common)
        watch = t
    }

    /// Out of sight while a new area is being drawn; the camera stays on.
    func hide() {
        watch?.invalidate()
        watch = nil
        strip?.orderOut(nil)
        halo.orderOut(nil)
        orderOut(nil)
    }

    func shutDown() {
        hide()
        ticker.stop()
        feed.stop()
    }

    /// The area moved or changed size: the bubble goes along, at once while the mouse has it.
    func follow(_ next: NSRect) {
        guard next != area else { return }
        area = next
        let box = CamPlace.box(shape, size: size, in: area.size)
        place = SpringRect(CamPlace.frame(box.size, in: area, corner: corner), radius: box.radius)
        put()
    }

    /// The ring around the bubble grows with how loud the microphone is.
    func hear(_ level: Float) {
        voice = CGFloat(min(max(level, 0), 1)) * 9
        drawRing()
    }

    private func drawRing() {
        ring.borderWidth = voice + 1
        ring.frame = CGRect(origin: .zero, size: halo.frame.size).insetBy(dx: Self.haloRoom - voice, dy: Self.haloRoom - voice)
        ring.cornerRadius = min(place.corner + voice, ring.frame.width / 2, ring.frame.height / 2)
    }

    // MARK: shape, size, place

    fileprivate func change(shape next: CamShape? = nil, size to: CGFloat? = nil) {
        shape = next ?? shape
        size = to ?? size
        Prefs.defaults.set(shape.rawValue, forKey: Prefs.Key.camShape)
        Prefs.defaults.set(Double(size), forKey: Prefs.Key.camSize)
        goHome()
    }

    fileprivate func set(blurred: Bool? = nil, mirrored: Bool? = nil) {
        if let blurred { Prefs.defaults.set(blurred, forKey: Prefs.Key.camBlur) }
        if let mirrored { Prefs.defaults.set(mirrored, forKey: Prefs.Key.camMirror) }
        feed.look(blurred: Prefs.camBlur, mirrored: Prefs.camMirror)
    }

    /// To its corner, with the speed it has.
    private func goHome(_ v: CGVector = .zero) {
        let box = CamPlace.box(shape, size: size, in: area.size), to = CamPlace.frame(box.size, in: area, corner: corner)
        guard !Theme.isCalm, let contentView else { place = SpringRect(to, radius: box.radius); put(); return }
        place = place.going(to: to, radius: box.radius, response: 0.42, damping: 0.7, speed: v)
        ticker.run(in: contentView)
    }

    private func move(_ dt: CGFloat) -> Bool {
        guard hold == nil else { return false }
        place = place.stepped(dt)
        put()
        return !place.isAtRest
    }

    private func put() {
        setFrame(place.rect, display: true)
        halo.setFrame(place.rect.insetBy(dx: -Self.haloRoom, dy: -Self.haloRoom), display: false)
        drawRing()
        (contentView as? BubbleView)?.radius = min(place.corner, place.rect.width / 2, place.rect.height / 2)
        strip?.follow(place.rect)
    }

    override func mouseDown(with e: NSEvent) {
        let p = NSEvent.mouseLocation
        hold = NSPoint(x: p.x - frame.minX, y: p.y - frame.minY)
        trail = [(e.timestamp, p)]
        NSCursor.closedHand.set()
        strip?.fade(out: true)
    }

    override func mouseDragged(with e: NSEvent) {
        guard let hold else { return }
        let p = NSEvent.mouseLocation
        trail = trail.suffix(4) + [(e.timestamp, p)]
        place = SpringRect(CamPlace.clamp(NSRect(origin: NSPoint(x: p.x - hold.x, y: p.y - hold.y), size: frame.size), in: area), radius: place.corner)
        put()
    }

    /// Let go: it slides on to the corner it was thrown at.
    override func mouseUp(with e: NSEvent) {
        guard hold != nil, let first = trail.first, let last = trail.last else { return }
        hold = nil
        NSCursor.arrow.set()
        let dt = CGFloat(max(e.timestamp - first.time, 0.016))
        let v = CGVector(dx: (last.point.x - first.point.x) / dt, dy: (last.point.y - first.point.y) / dt)
        corner = CamPlace.corner(of: frame, velocity: v, in: area)
        goHome(v)
    }

    /// The strip shows with the pointer on the bubble, on the strip, or on its way between the two.
    private func look() {
        let p = NSEvent.mouseLocation
        let isOn = hold == nil && (frame.insetBy(dx: -8, dy: -8).contains(p) || (strip?.isShown == true && strip?.reach.contains(p) == true))
        if isOn, strip == nil { strip = CameraStrip(bubble: self) }
        strip?.show(isOn, next: place.target, level: level)
    }

    /// The strip without a pointer, for the scenes.
    func demoStrip() {
        strip = strip ?? CameraStrip(bubble: self)
        watch?.invalidate()
        watch = nil
        strip?.show(true, next: place.target, level: level)
    }
}

/// The picture in its shape with a white ring.
private final class BubbleView: NSView {
    private let picture: CameraView
    private let edge = CALayer()
    var radius: CGFloat = 0 { didSet { if radius != oldValue { needsLayout = true } } }

    init(feed: CameraFeed, note: NSTextField) {
        picture = CameraView(feed: feed)
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.backgroundColor = CGColor(gray: 0, alpha: 1)
        picture.autoresizingMask = [.width, .height]
        addSubview(picture)
        note.font = .systemFont(ofSize: 11, weight: .semibold)
        note.textColor = .white
        note.alignment = .center
        note.isHidden = true
        note.translatesAutoresizingMaskIntoConstraints = false
        addSubview(note)
        NSLayoutConstraint.activate([note.centerXAnchor.constraint(equalTo: centerXAnchor), note.centerYAnchor.constraint(equalTo: centerYAnchor),
                                     note.widthAnchor.constraint(lessThanOrEqualTo: widthAnchor, constant: -28)])
        edge.borderWidth = 3
        edge.borderColor = CGColor(gray: 1, alpha: 1)
        edge.zPosition = 1
        layer?.addSublayer(edge)
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel("Webcam, drag it to another corner")
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    /// The whole bubble is one thing to drag; its window handles the mouse.
    override func hitTest(_ point: NSPoint) -> NSView? { super.hitTest(point) == nil ? nil : self }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        let isRound = radius >= min(bounds.width, bounds.height) / 2 - 1
        for l in [layer, edge].compactMap({ $0 }) {
            l.cornerRadius = radius
            l.cornerCurve = isRound ? .circular : .continuous
        }
        edge.frame = bounds
        CATransaction.commit()
        window?.invalidateShadow()
    }
}

/// The buttons that belong to the bubble.
private final class CameraStrip: NSPanel {
    private weak var bubble: CameraBubble?
    private(set) var isShown = false
    private static let room = HUD.room
    private static let height: CGFloat = 44

    init(bubble: CameraBubble) {
        self.bubble = bubble
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        allowsToolTipsWhenApplicationIsInactive = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        let host = NSHostingView(rootView: StripView(bubble: bubble).padding(Self.room))
        contentView = host
        setContentSize(host.fittingSize)
        alphaValue = 0
    }

    /// The strip and the gap to the bubble: moving from one to the other must not lose it.
    var reach: NSRect { frame.insetBy(dx: Self.room - 6, dy: Self.room - 14) }

    func show(_ on: Bool, next home: NSRect, level: NSWindow.Level) {
        guard on != isShown else { return }
        if on {
            self.level = level
            isShown = true
            follow(home)
            orderFrontRegardless()
        }
        fade(out: !on)
    }

    func fade(out: Bool) {
        isShown = !out
        ignoresMouseEvents = out
        NSAnimationContext.runAnimationGroup {
            $0.duration = Theme.isCalm ? 0 : 0.16
            animator().alphaValue = out ? 0 : 1
        }
    }

    /// Above the bubble, below it without room; never away from under the pointer.
    func follow(_ b: NSRect) {
        guard isShown, let screen = (bubble?.screen ?? NSScreen.main)?.frame else { return }
        guard alphaValue == 0 || !frame.insetBy(dx: Self.room, dy: Self.room).contains(NSEvent.mouseLocation) else { return }
        let w = frame.width - 2 * Self.room, hasRoomAbove = b.maxY + 10 + Self.height <= screen.maxY - 30
        let x = min(max(b.midX - w / 2, screen.minX + 10), screen.maxX - w - 10)
        let y = hasRoomAbove ? b.maxY + 10 : b.minY - 10 - Self.height
        setFrameOrigin(NSPoint(x: x - Self.room, y: y - Self.room))
    }
}

private struct StripView: View {
    weak var bubble: CameraBubble?
    @AppStorage(Prefs.Key.camShape, store: Prefs.defaults) private var shape = CamShape.circle.rawValue
    @AppStorage(Prefs.Key.camSize, store: Prefs.defaults) private var size = Double(CamPlace.sizes[1])
    @AppStorage(Prefs.Key.camBlur, store: Prefs.defaults) private var blur = false
    @AppStorage(Prefs.Key.camMirror, store: Prefs.defaults) private var mirror = true
    private static let button: CGFloat = 34

    var body: some View {
        let now = CamPlace.size(stored: size)
        HStack(spacing: 2) {
            PickRow(ids: CamShape.allCases, picked: CamShape(stored: shape), spacing: 2, patch: AnyShapeStyle(.white.opacity(0.24))) { s in
                Button { bubble?.change(shape: s) } label: { ShapeIcon(shape: s).frame(width: Self.button, height: Self.button) }
                    .buttonStyle(GlassStyle(isOn: s.rawValue == shape)).tip(s.title, isLabel: true).accessibilityLabel(s.title)
                    .accessibilityAddTraits(s.rawValue == shape ? .isSelected : [])
            }
            step("minus", "Smaller", to: CamPlace.next(after: now, bigger: false), from: now)
            step("plus", "Bigger", to: CamPlace.next(after: now, bigger: true), from: now)
            GlassButton(symbol: "person.and.background.dotted", tip: "Blur the room", isOn: blur, soft: true, size: Self.button) { bubble?.set(blurred: !blur) }
            GlassButton(symbol: "arrow.left.and.right.righttriangle.left.righttriangle.right", tip: "Mirror", isOn: mirror, soft: true, size: Self.button) {
                bubble?.set(mirrored: !mirror)
            }
            GlassButton(symbol: "xmark", tip: "Turn camera off", size: Self.button) { bubble?.onClose?() }
        }
        .padding(5).hudGlass(radius: 22).fixedSize()
    }

    private func step(_ symbol: String, _ tip: String, to next: CGFloat, from now: CGFloat) -> some View {
        GlassButton(symbol: symbol, tip: tip, size: Self.button) { bubble?.change(size: next) }.disabled(next == now).opacity(next == now ? 0.4 : 1)
    }
}

struct ShapeIcon: View {
    let shape: CamShape

    var body: some View {
        switch shape {
        case .circle: Circle().strokeBorder(lineWidth: 1.7).frame(width: 14, height: 14)
        case .soft: RoundedRectangle(cornerRadius: 3.5).strokeBorder(lineWidth: 1.7).frame(width: 17, height: 12)
        case .tall: RoundedRectangle(cornerRadius: 3.5).strokeBorder(lineWidth: 1.7).frame(width: 11, height: 15)
        }
    }
}
