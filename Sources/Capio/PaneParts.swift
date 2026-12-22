import AppKit
import CapioCore
import SwiftUI

// What the overview and the clipboard list share: colours on clear glass, buttons, the sheet that grows out of what was
// pressed, the keys and clicks around it, and the icons of other apps.

/// Fills and lines on clear glass, light and dark.
enum PaneTint {
    /// Something that lies on the glass: a picked button, a field, a row.
    static let card = pair(NSColor(white: 1, alpha: 0.66), NSColor(white: 1, alpha: 0.1))
    static let fill = pair(NSColor(srgbRed: 0.08, green: 0.09, blue: 0.11, alpha: 0.07), NSColor(white: 1, alpha: 0.12))
    static let line = pair(NSColor(srgbRed: 0.08, green: 0.09, blue: 0.11, alpha: 0.12), NSColor(white: 1, alpha: 0.14))
    static let mute = pair(NSColor(srgbRed: 0x4C / 255, green: 0x56 / 255, blue: 0x60 / 255, alpha: 1), NSColor(srgbRed: 0xB4 / 255, green: 0xBE / 255, blue: 0xC7 / 255, alpha: 1))
    static let ok = pair(NSColor(srgbRed: 0x12 / 255, green: 0x73 / 255, blue: 0x39 / 255, alpha: 1), NSColor(srgbRed: 0x7B / 255, green: 0xE3 / 255, blue: 0x9D / 255, alpha: 1))

    private static func pair(_ light: NSColor, _ dark: NSColor) -> Color {
        Color(nsColor: NSColor(name: nil) { $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? dark : light })
    }
}

/// A button on clear glass without a look of its own: a patch under the pointer, and it gives a little when pressed.
struct PaneStyle: ButtonStyle {
    /// Picked: the patch behind it comes from the row it is in.
    var isOn = false

    func makeBody(configuration: Configuration) -> some View { PaneLabel(configuration: configuration, isOn: isOn) }

    private struct PaneLabel: View {
        let configuration: ButtonStyleConfiguration
        let isOn: Bool
        @State private var hover = false

        var body: some View {
            configuration.label
                .background(Capsule().fill(hover && !isOn ? PaneTint.fill : .clear))
                .contentShape(Capsule())
                .scaleEffect(configuration.isPressed ? 0.95 : 1)
                .onHover { hover = $0 }
                .animation(Theme.spring(0.2, damping: 0.6), value: configuration.isPressed)
                .animation(.easeOut(duration: 0.12), value: hover)
        }
    }
}

/// The tabs of a pane; a light patch slides to the picked one.
struct PaneTabs<ID: Hashable, Label: View>: View {
    let ids: [ID]
    let picked: ID
    var height: CGFloat = 40
    let pick: (ID) -> Void
    @ViewBuilder let label: (ID) -> Label

    var body: some View {
        PickRow(ids: ids, picked: picked, spacing: 0, patch: AnyShapeStyle(PaneTint.card.shadow(.drop(color: .black.opacity(0.12), radius: 5, y: 2)))) { id in
            Button { pick(id) } label: { label(id).padding(.horizontal, height * 0.38).frame(height: height) }
                .buttonStyle(PaneStyle(isOn: id == picked)).accessibilityAddTraits(id == picked ? .isSelected : [])
        }
    }
}

/// The field to search in, with the keyboard from the start.
struct PaneField: View {
    let prompt: String
    @Binding var text: String
    var size: CGFloat = 14
    var height: CGFloat = 38
    @FocusState private var isActive: Bool

    var body: some View {
        HStack(spacing: 9) {
            Image(systemName: "magnifyingglass").font(.system(size: size, weight: .medium)).foregroundStyle(PaneTint.mute)
            TextField(prompt, text: $text, prompt: Text(prompt).foregroundStyle(PaneTint.mute)).textFieldStyle(.plain).focused($isActive)
                .font(.system(size: size))
        }
        .padding(.horizontal, height * 0.38).frame(height: height)
        .background(Capsule().fill(PaneTint.card))
        .overlay(Capsule().strokeBorder(PaneTint.line, lineWidth: 0.5))
        .contentShape(Capsule())
        .onTapGesture { isActive = true }
        // A tick later: the field cannot take the keyboard before the panel has it.
        .onAppear { DispatchQueue.main.async { isActive = true } }
    }
}

/// A sheet of clear glass that grows out of `from` to `to` and goes back into it. The content keeps its own size, so nothing in it moves about.
struct GrowingPane<Content: View>: View {
    static var radius: CGFloat { 30 }

    /// In the panel, top left origin.
    let from: CGRect
    let to: CGRect
    let isOpen: Bool
    @ViewBuilder let content: () -> Content
    @State private var spot: CGRect
    @State private var height: CGFloat
    @State private var corner: CGFloat
    @State private var glass: Double
    @State private var ink: Double

    init(from: CGRect, to: CGRect, isOpen: Bool, @ViewBuilder content: @escaping () -> Content) {
        self.from = from; self.to = to; self.isOpen = isOpen; self.content = content
        let there = isOpen && Theme.isCalm
        _spot = State(initialValue: there ? to : from)
        _height = State(initialValue: there ? to.height : from.height)
        _corner = State(initialValue: there ? Self.radius : min(from.width, from.height) / 2)
        _glass = State(initialValue: there ? 1 : 0)
        _ink = State(initialValue: there ? 1 : 0)
    }

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.clear
            content()
                .frame(width: to.width, height: to.height)
                .scaleEffect(0.93 + 0.07 * ink, anchor: .top).blur(radius: (1 - ink) * 10).opacity(ink)
                .frame(width: max(spot.width, 1), height: max(height, 1), alignment: .top)
                .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
                .background { Color.clear.paneGlass(radius: corner) }
                .opacity(glass)
                .offset(x: spot.minX, y: spot.minY)
        }
        .onAppear { if isOpen { open() } }
        .onChange(of: isOpen) { _, now in if now { open() } else { close() } }
        .onChange(of: to) { _, _ in if isOpen { open() } }
    }

    private func open() {
        withAnimation(Theme.spring(0.42, damping: 0.8)) { spot = to; corner = Self.radius }
        withAnimation(Theme.spring(0.42, damping: 0.74)) { height = to.height }
        withAnimation(Theme.isCalm ? nil : .easeOut(duration: 0.08)) { glass = 1 }
        withAnimation(Theme.isCalm ? nil : .easeOut(duration: 0.24).delay(0.09)) { ink = 1 }
    }

    private func close() {
        withAnimation(Theme.spring(0.3, damping: 0.95)) { spot = from; height = from.height; corner = min(from.width, from.height) / 2 }
        withAnimation(Theme.isCalm ? nil : .easeOut(duration: 0.17)) { glass = 0; ink = 0 }
    }

    /// How long a closing pane is still seen.
    static var closing: TimeInterval { Theme.isCalm ? 0 : 0.27 }
}

extension GlassPanel {
    /// The keyboard back to the app in front at once, while the pane is still on its way out.
    func letGo() {
        ignoresMouseEvents = true
        takesKeys = false
        guard isKeyWindow else { return }
        // Only a key window that leaves gives the keyboard back, and this one is still to be seen (off and on again, it
        // flashes). An empty one takes over and leaves.
        let empty = GlassPanel(level: level, takesKeys: true)
        empty.animationBehavior = .none
        empty.ignoresMouseEvents = true
        empty.setFrame(CGRect(x: frame.midX, y: frame.midY, width: 1, height: 1), display: false)
        empty.makeKeyAndOrderFront(nil)
        empty.orderOut(nil)
    }
}

/// Listens while a pane is open: its keys, and everything that means the user went somewhere else.
@MainActor
final class PaneWatch {
    private var monitors: [Any] = []
    private var observer: NSObjectProtocol?

    /// `pane` is what counts as inside, in Cocoa's screen coordinates: the panel is larger, for the shadow.
    /// `onKey` answers whether the key is dealt with.
    init(_ panel: NSPanel, pane: @escaping () -> CGRect, onKey: @escaping (NSEvent) -> Bool, onScroll: ((NSEvent) -> Void)? = nil, onOutside: @escaping () -> Void) {
        let keys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak panel] event in
            guard let panel, event.window === panel else { return event }
            // While a word is being composed (Japanese, Chinese, accents) Return, Esc and the arrows belong to that.
            if (panel.firstResponder as? NSTextView)?.hasMarkedText() == true { return event }
            return MainActor.assumeIsolated { onKey(event) } ? nil : event
        }
        let buttons: NSEvent.EventTypeMask = [.leftMouseDown, .rightMouseDown, .otherMouseDown]
        let near = NSEvent.addLocalMonitorForEvents(matching: buttons) { [weak panel] event in
            guard let panel, event.window === panel else { return event }
            guard MainActor.assumeIsolated({ !pane().contains(panel.convertPoint(toScreen: event.locationInWindow)) }) else { return event }
            MainActor.assumeIsolated { onOutside() }
            return nil
        }
        let far = NSEvent.addGlobalMonitorForEvents(matching: buttons) { _ in MainActor.assumeIsolated { onOutside() } }
        let wheel = onScroll.flatMap { scroll in
            NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak panel] event in
                guard let panel, event.window === panel else { return event }
                MainActor.assumeIsolated { scroll(event) }
                return nil
            }
        }
        monitors = [keys, near, far, wheel].compactMap { $0 }
        observer = NotificationCenter.default.addObserver(forName: NSWindow.didResignKeyNotification, object: panel, queue: .main) { _ in
            MainActor.assumeIsolated { onOutside() }
        }
    }

    func stop() {
        monitors.forEach(NSEvent.removeMonitor)
        monitors = []
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
    }
}

/// The icons of the apps things came from, by bundle identifier or, for what was kept before 1.0, by name.
@MainActor
enum AppIcons {
    private static var known: [String: NSImage?] = [:]

    static func icon(name: String?, id: String?) -> NSImage? {
        guard let key = id ?? name, !key.isEmpty else { return nil }
        if name == "Capio" { return Theme.appIcon }
        if let hit = known[key] { return hit }
        let icon = path(name: name, id: id).map { NSWorkspace.shared.icon(forFile: $0) }
        known[key] = icon
        return icon
    }

    private static func path(name: String?, id: String?) -> String? {
        if let id, let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: id) { return url.path }
        // A name is what another app calls itself: only as the name of a file, never as a way to somewhere else.
        guard let name, !name.isEmpty, !name.contains("/") else { return nil }
        if let app = NSWorkspace.shared.runningApplications.first(where: { $0.localizedName == name }), let url = app.bundleURL { return url.path }
        return ["/Applications", "/System/Applications", "/System/Applications/Utilities"].map { "\($0)/\(name).app" }
            .first { FileManager.default.fileExists(atPath: $0) }
    }
}

/// An app as a small icon; `symbol` on a tile when it is not known.
struct AppBadge: View {
    let name: String?
    let id: String?
    var symbol = "camera"
    var size: CGFloat = 20

    var body: some View {
        if let icon = AppIcons.icon(name: name, id: id) {
            // An app icon has empty room around it.
            Image(nsImage: icon).resizable().frame(width: size * 1.16, height: size * 1.16).frame(width: size, height: size)
        } else {
            Image(systemName: symbol).font(.system(size: size * 0.52, weight: .medium)).foregroundStyle(PaneTint.mute)
                .frame(width: size, height: size)
                .background(RoundedRectangle(cornerRadius: size * 0.3, style: .continuous).fill(PaneTint.fill))
        }
    }
}
