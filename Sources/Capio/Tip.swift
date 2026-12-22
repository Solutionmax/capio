import AppKit
import CapioCore
import SwiftUI

extension View {
    /// What a button does, above it when the pointer rests there. For the glass panels: the tooltips of macOS do not come up in
    /// a see through panel that never has the keyboard.
    func tip(_ text: String, isLabel: Bool = false) -> some View { modifier(Tipped(text: text, isLabel: isLabel)) }
}

private struct Tipped: ViewModifier {
    let text: String
    /// Already read out as the name of the button.
    let isLabel: Bool
    @State private var spot = ScreenSpot()

    func body(content: Content) -> some View {
        content.background(spot.view).accessibilityHint(isLabel ? "" : text)
            .onHover { on in if on { Tip.shared.wait(text, at: spot) } else { Tip.shared.hide(spot) } }
            .onDisappear { Tip.shared.hide(spot) }
    }
}

/// The one tip there is.
@MainActor
final class Tip {
    static let shared = Tip()
    private let panel = GlassPanel(level: .popUpMenu)
    private var spot: ScreenSpot?
    private var pending: DispatchWorkItem?
    private var presses: Any?
    private var hiddenAt = Date.distantPast
    private static let room: CGFloat = 24, gap: CGFloat = 8

    private init() { panel.ignoresMouseEvents = true }

    /// After a moment; at once when there was one a moment ago, on the button next to it.
    fileprivate func wait(_ text: String, at next: ScreenSpot) {
        pending?.cancel()
        guard !text.isEmpty else { return }
        let isNext = panel.isVisible || Date().timeIntervalSince(hiddenAt) < 0.4
        let work = DispatchWorkItem { MainActor.assumeIsolated { Tip.shared.show(text, at: next) } }
        pending = work
        spot = next
        DispatchQueue.main.asyncAfter(deadline: .now() + (isNext ? 0.05 : 0.65), execute: work)
    }

    fileprivate func hide(_ old: ScreenSpot) {
        guard old === spot else { return }
        spot = nil
        pending?.cancel()
        pending = nil
        if let presses { NSEvent.removeMonitor(presses) }
        presses = nil
        guard panel.isVisible else { return }
        hiddenAt = Date()
        panel.orderOut(nil)
    }

    private func show(_ text: String, at spot: ScreenSpot) {
        guard self.spot === spot, spot.window?.isVisible == true else { return }
        let host = NSHostingView(rootView: TipView(text: text).padding(Self.room))
        panel.contentView = host
        let size = host.fittingSize, r = spot.rect, screen = (spot.window?.screen ?? NSScreen.main)?.frame ?? .zero
        let x = min(max(r.midX - size.width / 2, screen.minX + 8 - Self.room), screen.maxX - size.width - 8 + Self.room)
        let above = r.maxY + Self.gap - Self.room, isAbove = above + size.height - Self.room < screen.maxY
        panel.setFrame(NSRect(x: x, y: isAbove ? above : r.minY - Self.gap - size.height + Self.room, width: size.width, height: size.height), display: true)
        panel.orderFrontRegardless()
        guard presses == nil else { return }
        presses = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .keyDown]) { e in
            MainActor.assumeIsolated { Tip.shared.hide(spot) }
            return e
        }
    }
}

private struct TipView: View {
    let text: String

    var body: some View {
        Text(text).font(.system(size: 12.5, weight: .medium)).multilineTextAlignment(.leading)
            .frame(maxWidth: 280).fixedSize(horizontal: true, vertical: true)
            .padding(.horizontal, 11).padding(.vertical, 6)
            .hudGlass(radius: 10)
    }
}
