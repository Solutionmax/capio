import AppKit
import CapioCore
import SwiftUI

/// What is shown while a page is put together.
@MainActor
final class PageModel: ObservableObject {
    /// So far, at `PageStitcher.previewWidth`.
    @Published private(set) var picture: CGImage?
    /// The part it is at, of how many when the app with the page tells how long it is.
    @Published private(set) var part = 1
    var total: Int?
    @Published var isShown = false
    /// The user scrolls, Capio looks along.
    @Published var isByHand = false
    /// Said instead of the part it is at.
    @Published var note: String?
    var onStop: () -> Void = {}
    var onCancel: () -> Void = {}

    func show(_ picture: CGImage?, part: Int) {
        withAnimation(Theme.spring(0.42, damping: 0.82)) {
            self.picture = picture
            self.part = part
            objectWillChange.send() // see BarModel.change
        }
    }

    func set(shown on: Bool) {
        withAnimation(Theme.spring(0.38, damping: 0.74)) {
            isShown = on
            objectWillChange.send()
        }
    }

    var title: String {
        if let note { return note }
        if isByHand { return "Scroll down, Capio puts it together" }
        return "Part \(part)" + (total.map { part <= $0 ? " of \($0)" : "" } ?? "")
    }
}

/// The three panels of a full page: the shade round the area, the picture that grows next to it, and the buttons.
@MainActor
final class PagePanels {
    private let screen: NSScreen
    private let area: CGRect
    private let model: PageModel
    private let shade: PageShade
    private let strip = GlassPanel(level: .statusBar)
    private let pods = GlassPanel(level: NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1), takesKeys: true)
    private var keys: Any?
    private var anywhere: CountdownKeys?
    static let room = HUD.room

    var windows: [NSWindow] { [shade, strip, pods] }

    init(screen: NSScreen, area: CGRect, model: PageModel) {
        self.screen = screen
        self.area = area
        self.model = model
        shade = PageShade(screen: screen.frame, area: area)
        let size = Self.stripSize(area: area, screen: screen.frame.size), room = Self.room
        let x = min(area.maxX + 20, screen.frame.width - size.width - 16), y = max(area.minY, 40)
        strip.ignoresMouseEvents = true
        strip.contentView = NSHostingView(rootView: PageStrip(model: model, room: size).padding(room))
        strip.setFrame(NSRect(x: screen.frame.minX + x - room, y: screen.frame.maxY - y - size.height - room, width: size.width + 2 * room, height: size.height + 2 * room), display: false)
        let host = FirstClickView(rootView: PagePods(model: model))
        host.sizingOptions = []
        pods.contentView = host
        pods.setAccessibilityLabel("Capio full page")
        let wide = CGSize(width: 900, height: BarPlace.height + 2 * room)
        let bar = BarPlace.frame(selection: area, width: 460, in: CGRect(origin: .zero, size: screen.frame.size), top: screen.safeAreaInsets.top)
        pods.setFrame(NSRect(x: screen.frame.minX + bar.midX - wide.width / 2, y: screen.frame.maxY - bar.maxY - room, width: wide.width, height: wide.height), display: false)
    }

    /// The most room the growing picture gets.
    private static func stripSize(area: CGRect, screen: CGSize) -> CGSize {
        CGSize(width: min(150, max(60, area.width * 0.4)), height: min(max(area.height, 260), screen.height - max(area.minY, 40) - 24))
    }

    func show() {
        shade.show()
        strip.orderFrontRegardless()
        pods.orderFrontRegardless()
        pods.makeKey() // Esc and Return; the app with the page stays in front
        // Also after a click in the page, which takes the keyboard back.
        anywhere = CountdownKeys(onReturn: { [weak self] in self?.model.onStop() }, onEscape: { [weak self] in self?.model.onCancel() })
        keys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] e in
            let isTaken = MainActor.assumeIsolated {
                guard let self, self.pods.isKeyWindow else { return false }
                switch e.keyCode {
                case 53: self.model.onCancel()
                case 36, 76: self.model.onStop()
                default: return false
                }
                return true
            }
            return isTaken ? nil : e
        }
        DispatchQueue.main.async { [model] in model.set(shown: true) }
    }

    /// The light that goes over a new part.
    func sweep() { shade.sweep() }

    /// Where the picture is on the screen now (Cocoa).
    var stripRect: CGRect {
        let f = strip.frame.insetBy(dx: Self.room, dy: Self.room), s = PageStrip.size(model, in: f.size)
        return CGRect(x: f.minX, y: f.maxY - s.height, width: s.width, height: s.height)
    }

    func hide() {
        if let keys { NSEvent.removeMonitor(keys) }
        keys = nil
        anywhere?.release()
        anywhere = nil
        pods.takesKeys = false
        strip.orderOut(nil) // the picture itself flies on from here
        model.set(shown: false)
        shade.hide()
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [pods] in pods.orderOut(nil) }
    }
}

/// The picture so far, with its white edge. Longer than there is room for: it gets narrower.
struct PageStrip: View {
    @ObservedObject var model: PageModel
    let room: CGSize

    static func size(_ model: PageModel, in room: CGSize) -> CGSize {
        guard let p = model.picture, p.width > 0 else { return CGSize(width: room.width, height: 2) }
        let shape = CGFloat(p.height) / CGFloat(p.width), w = min(room.width, max(room.height / shape, 34))
        return CGSize(width: w, height: min(w * shape, room.height))
    }

    var body: some View {
        let size = Self.size(model, in: room)
        ZStack(alignment: .topLeading) {
            if let p = model.picture {
                // The frame grows over the new picture, which is there at once: it does not fade in through the old one.
                Color.white.frame(width: size.width, height: size.height)
                    // What does not fit goes off at the top: the newest part stays in view.
                    .overlay(alignment: size.height < room.height ? .top : .bottom) {
                        Image(decorative: p, scale: 1).resizable().interpolation(.high).contentTransition(.identity)
                            .aspectRatio(CGFloat(p.width) / CGFloat(p.height), contentMode: .fit).frame(width: size.width).fixedSize(horizontal: false, vertical: true)
                    }
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .background { RoundedRectangle(cornerRadius: 14.5, style: .continuous).fill(.white).padding(-2.5).shadow(color: .black.opacity(0.45), radius: 20, y: 12) }
            }
        }
        .frame(width: room.width, height: room.height, alignment: .topLeading)
        .opacity(model.isShown ? 1 : 0)
        .accessibilityHidden(true)
    }
}

/// How far it is, Cancel, Stop here.
struct PagePods: View {
    @ObservedObject var model: PageModel

    var body: some View {
        HStack(spacing: BarPlace.podGap) {
            Pod {
                HStack(spacing: 9) {
                    Spinner()
                    Text(model.title).font(.rounded(14.5)).lineLimit(1).fixedSize().contentTransition(.numericText())
                }
                .padding(.leading, 6).padding(.trailing, 10)
                .accessibilityElement(children: .combine)
            }
            if model.isByHand {
                word("Let Capio scroll", tip: "Allow Capio in System Settings, Accessibility; then it scrolls by itself") { PageScroll.ask() }
            }
            word("Cancel", tip: "Stop without a picture (Esc)") { model.onCancel() }
            GoButton(title: "Stop here", key: "⏎", height: BarPlace.height) { model.onStop() }.tip("Keep what there is so far (Return)")
        }
        .fixedSize()
        .scaleEffect(model.isShown || Theme.isCalm ? 1 : 0.86).opacity(model.isShown ? 1 : 0)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .environment(\.colorScheme, .dark)
    }

    private func word(_ title: String, tip: String, _ action: @escaping () -> Void) -> some View {
        Pod { GlassButton(title: title, tip: tip, action: action) }
    }
}

/// An open ring that goes round.
private struct Spinner: View {
    @State private var turns = false

    var body: some View {
        Circle().stroke(.white.opacity(0.28), lineWidth: 2.5)
            .overlay(Circle().trim(from: 0, to: 0.25).stroke(.white, style: StrokeStyle(lineWidth: 2.5, lineCap: .round)).rotationEffect(.degrees(turns ? 360 : 0)))
            .frame(width: 16, height: 16)
            .onAppear {
                guard !Backdrop.isFlat else { return }
                withAnimation(.linear(duration: 0.8).repeatForever(autoreverses: false)) { turns = true }
            }
    }
}

/// The rest of the screen a little darker and a white edge round the area. Clicks and scrolling go through it.
final class PageShade: NSPanel {
    private let light = CAGradientLayer(), line = CALayer(), hole = CALayer()
    private static let sweepHeight: CGFloat = 54

    init(screen: NSRect, area: CGRect) {
        super.init(contentRect: screen, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        level = .statusBar
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        let view = NSView(frame: NSRect(origin: .zero, size: screen.size))
        view.wantsLayer = true
        contentView = view
        let r = CGRect(x: area.minX, y: screen.height - area.maxY, width: area.width, height: area.height)
        let radius = min(10, r.width / 2, r.height / 2)
        let dark = CAShapeLayer(), path = CGMutablePath()
        path.addRect(view.bounds)
        path.addRoundedRect(in: r, cornerWidth: radius, cornerHeight: radius)
        dark.path = path
        dark.fillRule = .evenOdd
        dark.fillColor = CGColor(srgbRed: 4 / 255, green: 16 / 255, blue: 24 / 255, alpha: 0.5)
        let edge = CAShapeLayer()
        edge.path = CGPath(roundedRect: r.insetBy(dx: -1, dy: -1), cornerWidth: radius + 1, cornerHeight: radius + 1, transform: nil)
        edge.fillColor = nil
        edge.strokeColor = CGColor(gray: 1, alpha: 0.95)
        edge.lineWidth = 2
        hole.frame = r
        hole.cornerRadius = radius
        hole.masksToBounds = true
        light.frame = CGRect(x: 0, y: r.height, width: r.width, height: Self.sweepHeight)
        light.colors = [CGColor(gray: 1, alpha: 0.55), CGColor(gray: 1, alpha: 0)]
        light.startPoint = CGPoint(x: 0.5, y: 0)
        light.endPoint = CGPoint(x: 0.5, y: 1)
        light.opacity = 0
        line.frame = CGRect(x: 0, y: 0, width: r.width, height: 2.5)
        line.backgroundColor = CGColor(gray: 1, alpha: 1)
        light.addSublayer(line)
        hole.addSublayer(light)
        for l in [dark, edge, hole] { view.layer?.addSublayer(l) }
    }

    /// A light runs down the area once: this part is in.
    func sweep() {
        guard !Theme.isCalm else { return }
        let h = hole.bounds.height
        let down = CABasicAnimation(keyPath: "position.y")
        down.fromValue = h + Self.sweepHeight / 2
        down.toValue = Self.sweepHeight / 2
        let fade = CAKeyframeAnimation(keyPath: "opacity")
        fade.values = [0, 1, 0]
        let both = CAAnimationGroup()
        both.animations = [down, fade]
        both.duration = 0.3
        both.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
        light.add(both, forKey: "sweep")
    }

    func show() {
        alphaValue = Theme.isCalm ? 1 : 0
        orderFrontRegardless()
        NSAnimationContext.runAnimationGroup { $0.duration = 0.25; animator().alphaValue = 1 }
    }

    func hide() {
        NSAnimationContext.runAnimationGroup({ $0.duration = 0.2; animator().alphaValue = 0 }, completionHandler: { self.orderOut(nil) })
    }
}
