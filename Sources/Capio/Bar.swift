import AppKit
import CapioCore
import SwiftUI

/// What the bar makes of a selection. The shortcuts start with one of them picked.
enum CaptureMode: CaseIterable {
    case capture, fullPage, text, screencast, gif

    var title: String {
        switch self {
        case .capture: return "Screenshot"
        case .fullPage: return "Full page"
        case .text: return "Text"
        case .screencast: return "Video"
        case .gif: return "GIF"
        }
    }

    /// The word on the big button.
    var go: String { isRecorded ? "Record" : self == .text ? "Copy" : "Take" }
    /// Made over time, from the live screen.
    var isRecorded: Bool { self == .screencast || self == .gif }
    var kind: CaptureKind { self == .gif ? .gif : self == .screencast ? .screencast : .screenshot }

    /// The one next to it, round and round.
    func next(_ step: Int) -> CaptureMode {
        let all = Self.allCases, i = all.firstIndex(of: self) ?? 0
        return all[(i + step + all.count) % all.count]
    }
}

/// What the bar shows: from choosing, through the countdown, to recording. One bar all the way.
@MainActor
final class BarModel: ObservableObject {
    enum Stage { case choosing, counting, recording, saving }
    /// A group of buttons, and the place it has in the bar.
    enum Part: Hashable { case tools, sources, kinds, take, record, counting, time, controls, stop, saving }
    enum Place: Hashable { case left, middle, right }

    @Published private(set) var isShown = false
    @Published private(set) var stage: Stage = .choosing
    @Published private(set) var mode: CaptureMode
    /// Recording with the pointer far away: only the time stays.
    @Published private(set) var isMini = false
    let tools = DrawModel()
    /// The sources of a video or GIF that is being set up.
    @Published var ready: ReadyModel?
    @Published var recording: RecordingModel?
    /// Seconds before a screenshot is taken, for this one only. W goes round.
    @Published private(set) var timer = 0

    var onMode: ((CaptureMode) -> Void)?
    /// The big button; Cancel of the countdown.
    var onGo: (() -> Void)?
    var onBack: (() -> Void)?
    /// The timer button, with its place on the screen.
    var onTimer: ((NSPoint) -> Void)?

    /// Where the groups are inside the panel (top left origin): what of the panel takes clicks, and what the pointer can be near to.
    var frames: [Place: CGRect] = [:]
    /// A small screen: only the kind that is picked has its name, else the bar does not fit.
    @Published private(set) var isNarrow = false
    /// The width of all groups together, when it changes.
    var onWidth: ((CGFloat) -> Void)?

    init(mode: CaptureMode) { self.mode = mode }

    var left: Part? {
        switch stage {
        case .choosing: return mode == .capture ? .tools : mode.isRecorded ? .sources : nil
        case .counting: return .counting
        case .recording: return .time
        case .saving: return .saving
        }
    }

    var middle: Part? { stage == .choosing ? .kinds : stage == .recording && !isMini ? .controls : nil }
    var right: Part? { stage == .choosing ? (mode.isRecorded ? .record : .take) : stage == .recording && !isMini ? .stop : nil }

    // Every change of width or place goes through here, so the whole bar moves along.

    func show(_ on: Bool) { change { isShown = on } }
    func set(stage s: Stage) { change { stage = s; isMini = false } }
    func set(mini on: Bool) { change { isMini = on } }
    func set(narrow on: Bool) { if on != isNarrow { change { isNarrow = on } } }
    func set(timer seconds: Int) { change { timer = seconds } }

    func pick(_ m: CaptureMode) {
        guard stage == .choosing, m != mode else { return }
        tools.showsColours = false
        onMode?(m) // first: it brings the sources the new group shows
        change { mode = m }
    }

    /// A published value is announced before it is set. On a busy Mac SwiftUI sometimes draws right in between, and then the bar
    /// would keep showing the old value: so it is told once more when everything is in place.
    func change(_ body: () -> Void) {
        withAnimation(Theme.spring(0.38, damping: 0.74)) {
            body()
            objectWillChange.send()
            ready?.objectWillChange.send()
            recording?.objectWillChange.send()
        }
    }
}

/// The panel of the bar: above the overlays, never with the keyboard, and only there where its groups are.
@MainActor
final class Bar {
    let model: BarModel
    let panel = GlassPanel(level: NSWindow.Level(rawValue: OverlayWindow.overlayLevel.rawValue + 1))
    /// Room for the widest bar with its shadows. The panel itself never changes size, the groups move inside it.
    static let size = CGSize(width: 1300, height: BarPlace.height + 2 * room)
    static let room = HUD.room

    /// What the bar belongs to: a selection in the view points of a screen (or the overlay on it).
    private var spot: (selection: CGRect, screen: NSRect, notch: CGFloat)?
    private var width: CGFloat = 400
    private var x = Spring(0), y = Spring(0)
    private lazy var ticker = Ticker { [weak self] dt in self?.move(dt) ?? false }
    private var watch: Timer?
    private var isOver = false
    /// Calls back about thirty times a second with the pointer, while the bar is there.
    var onPointer: ((NSPoint) -> Void)?

    init(mode: CaptureMode) {
        model = BarModel(mode: mode)
        let host = NSHostingView(rootView: BarView(model: model))
        host.frame = NSRect(origin: .zero, size: Self.size)
        host.sizingOptions = []
        panel.contentView = host
        // `ignoresMouseEvents` is never set: as long as nobody does, macOS gives clicks around the groups to what is under them.
        panel.setContentSize(Self.size)
        panel.setAccessibilityLabel("Capio")
        model.onWidth = { [weak self] w in
            guard let self, w > 0 else { return }
            width = w
            place()
        }
    }

    /// With this selection, or along with it.
    func show(at selection: CGRect, screen: NSRect, notch: CGFloat) {
        spot = (selection, screen, notch)
        model.set(narrow: screen.width < 1200)
        guard !model.isShown else { place(); return }
        model.show(true)
        place(from: 22)
        panel.orderFrontRegardless()
        guard watch == nil else { return }
        let t = Timer(timeInterval: 1.0 / 30, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.look() } }
        RunLoop.main.add(t, forMode: .common)
        watch = t
    }

    func hide() {
        guard model.isShown else { return }
        model.show(false)
        model.tools.showsColours = false
        watch?.invalidate()
        watch = nil
        isOver = false
        // The groups melt together first; a new selection can bring the bar back in the meantime. The bar itself may be gone by
        // then: its panel has to leave all the same, else it stays on the screen with nothing in it.
        DispatchQueue.main.asyncAfter(deadline: .now() + (Theme.isCalm ? 0 : 0.26)) { [model, panel] in
            if !model.isShown { panel.orderOut(nil) }
        }
    }

    // MARK: place

    /// `from`: starts this much lower instead of where it was.
    private func place(from lower: CGFloat? = nil) {
        guard let spot else { return }
        let f = BarPlace.frame(selection: spot.selection, width: width, in: CGRect(origin: .zero, size: spot.screen.size), top: spot.notch)
        let to = NSPoint(x: spot.screen.minX + f.midX - Self.size.width / 2, y: spot.screen.maxY - f.maxY - Self.room)
        if Theme.isCalm { x = Spring(to.x); y = Spring(to.y); put(); return }
        if let lower { x = Spring(to.x); y = Spring(to.y - lower); put() }
        x = x.going(to: to.x, response: 0.34, damping: 0.8)
        y = y.going(to: to.y, response: 0.36, damping: 0.72)
        if let view = panel.contentView { ticker.run(in: view) }
    }

    private func move(_ dt: CGFloat) -> Bool {
        x = x.stepped(dt)
        y = y.stepped(dt)
        put()
        return !(x.isAtRest && y.isAtRest)
    }

    private func put() { panel.setFrameOrigin(NSPoint(x: x.value, y: y.value)) }

    /// The groups in Cocoa screen coordinates.
    var pods: [NSRect] {
        model.frames.values.map { NSRect(x: panel.frame.minX + $0.minX, y: panel.frame.maxY - $0.maxY, width: $0.width, height: $0.height) }
    }

    /// Whether the pointer is on the bar, or less than `distance` away.
    func isNear(_ p: NSPoint, _ distance: CGFloat = 0) -> Bool {
        let all = pods
        guard let first = all.first else { return false }
        return distance == 0 ? all.contains { $0.contains(p) } : all.dropFirst().reduce(first) { $0.union($1) }.insetBy(dx: -distance, dy: -distance).contains(p)
    }

    private func look() {
        let p = NSEvent.mouseLocation
        let over = isNear(p)
        if over != isOver {
            isOver = over
            if over { NSCursor.arrow.set() }
        }
        onPointer?(p)
    }
}
