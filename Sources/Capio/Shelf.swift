import AppKit
import CapioCore
import SwiftUI

/// The overview: a sheet of clear glass that comes out of the menu bar icon with everything that was captured.
@MainActor
final class Shelf {
    /// Around the pane, from the edges of the screen and from the menu bar.
    static let side: CGFloat = 10, gap: CGFloat = 8, height: CGFloat = 344
    /// Where the pictures start in the pane.
    static let row: CGFloat = 92

    let model: ShelfModel
    /// Told when it opens and closes, for the menu bar icon.
    var onOpen: (Bool) -> Void = { _ in }
    private var panel: GlassPanel?
    private var watch: PaneWatch?
    /// The pane in Cocoa's screen coordinates.
    private var pane: CGRect = .zero
    private var closedAt = Date.distantPast

    init(library: Library, actions: ShelfActions) {
        model = ShelfModel(library: library, actions: actions)
        model.onClose = { [weak self] in self?.close() }
        model.onLook = { [weak self] in self?.look($0) }
    }

    /// The picture leaves its card for the middle of the screen, and comes back to it.
    private func look(_ r: CaptureRecord) {
        let home = LookHome(place: { [weak self] in self?.picture(of: r) },
                            copyPlace: { [weak self] size in self?.newPlace(size) },
                            trim: model.actions.trim,
                            delete: { [weak self] in self?.model.delete($0) },
                            onClose: { [weak self] in self?.resume() })
        // First, so the click that leads to the large view does not close the overview.
        model.away = r.id
        if !Look.open(r, library: model.library, home: home, on: panel?.screen) { model.away = nil }
    }

    /// Where the card of a new screenshot of this size will be: the first one, when the row shows new screenshots at all.
    private func newPlace(_ pixels: CGSize) -> CGRect? {
        guard model.showsNewest else { return nil }
        let r = CaptureRecord(fileName: "", kind: .screenshot, createdAt: Date(), bytes: 0, pixelWidth: Int(pixels.width), pixelHeight: Int(pixels.height))
        return CGRect(x: pane.minX + ShelfPlan.start, y: pane.maxY - Self.row - ShelfPlan.face, width: ShelfPlan.width(of: r), height: ShelfPlan.face)
    }

    var isOpen: Bool { model.isOpen }
    var window: NSWindow? { panel }

    /// `icon` in Cocoa's screen coordinates: where the sheet comes from and goes back to.
    func toggle(from icon: CGRect, on screen: NSScreen, held: TimeInterval? = nil) {
        if isOpen { return close() }
        if Date().timeIntervalSince(closedAt) > held ?? Self.heldNow() { open(from: icon, on: screen) }
    }

    /// A click on the icon while it is open closes it on the way down, as any click next to it does; however long the button
    /// is held, letting go must not open it again.
    private static func heldNow() -> TimeInterval {
        NSApp.currentEvent?.type == .leftMouseUp ? CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: .leftMouseDown) : 0
    }

    func open(from icon: CGRect, on screen: NSScreen) {
        panel?.orderOut(nil)
        let area = screen.frame
        // The menu bar can be hidden: the icon knows how high it is.
        let bar = max(area.maxY - screen.visibleFrame.maxY, min(area.maxY - icon.minY, 60))
        let to = CGRect(x: Self.side, y: bar + Self.gap, width: area.width - 2 * Self.side, height: Self.height)
        let from = CGRect(x: icon.minX - area.minX, y: area.maxY - icon.maxY, width: icon.width, height: icon.height)
        pane = CGRect(x: area.minX + to.minX, y: area.maxY - to.maxY, width: to.width, height: to.height)
        model.span = to.width
        model.open()

        let panel = GlassPanel(level: .statusBar, takesKeys: true)
        panel.setAccessibilityLabel("Captures")
        panel.appearance = Theme.paneAppearance
        panel.contentView = NSHostingView(rootView: ShelfPane(model: model, from: from, to: to).ignoresSafeArea())
        let h = to.maxY + HUD.paneRoom
        panel.setFrame(CGRect(x: area.minX, y: area.maxY - h, width: area.width, height: h), display: false)
        // Without it the app in front keeps the focus: the panel only takes the keyboard, and gives it back when it goes.
        panel.makeKeyAndOrderFront(nil)
        self.panel = panel
        watch = PaneWatch(panel, pane: { [weak self] in self?.pane ?? .zero }, onKey: { [weak self] in self?.model.handle($0) ?? false },
                          onScroll: { [weak self] in self?.model.scroll($0) }, onOutside: { [weak self] in self?.clickedOutside() })
        onOpen(true)
    }

    private func clickedOutside() {
        // The large view lies over it and takes the keyboard; it brings the overview back when it closes.
        if model.away == nil { close() }
    }

    func close() {
        guard isOpen, let panel else { return }
        watch?.stop()
        watch = nil
        closedAt = Date()
        model.close()
        onOpen(false)
        panel.letGo()
        DispatchQueue.main.asyncAfter(deadline: .now() + ShelfPane.closing) { [weak self] in
            panel.orderOut(nil)
            guard let self, self.panel === panel, !self.isOpen else { return }
            self.panel = nil
            self.model.reset()
        }
    }

    /// Has the keyboard again, after the large view.
    private func resume() {
        model.away = nil
        panel?.makeKey()
    }

    /// Where the picture of a capture is on the screen, in Cocoa coordinates; nil when it has no card in sight.
    func picture(of r: CaptureRecord) -> CGRect? {
        guard isOpen, let card = model.plan.cards.first(where: { $0.id == r.id }) else { return nil }
        let x = pane.minX + card.x - model.offset
        guard x < pane.maxX - 20, x + card.width > pane.minX + 20 else { return nil }
        return CGRect(x: x, y: pane.maxY - Self.row - ShelfPlan.face, width: card.width, height: ShelfPlan.face)
    }
}
