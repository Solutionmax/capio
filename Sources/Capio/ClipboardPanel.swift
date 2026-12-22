import AppKit
import CapioCore
import SwiftUI

/// What the clipboard list shows and what its keys do. Filled by `ClipboardKeeper`, or with examples for a snapshot.
@MainActor
final class ClipPanelModel: ObservableObject {
    /// The selection stays with its item when that moves (pinned, or something new is copied), and on a row when it is removed.
    @Published var items: [ClipItem] {
        didSet {
            let was = picked?.id
            relist()
            selection = shown.firstIndex { $0.id == was } ?? min(selection, max(shown.count - 1, 0))
        }
    }
    @Published var query = "" { didSet { if query != oldValue { relist(); selection = 0 } } }
    @Published var filter = ClipFilter.all { didSet { if filter != oldValue { relist(); selection = 0 } } }
    @Published var selection = 0
    @Published fileprivate(set) var isOpen = false
    /// The rows under the chosen tab and the search words: worked out when one of those changes, not at every redraw.
    @Published private(set) var shown: [Row] = []
    let days: Int
    /// Return pastes; false when Settings says it only copies.
    let pastes: Bool
    var picture: (ClipItem) -> NSImage? = { _ in nil }
    /// The same picture, large enough for the preview.
    var preview: (ClipItem) async -> NSImage? = { _ in nil }
    /// All of a text; the list has the start of a long one.
    var text: (ClipItem) -> String = { $0.text }
    var onPick: (ClipItem, _ plain: Bool) -> Void = { _, _ in }
    var onPin: (ClipItem) -> Void = { _ in }
    var onDelete: (ClipItem) -> Void = { _ in }
    var onClose: () -> Void = {}

    /// An item with what its row says, worked out once.
    struct Row: Identifiable, Equatable {
        let item: ClipItem
        let look: ClipLook
        let title: String
        let place: String
        var id: UUID { item.id }

        init(_ item: ClipItem, now: Date) {
            self.item = item
            look = item.look
            title = item.headline
            place = item.place(now: now)
        }
    }

    private var rows: [UUID: Row] = [:]
    /// Where the pointer was: a row that comes under a pointer that does not move is not chosen by it.
    private var pointer = NSEvent.mouseLocation

    init(items: [ClipItem], days: Int, pastes: Bool = true) {
        self.items = items
        self.days = days
        self.pastes = pastes
        relist()
    }

    private func relist() {
        let now = Date()
        shown = ClipRules.filter(items, filter, query: query).map { item in
            if let known = rows[item.id], known.item == item { return known }
            let row = Row(item, now: now)
            rows[item.id] = row
            return row
        }
    }

    var picked: Row? { shown.indices.contains(selection) ? shown[selection] : nil }

    /// The pointer is on a row.
    func point(at i: Int) {
        let now = NSEvent.mouseLocation
        guard now != pointer else { return }
        pointer = now
        selection = i
    }

    /// The number on a row and the key that takes it: the first nine, and only while nothing is typed in the search.
    func digit(_ i: Int) -> Int? { query.isEmpty && i < 9 ? i + 1 : nil }

    var emptyText: String {
        let q = query.trimmingCharacters(in: .whitespaces)
        return q.isEmpty ? "Nothing here yet" : "Nothing you copied contains “\(q)”"
    }

    /// Keys of the list; false for everything else, which then types into the search field.
    func handle(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection([.command, .shift, .option, .control]), chars = event.charactersIgnoringModifiers ?? ""
        switch event.keyCode {
        case 53: if query.isEmpty { onClose() } else { query = "" }
        case 125: selection = min(selection + 1, max(shown.count - 1, 0))
        case 126: selection = max(selection - 1, 0)
        case 36, 76: if let picked { onPick(picked.item, mods.contains(.shift)) }
        case 51 where mods == .command: if let picked, !event.isARepeat { onDelete(picked.item) }
        default:
            if mods == .command, chars == "p" { if let picked { onPin(picked.item) }; return true }
            // 1 to 9: that row at once. With ⌘ also while something is typed.
            guard let n = Int(chars), (1...9).contains(n), mods == .command || (mods.isEmpty && query.isEmpty) else { return false }
            if shown.indices.contains(n - 1) { onPick(shown[n - 1].item, false) }
        }
        return true
    }
}

/// The list in the middle of the screen. It takes the keyboard without making Capio the active app, so the app the user
/// was typing in stays in front and gets the paste.
@MainActor
final class ClipboardPanel {
    let model: ClipPanelModel
    let window = GlassPanel(level: .popUpMenu, takesKeys: true)
    /// The pane in Cocoa's screen coordinates; the window is larger, for the shadow.
    private(set) var pane: CGRect = .zero
    private var watch: PaneWatch?

    init(model: ClipPanelModel) { self.model = model }

    /// On the screen with the pointer.
    func show(on screen: NSScreen? = nil) {
        guard let screen = screen ?? NSScreen.screens.first(where: { $0.frame.contains(NSEvent.mouseLocation) }) ?? NSScreen.main else { return }
        pane = ClipRules.frame(in: screen.visibleFrame)
        let to = CGRect(origin: CGPoint(x: HUD.paneRoom, y: HUD.paneRoom), size: pane.size)
        // Out of the middle, a small pill first.
        let from = CGRect(x: to.midX - 80, y: to.midY - 25, width: 160, height: 50)
        model.isOpen = true
        window.setAccessibilityLabel("Clipboard history")
        window.appearance = Theme.paneAppearance
        window.contentView = NSHostingView(rootView: ClipPane(model: model, from: from, to: to))
        window.setFrame(pane.insetBy(dx: -HUD.paneRoom, dy: -HUD.paneRoom), display: false)
        window.makeKeyAndOrderFront(nil)
        watch = PaneWatch(window, pane: { [weak self] in self?.pane ?? .zero }, onKey: { [weak self] in self?.model.handle($0) ?? false },
                          onOutside: { [weak self] in self?.model.onClose() })
    }

    func close() {
        watch?.stop()
        watch = nil
        model.isOpen = false
        window.letGo()
        DispatchQueue.main.asyncAfter(deadline: .now() + ClipPane.closing) { [window] in window.orderOut(nil) }
    }
}
