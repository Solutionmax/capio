import AppKit
import CapioCore
import SwiftUI

/// What came out of Text: the words, the code, or both.
struct GrabbedText {
    var lines: [TextLine] = []
    var code: ReadCode?
    /// The code as it was on the screen.
    var picture: CGImage?

    /// A small code next to words goes along with them; a code that fills most of it is what you wanted.
    init(_ lines: [TextLine], _ codes: [ReadCode], in area: CGRect) {
        code = codes.max { $0.box.width * $0.box.height < $1.box.width * $1.box.height }
        if let code, code.box.width * code.box.height > area.width * area.height * 0.5 || (code.link == nil && lines.isEmpty) { return }
        self.lines = lines
        if !lines.isEmpty, code?.link == nil { code = nil }
    }

    var isEmpty: Bool { lines.isEmpty && code == nil }
    /// Nothing but an address: the card shows that instead of words to edit.
    var isLink: Bool { lines.isEmpty && code?.link != nil }
    var text: String { lines.isEmpty ? code?.text ?? "" : ReadText.joined(lines, keepLines: true) }
}

/// The white card with copied text, at the top right where the card with a picture comes too. On the clipboard at once, never
/// in the history. It only has the keyboard while you change the words.
@MainActor
final class TextCard: ObservableObject {
    static let shared = TextCard()

    @Published private(set) var isShown = false
    @Published private(set) var grabbed = GrabbedText([], [], in: .zero)
    /// What is on the card and on the clipboard.
    @Published private(set) var text = ""
    @Published private(set) var keepsLines = Prefs.keepLines
    @Published private(set) var isTyping = false
    /// How much of the words is there: they come in line by line. 0 to 1.
    @Published private(set) var arrived: CGFloat = 1
    var isOver = false

    /// The words with their lines, also while they are shown as one.
    private var full = ""
    /// What was copied last.
    private var copied = ""
    private var panel: GlassPanel?
    private var left = 0.0
    private var clock: Timer?
    private var watch: Any?
    static let stays = 9.0

    // MARK: coming and going

    /// `place`: where it was taken, in Cocoa screen coordinates. `scale`: the pixels in a point of `image`, the picture of `place`.
    func show(_ grabbed: GrabbedText, image: CGImage?, area: CGRect, place: NSRect, scale: CGFloat) {
        Toast.shared.hide()
        self.grabbed = grabbed
        full = grabbed.text
        keepsLines = Prefs.keepLines
        text = keepsLines || grabbed.lines.isEmpty ? full : ReadText.oneLine(full)
        isTyping = false
        copied = text
        Clipboard.copyText(text)
        left = Self.stays
        let p = panel ?? makePanel()
        panel = p
        let mid = NSPoint(x: place.midX, y: place.midY)
        guard let screen = NSScreen.screens.first(where: { $0.frame.contains(mid) }) ?? NSScreen.main else { return }
        fit(on: screen)
        run()
        isShown = false
        p.orderFrontRegardless()
        MenuBarIcon.current?.captured()
        DispatchQueue.main.async { [self] in change { isShown = true } }
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [.announcement: "Copied, \(ReadText.count(text))"])
        arrived = 1
        guard !Theme.isCalm, let image else { return }
        arrived = 0
        let pieces = TextFlight.pieces(grabbed, image: image, area: area, place: place, scale: scale)
        TextFlight.launch(pieces, to: card, isWrapped: !keepsLines, on: screen) { [weak self] in self?.arrived = $0 }
    }

    func hide() {
        guard isShown, let panel else { return }
        endTyping()
        TextFlight.cancel()
        change { isShown = false }
        clock?.invalidate()
        clock = nil
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in if self?.isShown == false { panel.orderOut(nil) } }
    }

    /// The card itself in Cocoa screen coordinates.
    var card: NSRect {
        guard let f = panel?.frame else { return .zero }
        let h = TextCardView.height(of: self)
        return NSRect(x: f.minX + ToastView.inset.leading, y: f.maxY - ToastView.inset.top - h, width: CardView.width, height: h)
    }

    private func fit(on screen: NSScreen) {
        let size = NSHostingView(rootView: TextCardView(model: self)).fittingSize
        panel?.setFrame(ToastPlacement.frame(size: size, screen: screen.frame, visible: screen.visibleFrame, safeTop: screen.safeAreaInsets.top,
                                             menuBar: NSApp.mainMenu?.menuBarHeight ?? 0, trailing: ToastView.inset.trailing), display: true)
    }

    private func change(_ body: () -> Void) {
        withAnimation(Theme.spring(0.4, damping: 0.74) ?? .linear(duration: 0.15)) {
            body()
            objectWillChange.send()
        }
    }

    private func run() {
        guard clock == nil else { return }
        let step = 0.1
        let t = Timer(timeInterval: step, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.isOver, !self.isTyping else { return }
                self.left -= step
                if self.left <= 0 { self.hide() }
            }
        }
        RunLoop.main.add(t, forMode: .common)
        clock = t
    }

    private func makePanel() -> GlassPanel {
        let p = GlassPanel(level: .statusBar)
        let host = FirstClickView(rootView: TextCardView(model: self))
        host.sizingOptions = [.intrinsicContentSize]
        p.contentView = host
        p.setAccessibilityLabel("Copied text")
        return p
    }

    // MARK: the words

    /// Lines, or one line: on the clipboard at once, and remembered.
    func keep(lines: Bool) {
        guard lines != keepsLines else { return }
        endTyping()
        Prefs.defaults.set(lines, forKey: Prefs.Key.keepLines)
        change { keepsLines = lines }
        put(lines ? full : ReadText.oneLine(full))
        left = max(left, Self.stays / 2)
    }

    /// The keyboard for as long as something is changed in the words.
    func beginTyping() {
        guard !isTyping, let panel else { return }
        isTyping = true
        panel.takesKeys = true
        panel.makeKey()
        // A click in another window ends it too.
        watch = NotificationCenter.default.addObserver(forName: NSWindow.didResignKeyNotification, object: panel, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.endTyping() }
        }
    }

    func typed(_ next: String) {
        full = next
        text = next
    }

    /// What was changed is copied when you leave it.
    func endTyping() {
        guard isTyping, let panel else { return }
        isTyping = false
        if let watch { NotificationCenter.default.removeObserver(watch) }
        watch = nil
        panel.makeFirstResponder(nil)
        panel.takesKeys = false
        if panel.isKeyWindow { // off and on again: macOS gives the keyboard to the app in front
            panel.orderOut(nil)
            if isShown { panel.orderFrontRegardless() }
        }
        left = Self.stays
        put(text)
        Toast.shared.typingEnded()
    }

    /// The newest version on the clipboard, and not the one before it in the list as well.
    private func put(_ next: String) {
        text = next
        guard next != copied, !next.isEmpty else { return }
        ClipboardKeeper.shared.forget(copied)
        copied = next
        Clipboard.copyText(next)
        if let screen = panel?.screen { fit(on: screen) }
    }

    /// Off the card, off the clipboard and out of the list.
    func delete() {
        endTyping()
        ClipboardKeeper.shared.forget(copied)
        Clipboard.clearOwn()
        hide()
    }

    func open() {
        guard let link = grabbed.code?.link else { return }
        NSWorkspace.shared.open(link)
        hide()
    }
}

extension ClipboardKeeper {
    /// Text that Capio copied and that is not wanted any more. One that was pinned stays.
    func forget(_ text: String) {
        let digest = ClipRules.digest(Data(text.utf8))
        if let item = items.first(where: { $0.kind == .text && $0.digest == digest && !$0.pinned }) { remove(item) }
    }
}
