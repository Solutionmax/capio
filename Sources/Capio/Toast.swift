import AppKit
import CapioCore
import SwiftUI

/// What comes up at the top right: the card with the picture just taken, or a small notice when there is only something to say.
/// One at a time, and never with the keyboard: what you type stays with the app in front.
@MainActor
final class Toast: ObservableObject {
    static let shared = Toast()

    enum Phase: Equatable {
        case uploading(CaptureKind, Double)
        case link(String)
        case saved(String, String)
        /// A trimmed video whose link still serves the old one: offers Delete link.
        case trimmedLink(String, String)
        case info(String, String)
        case working(String, String)
        case updated(String)
        case error(String, String)
    }

    /// What the buttons of the card do.
    struct Actions {
        var link: (CaptureRecord) -> Void = { _ in }
        var edit: (CaptureRecord) -> Void = { _ in }
        /// With the place of the picture on the screen (Cocoa): the pinned one comes from there.
        var pin: (CaptureRecord, CGRect) -> Void = { _, _ in }
        var delete: (CaptureRecord) -> Void = { _ in }
        var deleteLink: (CaptureRecord) -> Void = { _ in }
        var reveal: (CaptureRecord) -> Void = { _ in }
        /// This picture and the one of the same area before it, in one.
        var pair: (CaptureRecord) -> Void = { _ in }
    }

    var actions = Actions()
    @Published private(set) var phase: Phase = .info("", "")
    @Published private(set) var thumbnail: NSImage?
    @Published private(set) var record: CaptureRecord?
    /// In view. Going off runs the way out first.
    @Published private(set) var isShown = false
    /// The picture arrived from where it was taken. Until then its place on the card is empty.
    @Published private(set) var isLanded = true
    var hovering = false
    /// The picture is being dragged into another app.
    var dragging = false

    private var panel: GlassPanel?
    /// Seconds to go before it leaves; nil stays. Stands still while the pointer is on it.
    private var left: Double?
    private var clock: Timer?
    /// What has to be said once the card of a newer capture is gone.
    private var later: (() -> Void)?
    /// Words are being changed on the card with text, which stands in the same place: this comes when that is done.
    private var isWaiting = false

    static let cardStays = 7.0, linkStays = 4.2

    /// Where the panel is now and how much room its content asks for (snapshot run only).
    var panelFrame: CGRect? { panel?.frame }
    var panelFit: CGSize? { panel?.contentView?.fittingSize }

    /// A picture with buttons, or only words.
    var isCard: Bool {
        guard record != nil else { return false }
        switch phase {
        case .uploading, .link, .saved, .trimmedLink: return true
        default: return false
        }
    }

    // MARK: what to show

    func showUploading(kind: CaptureKind, thumbnail: NSImage?, record: CaptureRecord) {
        present(.uploading(kind, 0.02), record: record, thumbnail: thumbnail, stays: nil)
    }

    func progress(_ p: Double, record id: UUID) {
        guard record?.id == id, case .uploading(let kind, _) = phase else { return }
        phase = .uploading(kind, min(max(p, 0.02), 1))
    }

    func showLink(_ link: String, record: CaptureRecord) {
        guard self.record?.id == record.id else { return }
        present(.link(link), record: record, thumbnail: thumbnail, stays: max(left ?? 0, Self.linkStays))
    }

    func showSaved(title: String, detail: String, thumbnail: NSImage?, record: CaptureRecord) {
        guard Prefs.showCard else { Flight.cancel(); return }
        present(.saved(title, detail), record: record, thumbnail: thumbnail, stays: Self.cardStays)
    }

    /// After trimming a video that has a link. Stays a little longer: there is something to decide.
    func showTrimmedWithLink(title: String, detail: String, thumbnail: NSImage?, record: CaptureRecord) {
        present(.trimmedLink(title, detail), record: record, thumbnail: thumbnail, stays: 10)
    }

    func showInfo(_ title: String, detail: String) { notice(.info(title, detail), stays: 5) }

    /// After an update put Capio back: the new version, and a way to the release notes.
    func showUpdated(version: String) { notice(.updated(version), stays: 10) }

    func showWorking(_ title: String, detail: String = "This takes a moment for long recordings.") { notice(.working(title, detail), stays: nil) }

    func showError(_ title: String, detail: String) { notice(.error(title, detail), stays: 10) }

    /// Something went wrong with a capture that is no longer on the card: the newer one keeps its place, this comes after it.
    func showError(_ title: String, detail: String, about id: UUID) {
        guard isShown, isCard, record?.id != id else { showError(title, detail: detail); return }
        later = { [weak self] in self?.showError(title, detail: detail) }
    }

    private func notice(_ next: Phase, stays: Double?) {
        Flight.cancel() // there is no card to land on
        present(next, record: nil, thumbnail: nil, stays: stays)
    }

    /// Snapshot mode: set what is shown without putting it on screen.
    func demo(_ next: Phase, thumbnail: NSImage?, record: CaptureRecord? = nil) {
        phase = next
        self.thumbnail = thumbnail
        self.record = record
        isLanded = true
        isShown = true
    }

    /// Whether the card still belongs to this capture (a newer capture takes it over).
    func isShowing(_ id: UUID) -> Bool { record?.id == id }

    // MARK: coming and going

    private func present(_ next: Phase, record new: CaptureRecord?, thumbnail picture: NSImage?, stays: Double?) {
        let isSame = isShown && new != nil && new?.id == record?.id
        phase = next
        record = new
        thumbnail = picture
        left = stays
        isWaiting = TextCard.shared.isTyping
        guard !isWaiting else { Flight.cancel(); return }
        TextCard.shared.hide()
        let p = panel ?? makePanel()
        panel = p
        guard let screen = NSScreen.screens.first(where: { $0.frame.contains(NSEvent.mouseLocation) }) ?? NSScreen.main else { return }
        // The view on screen only takes the new text in on the next pass, so its size is still that of the old text:
        // a longer message would get the old, lower panel and lose its top under the menu bar. Measure a fresh one.
        let size = NSHostingView(rootView: ToastView(model: self)).fittingSize
        let frame = ToastPlacement.frame(size: size, screen: screen.frame, visible: screen.visibleFrame,
                                         safeTop: screen.safeAreaInsets.top, menuBar: NSApp.mainMenu?.menuBarHeight ?? 0, trailing: ToastView.inset.trailing)
        p.setFrame(frame, display: true)
        run()
        guard !isSame else { return }
        // A new one pushes the old one away and comes in from the start.
        hovering = false
        dragging = false
        isShown = false
        isLanded = !(new != nil && Flight.land(on: pictureRect(in: frame)) { [weak self] in self?.landed(new?.id) })
        if isLanded, new != nil { MenuBarIcon.current?.captured() }
        p.alphaValue = 1
        p.orderFrontRegardless()
        DispatchQueue.main.async { [weak self] in self?.change { self?.isShown = true } }
    }

    /// The words are done, so there is room for what had to wait.
    func typingEnded() {
        guard isWaiting else { return }
        present(phase, record: record, thumbnail: thumbnail, stays: left)
    }

    private func landed(_ id: UUID?) {
        guard record?.id == id else { return }
        isLanded = true
        MenuBarIcon.current?.captured()
    }

    func hide() {
        isWaiting = false
        left = nil
        hovering = false
        dragging = false
        guard isShown, let panel else { return }
        change { isShown = false }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in
            guard let self, !isShown else { return }
            panel.orderOut(nil)
            clock?.invalidate()
            clock = nil
            let next = later
            later = nil
            next?()
        }
    }

    /// Told twice, before and after: on a busy Mac SwiftUI sometimes draws in between and would keep the old value.
    private func change(_ body: () -> Void) {
        withAnimation(Theme.spring(0.4, damping: 0.74) ?? .linear(duration: 0.15)) {
            body()
            objectWillChange.send()
        }
    }

    private func run() {
        guard clock == nil else { return }
        let step = 0.1
        let t = Timer(timeInterval: step, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.tick(step) } }
        RunLoop.main.add(t, forMode: .common)
        clock = t
    }

    private func tick(_ dt: Double) {
        guard let now = left, !hovering, !dragging, isLanded else { return }
        left = now - dt
        if now - dt <= 0 { hide() }
    }

    /// The picture on the card, in Cocoa screen coordinates.
    private func pictureRect(in frame: CGRect) -> CGRect {
        let size = CardView.size(of: thumbnail?.size ?? .zero)
        return CGRect(x: frame.minX + ToastView.inset.leading, y: frame.maxY - ToastPlacement.cardInset - size.height, width: size.width, height: size.height)
    }

    var pictureRect: CGRect { pictureRect(in: panel?.frame ?? .zero) }

    private func makePanel() -> GlassPanel {
        let p = GlassPanel(level: .statusBar)
        let host = FirstClickView(rootView: ToastView(model: self))
        host.sizingOptions = [.intrinsicContentSize]
        p.contentView = host
        p.setAccessibilityLabel("Capio")
        return p
    }
}

/// Buttons answer to the first click, also when another app is in front.
final class FirstClickView<V: View>: NSHostingView<V> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}
