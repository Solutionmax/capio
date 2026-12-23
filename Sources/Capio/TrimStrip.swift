import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// The film strip that takes the place of the bar right after Stop: keep a part of the recording, all of it, or nothing.
@MainActor
enum TrimStrip {
    enum Result {
        /// The part to keep in seconds; nil keeps all of it.
        case keep(ClosedRange<Double>?)
        case delete
    }

    private(set) static var current: TrimStage?

    /// `area`: what was recorded, in Cocoa screen coordinates. `zoom`: the way to the clicks, when there were any. `onDone` always comes, once.
    static func show(video: URL, area: CGRect, screen: NSScreen, zoom: VideoZoom? = nil, onDone: @escaping (TrimStrip.Result) -> Void) {
        // One at a time: an older one keeps what it has.
        current?.finish(.keep(nil))
        let stage = TrimStage(video: video, area: area, screen: screen, zoom: zoom) { result in
            current = nil
            onDone(result)
        }
        current = stage
        stage.show()
    }
}

/// The recording plays where it was made, over a dark screen, with the strip under it.
@MainActor
final class TrimStage {
    let model: TrimModel
    private let area: CGRect
    private let veil: NSPanel
    private let picture: AVPlayerLayer
    private let pods = GlassPanel(level: NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1), takesKeys: true)
    private let shown = Shown()
    private var keys: Any?
    private var onDone: ((TrimStrip.Result) -> Void)?
    private static let room = HUD.room

    /// Whether the buttons are in view.
    final class Shown: ObservableObject { @Published var isOn = false }

    init(video: URL, area: CGRect, screen: NSScreen, zoom: VideoZoom? = nil, onDone: @escaping (TrimStrip.Result) -> Void) {
        self.area = area
        self.onDone = onDone
        model = TrimModel(url: video, zoom: zoom)
        model.loops = true
        picture = AVPlayerLayer(player: model.player)
        veil = NSPanel(contentRect: screen.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        veil.isOpaque = false
        veil.backgroundColor = NSColor(srgbRed: 4 / 255, green: 16 / 255, blue: 24 / 255, alpha: 0.5)
        veil.hasShadow = false
        veil.level = .statusBar
        veil.isReleasedWhenClosed = false
        veil.hidesOnDeactivate = false
        veil.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        let view = NSView(frame: NSRect(origin: .zero, size: screen.frame.size))
        view.wantsLayer = true
        veil.contentView = view
        picture.frame = area.offsetBy(dx: -screen.frame.minX, dy: -screen.frame.minY)
        picture.cornerRadius = 10
        picture.masksToBounds = true
        picture.videoGravity = .resizeAspect
        view.layer?.addSublayer(picture)

        // On a small screen the strip gives way, the buttons do not.
        let width = min(430, screen.frame.width * 0.42)
        let host = FirstClickView(rootView: TrimBar(model: model, shown: shown, width: width, delete: { [weak self] in self?.finish(.delete) }, save: { [weak self] in self?.save() }))
        host.sizingOptions = []
        pods.contentView = host
        pods.setAccessibilityLabel("Capio trim")
        let selection = CGRect(x: area.minX - screen.frame.minX, y: screen.frame.maxY - area.maxY, width: area.width, height: area.height)
        let bar = BarPlace.frame(selection: selection, width: width + 325 + (zoom == nil ? 0 : TrimPods.zoomWidth), in: CGRect(origin: .zero, size: screen.frame.size), top: screen.safeAreaInsets.top)
        pods.setFrame(NSRect(x: screen.frame.minX + bar.minX - Self.room, y: screen.frame.maxY - bar.maxY - Self.room,
                             width: bar.width + 2 * Self.room, height: bar.height + 2 * Self.room), display: false)
    }

    func show() {
        veil.alphaValue = Theme.isCalm ? 1 : 0
        veil.orderFrontRegardless()
        NSAnimationContext.runAnimationGroup { $0.duration = 0.2; veil.animator().alphaValue = 1 }
        pods.orderFrontRegardless()
        pods.makeKey() // its keys; the app in front stays in front
        keys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] e in
            let isTaken = MainActor.assumeIsolated { self.map { $0.pods.isKeyWindow && $0.key(e) } ?? false }
            return isTaken ? nil : e
        }
        Task {
            await model.load()
            guard onDone != nil else { return }
            model.preview()
        }
        DispatchQueue.main.async { [self] in turn(on: true) }
    }

    /// Whether the key was for the strip.
    private func key(_ e: NSEvent) -> Bool {
        switch e.keyCode {
        case 36, 76: save()
        case 53: finish(.keep(nil))
        case 49: model.pressPlay()
        case 123: model.step(-0.1)
        case 124: model.step(0.1)
        case 34: model.cutHere(start: true) // I
        case 31: model.cutHere(start: false) // O
        case 6 where model.zoom != nil: model.set(zoom: !model.isZoomed) // Z
        case 51 where e.modifierFlags.contains(.command): finish(.delete)
        default: return false
        }
        return true
    }

    func save() {
        let r = TrimMath.clamp(model.range, duration: model.duration)
        finish(.keep(model.duration <= 0 || TrimMath.isWhole(r, duration: model.duration) ? nil : r.start...r.end))
    }

    func finish(_ result: TrimStrip.Result) {
        guard let done = onDone else { return }
        onDone = nil
        if let keys { NSEvent.removeMonitor(keys) }
        keys = nil
        pods.takesKeys = false
        if case .keep = result, let frame = model.still?.cgImage(forProposedRect: nil, context: nil, hints: nil) { Flight.launch(frame, from: area) }
        model.stop() // lets go of the file before it is cut
        turn(on: false)
        let veil = veil, pods = pods
        NSAnimationContext.runAnimationGroup({ $0.duration = Theme.isCalm ? 0 : 0.25; veil.animator().alphaValue = 0 }, completionHandler: {
            veil.orderOut(nil)
            pods.orderOut(nil)
        })
        done(result)
    }

    private func turn(on: Bool) {
        withAnimation(Theme.spring(0.38, damping: 0.74)) {
            shown.isOn = on
            shown.objectWillChange.send() // see BarModel.change
        }
    }
}

private struct TrimBar: View {
    @ObservedObject var model: TrimModel
    @ObservedObject var shown: TrimStage.Shown
    let width: CGFloat
    let delete: () -> Void
    let save: () -> Void

    var body: some View {
        TrimPods(model: model, stripWidth: width, delete: delete, save: save)
            .scaleEffect(shown.isOn || Theme.isCalm ? 1 : 0.86).opacity(shown.isOn ? 1 : 0)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
