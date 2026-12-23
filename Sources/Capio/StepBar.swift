import AppKit
import CapioCore
import SwiftUI

/// What the bar shows while the user clicks through something.
@MainActor
final class StepBarModel: ObservableObject {
    enum Stage { case starting, watching, asking, ending }

    @Published private(set) var isShown = false
    @Published private(set) var stage: Stage = .starting
    @Published private(set) var count = 0
    @Published private(set) var isPaused = false
    /// The newest three pictures, small, newest last.
    @Published private(set) var pictures: [Small] = []
    /// Where a new one lands.
    let landing = ScreenSpot()

    struct Small: Identifiable { let id: UUID; let image: CGImage }

    var onUndo: () -> Void = {}
    var onPause: () -> Void = {}
    var onDone: () -> Void = {}
    var onDiscard: () -> Void = {}
    var onBack: () -> Void = {}

    /// Told twice, before and after (see `BarModel.change`).
    private func change(_ body: () -> Void) {
        withAnimation(Theme.spring(0.36, damping: 0.76)) { body(); objectWillChange.send() }
    }

    func show(_ on: Bool) { change { isShown = on } }
    func set(_ s: Stage) { change { stage = s } }
    func set(paused on: Bool) { change { isPaused = on } }
    func set(count n: Int) { change { count = n } }
    func land(_ image: CGImage, id: UUID) { change { pictures = pictures.suffix(2) + [Small(id: id, image: image)] } }
    func remove(_ id: UUID) { change { pictures = pictures.filter { $0.id != id } } }

    var title: String { count == 1 ? "1 step" : "\(count) steps" }
}

/// The smoked bar at the bottom of the screen. It never has the keyboard: that stays with the app that is shown.
@MainActor
final class StepBar {
    let model = StepBarModel()
    let panel = GlassPanel(level: NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1))
    private static let size = CGSize(width: 760, height: BarPlace.height + 2 * HUD.room)

    init(on screen: NSScreen) {
        let host = FirstClickView(rootView: StepBarView(model: model))
        host.sizingOptions = []
        panel.contentView = host
        panel.setAccessibilityLabel("Capio step guide")
        panel.isMovableByWindowBackground = true // out of the way when it lies on something to click
        let room = screen.visibleFrame
        panel.setFrame(NSRect(x: (room.midX - Self.size.width / 2).rounded(), y: room.minY + 14 - HUD.room, width: Self.size.width, height: Self.size.height), display: false)
    }

    func show() {
        panel.orderFrontRegardless()
        DispatchQueue.main.async { [model] in model.show(true) }
    }

    func hide() {
        model.show(false)
        DispatchQueue.main.asyncAfter(deadline: .now() + (Theme.isCalm ? 0 : 0.26)) { [panel] in panel.orderOut(nil) }
    }
}

private struct StepBarView: View {
    @ObservedObject var model: StepBarModel

    var body: some View {
        HStack(spacing: BarPlace.podGap) {
            if model.stage == .asking { question } else { buttons }
        }
        .fixedSize()
        .scaleEffect(model.isShown || Theme.isCalm ? 1 : 0.86).offset(y: model.isShown || Theme.isCalm ? 0 : 20).opacity(model.isShown ? 1 : 0)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .environment(\.colorScheme, .dark)
    }

    @ViewBuilder private var buttons: some View {
        Pod {
            HStack(spacing: 11) {
                Stack(model: model)
                VStack(alignment: .leading, spacing: 0) {
                    Text("Step guide").font(.system(size: 14, weight: .semibold))
                    Text(line).font(.system(size: 12, weight: .medium)).monospacedDigit().foregroundStyle(HUD.mute).contentTransition(.numericText())
                }
                .lineLimit(1).fixedSize()
            }
            .padding(.leading, 5).padding(.trailing, 12)
            .accessibilityElement(children: .combine)
        }
        if model.count > 0 || model.isPaused {
            Pod {
                GlassButton(symbol: "arrow.uturn.backward", tip: "Take the last step out", action: model.onUndo).disabled(model.count == 0).opacity(model.count == 0 ? 0.4 : 1)
                GlassButton(symbol: model.isPaused ? "play.fill" : "pause.fill", tip: model.isPaused ? "Continue" : "Pause, so you can click without making steps", action: model.onPause)
            }
            .transition(.opacity.combined(with: .scale(scale: 0.86, anchor: .leading)))
        }
        GoButton(title: model.count == 0 ? "Stop" : "Done", key: Prefs.shortcuts[.guide]?.display, height: BarPlace.height, action: model.onDone)
            .tip(model.count == 0 ? "Stop without a guide  esc" : "Opens the page with your steps")
            .disabled(model.stage == .ending)
    }

    private var line: String {
        if model.stage == .starting { return "One moment" }
        if model.isPaused { return "Paused at \(model.title)" }
        return model.count == 0 ? "Click through it once" : model.title
    }

    @ViewBuilder private var question: some View {
        Pod {
            Text("Discard \(model.title)?").font(.system(size: 14.5, weight: .semibold)).lineLimit(1).fixedSize().padding(.horizontal, 12)
            GlassButton(title: "Discard", tip: "Throw the steps away", action: model.onDiscard)
        }
        GoButton(title: "Keep going", key: "esc", height: BarPlace.height, action: model.onBack)
    }
}

/// The last pictures on a little heap; before the first there is a pointer that clicks.
private struct Stack: View {
    @ObservedObject var model: StepBarModel
    private static let size = CGSize(width: 44, height: 30)

    var body: some View {
        ZStack {
            if model.pictures.isEmpty {
                Image(systemName: "cursorarrow.click.2").font(.system(size: 17, weight: .medium)).transition(.opacity)
            }
            ForEach(Array(model.pictures.enumerated()), id: \.element.id) { i, p in
                Image(decorative: p.image, scale: 2).resizable().aspectRatio(contentMode: .fill).frame(width: Self.size.width, height: Self.size.height)
                    .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(.white, lineWidth: 1.5))
                    .shadow(color: .black.opacity(0.35), radius: 3, y: 1.5)
                    .rotationEffect(.degrees(Double(model.pictures.count - 1 - i) * -6))
                    .transition(Theme.isCalm ? .opacity : .asymmetric(insertion: .scale(scale: 1.25), removal: .opacity))
            }
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .background(model.landing.view)
        .opacity(model.isPaused ? 0.5 : 1)
    }
}

/// What a click looks like: its number pops up there, and a small picture goes to the bar. Clicks go through it, and it is
/// never in a picture.
@MainActor
final class StepSparks {
    private let panel = GlassPanel(level: .statusBar)
    private static let small: CGFloat = 132, flight = 0.5

    init() {
        panel.ignoresMouseEvents = true
        let view = NSView()
        view.wantsLayer = true
        panel.contentView = view
    }

    /// `p` in Cocoa screen coordinates.
    func pop(_ number: Int, at p: NSPoint, on screen: NSScreen) {
        if panel.frame != screen.frame { panel.setFrame(screen.frame, display: false) }
        panel.orderFrontRegardless()
        guard let root = panel.contentView?.layer, let image = Self.badge(number, scale: screen.backingScaleFactor) else { return }
        let l = CALayer(), side = CGFloat(image.width) / screen.backingScaleFactor
        l.contents = image
        l.contentsScale = screen.backingScaleFactor
        l.frame = CGRect(x: p.x - screen.frame.minX - side / 2, y: p.y - screen.frame.minY - side / 2, width: side, height: side)
        l.opacity = 0
        root.addSublayer(l)
        let show = CAKeyframeAnimation(keyPath: "opacity")
        (show.values, show.keyTimes, show.duration) = ([0, 1, 1, 0], [0, 0.1, 0.72, 1], 0.95)
        l.add(show, forKey: "show")
        if !Theme.isCalm {
            let grow = CASpringAnimation(keyPath: "transform.scale")
            (grow.fromValue, grow.toValue, grow.damping, grow.stiffness, grow.mass) = (0.3, 1, 13, 320, 1)
            grow.duration = min(grow.settlingDuration, 0.9)
            l.add(grow, forKey: "grow")
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { l.removeFromSuperlayer() }
    }

    /// From the click to `to`; `then` when it is there.
    func fly(_ image: CGImage, from p: NSPoint, to: NSRect, then: @escaping () -> Void) {
        let screen = panel.frame
        guard !Theme.isCalm, screen.intersects(to), let root = panel.contentView?.layer else { then(); return }
        let l = CALayer(), h = Self.small * CGFloat(image.height) / CGFloat(max(image.width, 1))
        let start = CGPoint(x: p.x - screen.minX, y: p.y - screen.minY), end = CGPoint(x: to.midX - screen.minX, y: to.midY - screen.minY)
        l.contents = image
        l.contentsGravity = .resizeAspectFill
        l.masksToBounds = true
        l.bounds = CGRect(x: 0, y: 0, width: Self.small, height: min(h, Self.small))
        (l.cornerRadius, l.borderWidth, l.borderColor) = (10, 3, CGColor(gray: 1, alpha: 1))
        l.position = end
        l.opacity = 0
        root.addSublayer(l)
        let path = CGMutablePath()
        path.move(to: start)
        // Up a little first, then over in one bend.
        path.addQuadCurve(to: end, control: CGPoint(x: (start.x * 2 + end.x) / 3, y: max(start.y, end.y) + 70))
        let move = CAKeyframeAnimation(keyPath: "position")
        move.path = path
        let size = CAKeyframeAnimation(keyPath: "transform.scale")
        (size.values, size.keyTimes) = ([0.2, 1, to.width / Self.small], [0, 0.3, 1])
        let show = CAKeyframeAnimation(keyPath: "opacity")
        (show.values, show.keyTimes) = ([0, 1, 1], [0, 0.15, 1])
        let all = CAAnimationGroup()
        all.animations = [move, size, show]
        all.duration = Self.flight
        all.timingFunction = CAMediaTimingFunction(controlPoints: 0.45, 0, 0.25, 1)
        l.add(all, forKey: "fly")
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.flight - 0.02) { l.removeFromSuperlayer(); then() }
    }

    func close() { DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [panel] in panel.orderOut(nil) } }

    private static func badge(_ n: Int, scale: CGFloat) -> CGImage? {
        let side = 2 * (AnnotationRenderer.numberRadius + 8), px = Int(side * scale)
        guard let ctx = CGContext(data: nil, width: px, height: px, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.translateBy(x: 0, y: CGFloat(px))
        ctx.scaleBy(x: scale, y: -scale)
        ctx.setShadow(offset: CGSize(width: 0, height: -2 * scale), blur: 6 * scale, color: CGColor(gray: 0, alpha: 0.35))
        ctx.beginTransparencyLayer(auxiliaryInfo: nil)
        AnnotationRenderer.draw(Annotation(tool: .number, color: Prefs.accentChoice.base, points: [CGPoint(x: side / 2, y: side / 2)], number: n), in: ctx)
        ctx.endTransparencyLayer()
        return ctx.makeImage()
    }
}
