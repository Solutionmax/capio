import AppKit
import CapioCore
import SwiftUI

/// Text, lines and surfaces on clear glass, light and dark. The smoked glass has `HUD`.
enum Clear {
    static let text = pair(RGBA(hex: 0x14181D), RGBA(hex: 0xF5F8FA))
    static let mute = pair(RGBA(hex: 0x56606A), RGBA(hex: 0xB4BEC7))
    static let line = pair(RGBA(hex: 0x14181D).with(alpha: 0.10), RGBA(hex: 0xFFFFFF).with(alpha: 0.13))
    /// Behind a control.
    static let fill = pair(RGBA(hex: 0x14181D).with(alpha: 0.07), RGBA(hex: 0xFFFFFF).with(alpha: 0.12))
    /// A sheet on the glass, and its lighter edge.
    static let card = pair(RGBA(hex: 0xFFFFFF).with(alpha: 0.66), RGBA(hex: 0xFFFFFF).with(alpha: 0.08))
    static let edge = pair(RGBA(hex: 0xFFFFFF).with(alpha: 0.75), RGBA(hex: 0xFFFFFF).with(alpha: 0.22))
    /// What is picked in a row of choices, on `fill`.
    static let patch = pair(RGBA(hex: 0xFFFFFF).with(alpha: 0.92), RGBA(hex: 0xFFFFFF).with(alpha: 0.2))
    static let ok = pair(RGBA(hex: 0x127339), RGBA(hex: 0x7BE39D))
    static let warn = pair(RGBA(hex: 0xB3261E), RGBA(hex: 0xFF9A90))

    static func pair(_ light: RGBA, _ dark: RGBA) -> Color {
        Color(nsColor: NSColor(name: nil) { $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? Theme.ns(dark) : Theme.ns(light) })
    }
}

/// An ordinary window (Mission Control, the Dock, behind other windows) made of clear glass. It grows out of the menu bar
/// icon and goes back into it, and its height follows what is in it. Settings and the update are one.
final class ClearWindow: NSWindow {
    /// Where the menu bar icon is; the app delegate knows.
    static var icon: () -> NSRect? = { nil }

    private let model: ClearModel
    private let hasLights: Bool
    private var place = SpringRect(.zero)
    private lazy var ticker = Ticker { [weak self] dt in self?.move(dt) ?? false }
    /// Keeps the shadow with the edge of the glass while that gets another height.
    private lazy var shadow = Ticker { [weak self] dt in
        self?.invalidateShadow()
        self?.shadowTime -= dt
        return self.map { $0.shadowTime > 0 } ?? false
    }
    private var shadowTime: CGFloat = 0
    private var isMoving = false
    private var isLeaving = false
    /// Where the user left it.
    private var home: NSRect?
    /// Told when it can be seen and when it can not: closed, in the Dock, or all of it behind something else.
    var onSeen: ((Bool) -> Void)?
    /// Asked before it closes, whichever way: false when there is something to ask first.
    var mayClose: () -> Bool = { true }

    /// `size` is the largest it gets. `lights`: with the three buttons of macOS; without them the content has a button that closes it.
    init<Content: View>(title: String, size: CGSize, radius: CGFloat, lights: Bool, content: Content) {
        model = ClearModel(size: size, radius: radius)
        hasLights = lights
        super.init(contentRect: NSRect(origin: .zero, size: size), styleMask: [.titled, .closable, .miniaturizable, .fullSizeContentView], backing: .buffered, defer: false)
        self.title = title
        titleVisibility = .hidden
        titlebarAppearsTransparent = true
        titlebarSeparatorStyle = .none
        isOpaque = false
        backgroundColor = .clear
        isMovableByWindowBackground = true
        isReleasedWhenClosed = false
        animationBehavior = .none
        if lights {
            // An empty toolbar makes the title bar taller, so the buttons sit where the glass is round enough for them.
            toolbar = NSToolbar(identifier: "net.solutionmax.capio.clear")
            toolbarStyle = .unified
        }
        for b in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] { standardWindowButton(b)?.isHidden = !lights }
        let host = NSHostingView(rootView: ClearRoot(model: model, content: content))
        host.safeAreaRegions = []
        host.sizingOptions = []
        contentView = host
        setContentSize(size)
        appearance = Theme.paneAppearance
        NotificationCenter.default.addObserver(self, selector: #selector(seen), name: NSWindow.didChangeOcclusionStateNotification, object: self)
    }

    @objc private func seen() { onSeen?(isVisible && occlusionState.contains(.visible)) }

    override func constrainFrameRect(_ r: NSRect, to screen: NSScreen?) -> NSRect { r }

    // MARK: open and close

    /// In front, where it was left; the first time about in the middle.
    func open() {
        appearance = Theme.paneAppearance
        NSApp.activate()
        if isMiniaturized { deminiaturize(nil) }
        guard !isVisible || isLeaving else { toFront(); return }
        let to = target()
        if isLeaving {
            isLeaving = false
            place = place.going(to: to, radius: model.full, response: 0.36, damping: 0.82)
        } else {
            place = SpringRect(start(to), radius: 20).going(to: to, radius: model.full, response: 0.4, damping: 0.8)
        }
        guard !Theme.isCalm else { arrive(to); return }
        isMoving = true
        alphaValue = 0
        lights(shown: false, slowly: false)
        put()
        toFront()
        model.set(isIn: true)
        fade(to: 1, seconds: 0.12)
        run()
    }

    private func arrive(_ to: NSRect) {
        place = SpringRect(to, radius: model.full)
        put()
        alphaValue = 1
        lights(shown: true, slowly: false)
        model.set(isIn: true)
        toFront()
    }

    /// macOS does not always let an app without a Dock icon come to the front.
    private func toFront() {
        makeKeyAndOrderFront(nil)
        orderFrontRegardless()
    }

    /// Back to where it came from. The delegate hears of it when it is gone.
    override func close() {
        guard mayClose() else { return }
        guard isVisible, !isMiniaturized, !Theme.isCalm else { leave(); return }
        guard !isLeaving else { return }
        isLeaving = true
        home = isMoving ? place.target : frame
        begin()
        place = place.going(to: start(place.target), radius: 20, response: 0.3, damping: 0.95)
        lights(shown: false, slowly: false)
        model.set(isIn: false)
        run()
        fade(to: 0, seconds: 0.18) { [weak self] in if self?.isLeaving == true { self?.leave() } }
    }

    private func leave() {
        isLeaving = false
        ticker.stop()
        isMoving = false
        onSeen?(false)
        super.close()
    }

    /// How high the glass is. The window itself is always as high as the glass can get, what is under the glass is clear and lets
    /// clicks through (see `put`).
    var glassHeight: CGFloat { model.height }

    /// Another height; the top stays where it is.
    func grow(to height: CGFloat) {
        let old = model.height
        model.set(height: height, moves: isVisible && !isLeaving)
        guard isVisible, abs(model.height - old) > 0.5 else { return }
        shadowTime = Theme.isCalm ? 0 : 0.8
        if let contentView { shadow.run(in: contentView) }
        // Not into the Dock, unless it was there already.
        guard let room = screen?.visibleFrame, !isMoving, frame.maxY - old >= room.minY, frame.maxY - model.height < room.minY else { return }
        let up = min(room.minY + 8 - (frame.maxY - model.height), room.maxY - frame.maxY)
        begin()
        place = place.going(to: frame.offsetBy(dx: 0, dy: max(up, 0)), radius: model.full, response: 0.34, damping: 0.86)
        run()
    }

    // MARK: moving

    private func target() -> NSRect {
        let icon = Self.icon()
        let screen = NSScreen.screens.first { s in icon.map { s.frame.intersects($0) } ?? false } ?? NSScreen.main
        let room = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        model.fit(room.height - 20)
        let size = NSSize(width: model.width, height: model.limit)
        if let home, NSScreen.screens.contains(where: { $0.visibleFrame.intersects(home.insetBy(dx: 60, dy: 60)) }) {
            return NSRect(x: home.minX, y: home.maxY - size.height, width: size.width, height: size.height)
        }
        let top = max(10, (room.height - size.height) / 2 - 18)
        return NSRect(x: (room.midX - size.width / 2).rounded(), y: (room.maxY - top - size.height).rounded(), width: size.width, height: size.height)
    }

    /// Small, under the menu bar icon.
    private func start(_ to: NSRect) -> NSRect {
        guard let icon = Self.icon() else { return to.insetBy(dx: to.width * 0.1, dy: to.height * 0.1).offsetBy(dx: 0, dy: to.height * 0.08) }
        let size = NSSize(width: 260, height: 260 * to.height / to.width)
        return NSRect(x: icon.midX - size.width / 2, y: icon.minY - 6 - size.height, width: size.width, height: size.height)
    }

    /// From where it is now, also when the user dragged it meanwhile.
    private func begin() { if !isMoving { place = SpringRect(frame, radius: model.full) } }

    private func run() {
        isMoving = true
        if let contentView { ticker.run(in: contentView) }
    }

    private func move(_ dt: CGFloat) -> Bool {
        place = place.stepped(dt)
        // Exactly there: a scale of almost 1 puts text fields half a point off.
        if place.isAtRest { place = SpringRect(place.target, radius: place.radius.target) }
        put()
        if !isLeaving, abs(place.rect.width - model.width) < model.width * 0.1 { lights(shown: true, slowly: true) }
        isMoving = !place.isAtRest
        return isMoving
    }

    /// The window only moves and the glass in it gets smaller: what is in a window that changes its size arrives a frame too early.
    private func put() {
        let r = place.rect
        model.set(radius: place.corner, scale: r.width / model.width)
        setFrame(NSRect(x: r.midX - model.width / 2, y: r.maxY - model.limit, width: model.width, height: model.limit), display: true)
        invalidateShadow() // it follows the edge of the glass, but only when it is told to
    }

    private func fade(to alpha: CGFloat, seconds: Double, then: (() -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup({ $0.duration = seconds; animator().alphaValue = alpha }, completionHandler: { MainActor.assumeIsolated { then?() } })
    }

    private var lightsOn: Bool?

    private func lights(shown: Bool, slowly: Bool) {
        guard hasLights, lightsOn != shown else { return }
        lightsOn = shown
        for b in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
            guard let v = standardWindowButton(b) else { continue }
            if slowly { v.animator().alphaValue = shown ? 1 : 0 } else { v.alphaValue = shown ? 1 : 0 }
        }
    }

    // MARK: keys

    /// An app without a menu bar has no ⌘W and ⌘M of its own.
    override func performKeyEquivalent(with e: NSEvent) -> Bool {
        if e.modifierFlags.intersection([.command, .shift, .option, .control]) == .command {
            switch e.charactersIgnoringModifiers {
            case "w": performClose(nil); return true
            case "m" where hasLights: miniaturize(nil); return true
            default: break
            }
        }
        return super.performKeyEquivalent(with: e)
    }

    override func cancelOperation(_ sender: Any?) { close() }

    override func performClose(_ sender: Any?) { close() }
}

@MainActor
private final class ClearModel: ObservableObject {
    let width: CGFloat, tallest: CGFloat
    /// The corner when it has its full size.
    let full: CGFloat
    /// As high as the content asks for, and what the screen has room for.
    private var wanted: CGFloat
    private(set) var limit: CGFloat
    @Published private(set) var height: CGFloat
    @Published private(set) var radius: CGFloat
    @Published private(set) var scale: CGFloat = 1
    /// Without movement it is just there.
    @Published private(set) var isIn = Theme.isCalm

    init(size: CGSize, radius: CGFloat) {
        width = size.width
        tallest = size.height
        (wanted, limit, height) = (size.height, size.height, size.height)
        full = radius
        self.radius = radius
    }

    func fit(_ room: CGFloat) {
        limit = min(tallest, max(room, 320))
        height = min(wanted, limit)
    }

    func set(height h: CGFloat, moves: Bool) {
        wanted = h
        let next = min(h, limit)
        guard abs(next - height) > 0.5 else { return }
        withAnimation(moves ? Theme.spring(0.34, damping: 0.86) : nil) { height = next }
        objectWillChange.send() // see BarModel.change
    }

    func set(radius r: CGFloat, scale k: CGFloat) {
        if abs(r - radius) > 0.1 { radius = r }
        if abs(k - scale) > 0.0005 || k == 1 && scale != 1 { scale = k }
    }

    func set(isIn on: Bool) {
        withAnimation(Theme.isCalm ? nil : .easeOut(duration: on ? 0.22 : 0.1).delay(on ? 0.06 : 0)) { isIn = on }
        objectWillChange.send() // see BarModel.change
    }
}

/// The content at its own width, smaller while the window is on its way.
private struct ClearRoot<Content: View>: View {
    @ObservedObject var model: ClearModel
    let content: Content

    var body: some View {
        content.foregroundStyle(Clear.text)
            .frame(width: model.width, height: model.height, alignment: .top)
            .opacity(model.isIn ? 1 : 0)
            .scaleEffect(model.scale, anchor: .topLeading)
            .frame(width: model.width * model.scale, height: model.height * model.scale, alignment: .topLeading)
            .paneGlass(radius: model.radius)
            // The shadow is the one of the window.
            .clipShape(RoundedRectangle(cornerRadius: model.radius, style: .continuous))
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .defaultAppStorage(Prefs.defaults)
    }
}
