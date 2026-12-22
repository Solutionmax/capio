import AppKit
import CapioCore

/// Borderless window over one display: the frozen picture, the dim, the selection and what is drawn on it. It has the
/// keyboard as long as it is there; the bar is a panel of its own above it (`Bar`).
final class OverlayWindow: NSWindow {
    let canvas: CanvasView
    let root: OverlayRoot
    /// Above the menu bar, below pop up menus.
    static let overlayLevel = NSWindow.Level(rawValue: Int(CGWindowLevelForKey(.mainMenuWindow)) + 2)

    /// `frame`: somewhere else than on the frozen screen, for the snapshot run.
    init(frozen: FrozenScreen, tools: DrawModel, frame: NSRect? = nil) {
        let place = frame ?? frozen.screen.frame
        canvas = CanvasView(frozen: frozen, tools: tools)
        root = OverlayRoot(frozen: frozen, canvas: canvas, size: place.size)
        super.init(contentRect: place, styleMask: .borderless, backing: .buffered, defer: false)
        level = Self.overlayLevel
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        isReleasedWhenClosed = false
        acceptsMouseMovedEvents = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        contentView = root
        setFrame(place, display: false)
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }

    /// What the notch takes at the top: the bar stays out of it.
    var notch: CGFloat { canvas.frozen.screen.safeAreaInsets.top }

    /// A rectangle in this window's view points (top left origin) in Cocoa screen coordinates.
    func cocoa(_ r: CGRect) -> NSRect {
        NSRect(x: frame.minX + r.minX, y: frame.maxY - r.maxY, width: r.width, height: r.height)
    }
}

/// Stacks the frozen picture, the canvas and, while a recording is about to start, the countdown.
final class OverlayRoot: NSView {
    let canvas: CanvasView
    private let picture: NSView
    var countdown: CountdownView? {
        didSet {
            guard oldValue !== countdown else { return }
            oldValue?.removeFromSuperview()
            if let countdown { countdown.frame = bounds; addSubview(countdown) }
        }
    }

    init(frozen: FrozenScreen, canvas: CanvasView, size: CGSize) {
        self.canvas = canvas
        picture = NSView(frame: NSRect(origin: .zero, size: size))
        super.init(frame: NSRect(origin: .zero, size: size))
        picture.wantsLayer = true
        picture.layer?.contents = frozen.image
        picture.layer?.contentsGravity = .resize
        picture.autoresizingMask = [.width, .height]
        canvas.frame = bounds
        canvas.autoresizingMask = [.width, .height]
        addSubview(picture)
        addSubview(canvas)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    /// Live: the frozen picture goes, so the dim lies over the real screen (a recording shows what is there now).
    func setLive(_ live: Bool) { picture.isHidden = live }
}
