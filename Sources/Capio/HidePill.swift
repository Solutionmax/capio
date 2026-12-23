import AppKit
import CapioCore
import SwiftUI

/// "6 private details, Hide" at the top right corner of a picture; when they are hidden it says how many, with a menu of
/// what. In a panel of its own above the picture, over the selection and over the large view.
@MainActor
final class HidePill {
    private let model: HideModel
    private let panel: GlassPanel
    private let state = HidePillState()
    /// The picture and its tag with the size, in the points of `screen` (top left origin).
    private var spot: (area: CGRect, tag: CGRect, screen: NSRect)?
    private var clicks: Any?
    /// Shown, or about to be.
    private var isWanted = false
    static let height: CGFloat = 34
    private static let menuRoom: CGFloat = 350

    /// `hide`: the button and X.
    init(_ model: HideModel, level: NSWindow.Level, hide: @escaping () -> Void) {
        self.model = model
        panel = GlassPanel(level: level)
        panel.allowsToolTipsWhenApplicationIsInactive = true
        panel.setAccessibilityLabel("Private details")
        let host = FirstClickView(rootView: HidePillView(model: model, state: state, hide: hide))
        host.sizingOptions = []
        panel.contentView = host
        panel.setContentSize(NSSize(width: 320 + 2 * HUD.room, height: Self.height + Self.menuRoom + 2 * HUD.room))
        state.onWidth = { [weak self] in self?.put() }
        // A click anywhere else puts the menu away.
        clicks = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self] e in
            MainActor.assumeIsolated { if let self, e.window !== self.panel { self.model.showsMenu = false } }
            return e
        }
    }

    /// Next to this picture, or along with it. `glides`: the picture goes to another place by itself, the pill goes along.
    func show(at area: CGRect, tag: CGRect, screen: NSRect, glides: Bool = false) {
        spot = (area, tag, screen)
        put(glides: glides && isWanted && !Theme.isCalm)
        guard !isWanted else { return }
        isWanted = true
        panel.orderFrontRegardless()
        DispatchQueue.main.async { [weak self] in if let self, isWanted { state.isShown = true } }
    }

    func hide() {
        guard isWanted else { return }
        isWanted = false
        state.isShown = false
        model.showsMenu = false
        DispatchQueue.main.asyncAfter(deadline: .now() + (Theme.isCalm ? 0 : 0.2)) { [self] in if !isWanted { panel.orderOut(nil) } }
    }

    /// For good.
    func close() {
        if let clicks { NSEvent.removeMonitor(clicks) }
        clicks = nil
        hide()
    }

    private func put(glides: Bool = false) {
        guard let spot, state.width > 0 else { return }
        let bounds = CGRect(origin: .zero, size: spot.screen.size)
        let at = BarPlace.pill(size: CGSize(width: state.width, height: Self.height), selection: spot.area, tag: spot.tag, in: bounds)
        // The menu hangs under it, or stands on it when there is no room below.
        let isUp = at.y + Self.height + Self.menuRoom > bounds.maxY - 10
        if state.isUp != isUp { state.isUp = isUp }
        let right = spot.screen.minX + at.x + state.width + HUD.room, size = panel.frame.size
        let y = isUp ? spot.screen.maxY - at.y - Self.height - HUD.room : spot.screen.maxY - at.y + HUD.room - size.height
        let to = NSPoint(x: right - size.width, y: y)
        guard glides else { panel.setFrameOrigin(to); return }
        NSAnimationContext.runAnimationGroup { c in
            c.duration = 0.28
            c.timingFunction = CAMediaTimingFunction(controlPoints: 0.2, 0.8, 0.2, 1)
            panel.animator().setFrame(NSRect(origin: to, size: size), display: false)
        }
    }

    /// Where the pill is, in Cocoa screen coordinates (scenes).
    var frame: NSRect {
        let f = panel.frame.insetBy(dx: HUD.room, dy: HUD.room)
        return NSRect(x: f.maxX - state.width, y: state.isUp ? f.minY : f.maxY - Self.height, width: state.width, height: Self.height)
    }
}

@MainActor
private final class HidePillState: ObservableObject {
    @Published var isShown = false
    @Published var isUp = false
    var width: CGFloat = 0
    var onWidth: (() -> Void)?
}

private struct HidePillView: View {
    @ObservedObject var model: HideModel
    @ObservedObject var state: HidePillState
    let hide: () -> Void

    var body: some View {
        let isUp = state.isUp
        VStack(alignment: .trailing, spacing: 8) {
            if isUp { menu(isUp) }
            pill
            if !isUp { menu(isUp) }
        }
        .padding(HUD.room)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: isUp ? .bottomTrailing : .topTrailing)
        .environment(\.colorScheme, .dark)
    }

    private var pill: some View {
        HStack(spacing: 8) {
            Group {
                if model.isOn {
                    Image(systemName: "checkmark").font(.system(size: 12, weight: .heavy)).foregroundStyle(HUD.ok)
                } else {
                    Image(systemName: "eye.slash").font(.system(size: 13, weight: .medium))
                }
            }
            .frame(width: 18).transition(.scale(scale: 0.5).combined(with: .opacity))
            Text(text).font(.system(size: 13, weight: .semibold)).monospacedDigit().contentTransition(.numericText())
            if model.isOn { more } else { button }
        }
        .lineLimit(1).fixedSize()
        .padding(.leading, 11).padding(.trailing, 4)
        .frame(height: HidePill.height)
        .onGeometryChange(for: CGFloat.self, of: \.size.width) { state.width = $0; state.onWidth?() }
        .hudGlass(radius: HidePill.height / 2)
        .scaleEffect(state.isShown ? 1 : 0.9).offset(y: state.isShown ? 0 : 10).opacity(state.isShown ? 1 : 0)
        .animation(Theme.spring(0.24, damping: 0.92), value: state.isShown)
        .animation(Theme.spring(0.34, damping: 0.8), value: model.isOn)
        .animation(Theme.spring(0.34, damping: 0.8), value: text)
        .accessibilityElement(children: .contain).accessibilityLabel(text)
    }

    private var text: String {
        if model.isOn { return "\(model.covered.count) hidden" }
        return "\(model.found.count) private \(model.found.count == 1 ? "detail" : "details")"
    }

    private var button: some View {
        Button(action: hide) {
            HStack(spacing: 6) {
                Text("Hide")
                Text("X").font(.system(size: 12, weight: .medium)).opacity(0.75)
            }
            .font(.system(size: 13, weight: .semibold)).foregroundStyle(.white)
            .padding(.horizontal, 11).frame(height: 26)
            .background(Capsule().fill(Theme.goFill))
            .overlay(Capsule().strokeBorder(.white.opacity(0.3), lineWidth: 0.5))
            .contentShape(Capsule())
        }
        .buttonStyle(PressStyle())
        .onHover { model.isAiming = $0 }
        .tip("Covers them in the picture, for good").accessibilityLabel("Hide")
        .padding(.leading, 3)
    }

    private var more: some View {
        Button { model.showsMenu.toggle() } label: {
            Image(systemName: "chevron.down").font(.system(size: 10.5, weight: .bold)).rotationEffect(.degrees(model.showsMenu ? 180 : 0))
                .frame(width: 28, height: 26)
        }
        .buttonStyle(GlassStyle()).tip("What is hidden  X", isLabel: true).accessibilityLabel("What is hidden")
        .padding(.leading, -4)
    }

    private func menu(_ isUp: Bool) -> some View {
        let isOpen = model.showsMenu
        return VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(model.kinds.enumerated()), id: \.element.kind) { i, row in HideRow(kind: row.kind, count: row.count, key: i + 1, isOn: isOn(row.kind)) }
            Rectangle().fill(HUD.line).frame(height: 0.5).padding(.horizontal, 11).padding(.top, 6)
            Text("Click a cover to open it. Capio can miss one, so look before you share.")
                .font(.system(size: 12.5)).foregroundStyle(HUD.mute).lineSpacing(2).fixedSize(horizontal: false, vertical: true)
                .padding(EdgeInsets(top: 10, leading: 11, bottom: 10, trailing: 11))
        }
        .padding(EdgeInsets(top: 8, leading: 8, bottom: 4, trailing: 8))
        .frame(width: 266)
        .hudGlass(radius: 22)
        .scaleEffect(isOpen ? 1 : 0.6, anchor: isUp ? .bottomTrailing : .topTrailing).opacity(isOpen ? 1 : 0)
        .animation(isOpen ? Theme.spring(0.32, damping: 0.74) : Theme.isCalm ? nil : .easeOut(duration: 0.14), value: isOpen)
        .allowsHitTesting(isOpen).accessibilityHidden(!isOpen)
        .accessibilityElement(children: .contain).accessibilityLabel("What is hidden")
    }

    private func isOn(_ kind: PrivateKind) -> Binding<Bool> { Binding(get: { !model.skipped.contains(kind) }, set: { model.set(kind, on: $0) }) }
}

private struct HideRow: View {
    let kind: PrivateKind
    let count: Int
    /// The digit that switches it while the menu is open.
    let key: Int
    @Binding var isOn: Bool

    var body: some View {
        HStack(spacing: 10) {
            Text(kind.title).font(.system(size: 14, weight: .medium))
            Spacer()
            Text("\(count)").font(.rounded(13)).foregroundStyle(HUD.mute)
            Toggle(kind.title, isOn: $isOn).toggleStyle(GlassSwitch()).tip("\(isOn ? "Show" : "Hide") them  \(key)")
        }
        .padding(.leading, 11).padding(.trailing, 6).frame(height: 40)
    }
}
