import AppKit
import CapioCore
import SwiftUI

/// What the clipboard list shows and what its keys do. Filled by `ClipboardKeeper`, or with examples for a snapshot.
@MainActor
final class ClipPanelModel: ObservableObject {
    /// After a row is removed the selection stays on a row.
    @Published var items: [ClipItem] {
        didSet {
            relist()
            selection = min(selection, max(shown.count - 1, 0))
        }
    }
    @Published var query = "" { didSet { if query != oldValue { relist(); selection = 0 } } }
    @Published var filter = ClipFilter.all { didSet { if filter != oldValue { relist(); selection = 0 } } }
    @Published var selection = 0
    /// The rows under the chosen tab and the search words: worked out when one of those changes, not at every redraw.
    @Published private(set) var shown: [ClipItem] = []
    private var titles: [UUID: String] = [:]
    let days: Int
    var picture: (ClipItem) -> NSImage? = { _ in nil }
    var onPick: (ClipItem, _ plain: Bool) -> Void = { _, _ in }
    var onPin: (ClipItem) -> Void = { _ in }
    var onDelete: (ClipItem) -> Void = { _ in }
    var onClose: () -> Void = {}

    init(items: [ClipItem], days: Int) {
        self.items = items
        self.days = days
        relist()
    }

    private func relist() { shown = ClipRules.filter(items, filter, query: query) }

    /// A row's text on one line, worked out once per item.
    func title(_ item: ClipItem) -> String {
        if let known = titles[item.id] { return known }
        let title = item.title
        titles[item.id] = title
        return title
    }

    /// Keys of the list; false for everything else, which then types into the search field.
    func handle(_ event: NSEvent) -> Bool {
        let list = shown
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        switch event.keyCode {
        case 53: onClose()
        case 125: selection = min(selection + 1, max(list.count - 1, 0))
        case 126: selection = max(selection - 1, 0)
        case 36, 76:
            if list.indices.contains(selection) { onPick(list[selection], mods.contains(.shift)) }
        default:
            // ⌘1 to ⌘9: that row at once.
            guard mods.contains(.command), let n = Int(event.charactersIgnoringModifiers ?? ""), (1...9).contains(n) else { return false }
            if list.indices.contains(n - 1) { onPick(list[n - 1], false) }
        }
        return true
    }
}

/// The list at the mouse. It takes the keyboard without making Capio the active app, so the app the user was typing in
/// stays in front and gets the paste.
final class ClipboardPanel: NSPanel, NSWindowDelegate {
    static let size = CGSize(width: 356, height: 456)
    let model: ClipPanelModel
    private var keys: Any?

    init(model: ClipPanelModel) {
        self.model = model
        super.init(contentRect: CGRect(origin: .zero, size: Self.size), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        level = .popUpMenu
        isReleasedWhenClosed = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        contentView = NSHostingView(rootView: ClipPanelView(model: model))
        delegate = self
    }

    override var canBecomeKey: Bool { true }

    func show(at mouse: NSPoint) {
        let screen = NSScreen.screens.first { $0.frame.contains(mouse) } ?? NSScreen.main
        setFrameOrigin(ClipRules.origin(mouse: mouse, size: Self.size, visible: screen?.visibleFrame ?? CGRect(origin: .zero, size: Self.size)))
        keys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, event.window === self else { return event }
            // While a word is being composed (Japanese, Chinese, accents) Return, Esc and the arrows belong to that.
            if (self.firstResponder as? NSTextView)?.hasMarkedText() == true { return event }
            return self.model.handle(event) ? nil : event
        }
        makeKeyAndOrderFront(nil)
    }

    override func close() {
        if let keys { NSEvent.removeMonitor(keys) }
        keys = nil
        super.close()
    }

    /// A click anywhere else closes the list.
    func windowDidResignKey(_ notification: Notification) { model.onClose() }
}

struct ClipPanelView: View {
    @ObservedObject var model: ClipPanelModel
    @FocusState private var searching: Bool

    var body: some View {
        let shown = model.shown
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Search the clipboard", text: $model.query).textFieldStyle(.plain).focused($searching)
            }
            .font(.system(size: 13))
            .padding(.horizontal, 9).frame(height: 30)
            .background(RoundedRectangle(cornerRadius: 8).fill(Color.primary.opacity(0.07)))
            .padding([.horizontal, .top], 10)
            Picker("Show", selection: $model.filter) {
                ForEach(ClipFilter.allCases, id: \.self) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented).labelsHidden().padding(10)
            if shown.isEmpty {
                Text(model.items.isEmpty ? "Nothing yet. Copy something and it shows up here." : "Nothing found.")
                    .font(.system(size: 12.5)).foregroundStyle(.secondary).multilineTextAlignment(.center)
                    .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(spacing: 2) {
                            ForEach(Array(shown.enumerated()), id: \.element.id) { i, item in
                                ClipRow(item: item, number: i < 9 ? i + 1 : nil, selected: i == model.selection, model: model).id(item.id)
                            }
                        }
                        .padding(.horizontal, 6).padding(.bottom, 6)
                    }
                    .onChange(of: model.selection) { _, i in
                        if shown.indices.contains(i) { proxy.scrollTo(shown[i].id) }
                    }
                }
            }
            Divider()
            HStack {
                Text(ClipRules.footer(count: model.items.count, days: model.days))
                Spacer()
                Text("↩ paste · ⇧↩ plain text")
            }
            .font(.system(size: 11, design: .monospaced)).foregroundStyle(.secondary)
            .padding(.horizontal, 12).frame(height: 30)
        }
        .frame(width: ClipboardPanel.size.width, height: ClipboardPanel.size.height)
        .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(Color(nsColor: .windowBackgroundColor)))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color.primary.opacity(0.14)))
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .tint(Theme.accentColor)
        // A tick later: the field cannot take the keyboard before the panel has it.
        .onAppear { DispatchQueue.main.async { searching = true } }
    }
}

/// One copy in the list: its number, two lines of the text or the picture, and where and when it was copied.
private struct ClipRow: View {
    let item: ClipItem
    let number: Int?
    let selected: Bool
    let model: ClipPanelModel
    @State private var hover = false

    var body: some View {
        HStack(alignment: .top, spacing: 9) {
            Text(number.map(String.init) ?? "")
                .font(.system(size: 11, weight: .semibold, design: .rounded))
                .foregroundStyle(selected ? Color.white : Color.secondary)
                .frame(width: 20, height: 20)
                .background(RoundedRectangle(cornerRadius: 5).fill(selected ? Theme.accentColor : Color.primary.opacity(0.07)))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(model.title(item)).font(.system(size: 13)).lineLimit(2)
                    .foregroundStyle(item.isLink ? Theme.accentColor : Color.primary)
                Text(item.detail()).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 4)
            if let picture = model.picture(item) {
                Image(nsImage: picture).resizable().aspectRatio(contentMode: .fill).frame(width: 58, height: 36)
                    .clipShape(RoundedRectangle(cornerRadius: 5))
                    .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(Color.primary.opacity(0.15)))
            }
            if selected || hover {
                rowButton(item.pinned ? "pin.slash" : "pin", help: item.pinned ? "Unpin" : "Pin: stays on top and is never cleaned up") { model.onPin(item) }
                rowButton("trash", help: "Remove from the list") { model.onDelete(item) }
            } else if item.pinned {
                Image(systemName: "pin.fill").font(.system(size: 10)).foregroundStyle(.secondary).frame(height: 20)
            }
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 8).fill(selected ? Theme.accentColor.opacity(0.10) : hover ? Color.primary.opacity(0.05) : Color.clear))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(selected ? Theme.accentColor : Color.clear, lineWidth: 1.5))
        .contentShape(Rectangle())
        .onTapGesture { model.onPick(item, false) }
        .onHover { hover = $0 }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
    }

    private func rowButton(_ symbol: String, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: 11, weight: .medium)).frame(width: 22, height: 20)
                .background(RoundedRectangle(cornerRadius: 5).fill(Color(nsColor: .controlBackgroundColor)))
                .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(Color.primary.opacity(0.15)))
        }
        .buttonStyle(.plain).help(help).accessibilityLabel(help)
    }
}
