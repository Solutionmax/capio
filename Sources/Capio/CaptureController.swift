import AppKit
import CapioCore

/// Runs one capture: freeze every display, choose on the overlays, act on the outcome.
@MainActor
final class CaptureController {
    private(set) var choosing: Choosing?
    private var starting = false
    private var session: RecordingSession?
    /// Recordings that stopped and are being cut or saved.
    private var finishing: [RecordingSession] = []
    /// Windows that were chosen, and whose own picture is still being fetched.
    private var fetching = 0
    /// Capio goes once what runs is saved: nothing new starts, it would be lost.
    private var isQuitting = false
    let library: Library
    /// The running recording's time for the menu bar, nil when it ends.
    var onRecordingTick: ((String?) -> Void)?

    var isRecording: Bool { session != nil }
    /// Selecting, recording or saving: no update window or restart in between.
    var isBusy: Bool { session != nil || starting || choosing != nil || PageCapture.isRunning || fetching > 0 || !finishing.isEmpty }

    /// A recording that stopped, a full page or a window is not in the captures folder yet.
    var isSaving: Bool { !finishing.isEmpty || fetching > 0 || PageCapture.isRunning }

    init(library: Library) { self.library = library }

    /// Capio goes: what is being recorded, cut or made into a GIF is saved, all of it, without another question. A full page
    /// is saved as far as it came.
    func finishForQuit() {
        isQuitting = true
        session?.finishForQuit()
        finishing.forEach { $0.finishForQuit() }
        TrimStrip.current?.finish(.keep(nil))
        PageCapture.current?.stop()
    }

    /// It took too long: what is recorded goes to a place macOS does not empty.
    func rescueUnfinished() {
        ([session].compactMap { $0 } + finishing).forEach { $0.rescue() }
    }

    /// `mode` is what the bar starts with, and so what Return does. While recording, a shortcut stops it.
    /// `quick` takes the screenshot the moment the mouse lets go, without the bar.
    func start(mode: CaptureMode = .capture, quick: Bool = false) {
        guard isFree() else { return }
        starting = true
        Task {
            defer { starting = false }
            do {
                let shots = try await ScreenGrabber.grabAll()
                guard !shots.isEmpty else { return }
                let c = Choosing(shots: shots, mode: mode, quick: quick)
                c.onEnd = { [weak self] in self?.end($0) }
                choosing = c
                c.show()
            } catch {
                log.error("capture failed: \(error.localizedDescription)")
                Toast.shared.showError("Could not capture the screen", detail: error.localizedDescription)
            }
        }
    }

    /// Whether a capture can start now. A shortcut while recording stops the recording instead.
    private func isFree() -> Bool {
        if let session { session.stop(); return false }
        guard !isQuitting, choosing == nil, !starting, !PageCapture.isRunning else { return false }
        guard ScreenGrabber.hasPermission else { askForPermission(); return false }
        return true
    }

    /// The window under the mouse, without the overlay: one key press, one screenshot. No window there takes the whole screen.
    func captureWindow() {
        guard isFree() else { return }
        let mouse = NSEvent.mouseLocation
        starting = true
        fetching += 1
        Task {
            defer { starting = false; fetching -= 1 }
            do {
                if Prefs.windowShadow, try await saveWindowWithShadow(at: mouse) { return }
                let shots = try await ScreenGrabber.grabAll()
                guard let shot = shots.first(where: { NSMouseInRect(mouse, $0.screen.frame, false) }) ?? shots.first else { return }
                let frame = shot.screen.frame
                let area = SelectionMath.pick(windows: shot.windows, at: SelectionMath.viewPoint(mouse: mouse, screenFrame: frame),
                                              in: CGRect(origin: .zero, size: frame.size))
                guard let image = Exporter.render(shot.image, selection: area, scale: shot.scale, annotations: []) else { return }
                let place = CGRect(x: frame.minX + area.minX, y: frame.maxY - area.maxY, width: area.width, height: area.height)
                Flash.show(place)
                Flight.launch(image, from: place)
                library.saveScreenshot(image, scale: shot.scale)
            } catch {
                log.error("window capture failed: \(error.localizedDescription)")
                Toast.shared.showError("Could not capture the screen", detail: error.localizedDescription)
            }
        }
    }

    /// The window under the mouse on its own, with shadow and see through corners. False when there is no window
    /// there or ScreenCaptureKit gave nothing usable; the caller then crops the screen as before.
    private func saveWindowWithShadow(at mouse: NSPoint) async throws -> Bool {
        let top = NSScreen.screens.first?.frame.maxY ?? 0
        guard let shot = try await ScreenGrabber.grabWindow(at: CGPoint(x: mouse.x, y: top - mouse.y)),
              shot.image.width > 1, shot.image.height > 1, let shadowed = WindowShadow.add(to: shot.image, scale: shot.scale)
        else { return false }
        let image = Prefs.imageFormat == .png ? shadowed : (Flatten.onWhite(shadowed) ?? shadowed)
        let place = CGRect(x: shot.frame.minX, y: top - shot.frame.maxY, width: shot.frame.width, height: shot.frame.height)
        Flash.show(place)
        Flight.launch(shot.image, from: place)
        library.saveScreenshot(image, scale: shot.scale)
        return true
    }

    /// A clicked window, drawings included: its round corners cut out with the window's own shape, then the shadow.
    /// Anything that does not line up saves the plain picture, as before.
    private func saveWithShadow(_ image: CGImage, scale: CGFloat, window point: CGPoint) {
        fetching += 1
        Task {
            defer { fetching -= 1 }
            var out = image
            if let shot = try? await ScreenGrabber.grabWindow(at: point),
               let cut = WindowShadow.cutCorners(image, like: shot.image),
               let shadowed = WindowShadow.add(to: cut, scale: scale) {
                out = Prefs.imageFormat == .png ? shadowed : (Flatten.onWhite(shadowed) ?? shadowed)
            }
            library.saveScreenshot(out, scale: scale)
        }
    }

    /// The middle of a window given in a screen's view points, in CG global space.
    private func globalCenter(of r: CGRect, on screen: NSScreen) -> CGPoint? {
        guard let id = screen.displayID else { return nil }
        let b = CGDisplayBounds(id)
        return CGPoint(x: b.minX + r.midX, y: b.minY + r.midY)
    }

    // MARK: outcome

    private func end(_ outcome: Choosing.Outcome) {
        guard let c = choosing else { return }
        choosing = nil
        switch outcome {
        case .cancelled:
            c.bar.hide()
            c.close(fading: true)
            // Give the keyboard back to the app the user came from, so ⌘V pastes there at once.
            NSApp.deactivate()
        case .screenshot(let overlay):
            take(overlay, c)
        case .fullPage(let overlay, let area):
            c.bar.hide()
            c.close(fading: false)
            NSApp.deactivate()
            if !isQuitting { PageCapture.start(on: overlay.canvas.frozen.screen, area: area, library: library) {} }
        case .recording(let step, let area):
            let options = step.options(), camera = step.takeCamera(), canvas = step.window.canvas
            step.shutDown()
            c.close(fading: false)
            NSApp.deactivate()
            guard !isQuitting else { camera?.shutDown(); c.bar.hide(); return }
            record(step.kind, screen: canvas.frozen.screen, rect: area, radius: canvas.shown.corner, options: options, bar: c.bar, camera: camera)
        }
    }

    private func take(_ overlay: OverlayWindow, _ c: Choosing) {
        let canvas = overlay.canvas, scale = canvas.frozen.scale
        let image = canvas.export(), place = canvas.selection.map(overlay.cocoa)
        let window = Prefs.windowShadow ? canvas.pickedWindow.flatMap { globalCenter(of: $0, on: canvas.frozen.screen) } : nil
        c.bar.hide()
        c.close(fading: true)
        NSApp.deactivate()
        guard let image, let place else { return }
        Flash.show(place)
        Flight.launch(image, from: place)
        if let window { saveWithShadow(image, scale: scale, window: window) } else { library.saveScreenshot(image, scale: scale) }
    }

    /// Stops a running recording (menu bar click, shortcut).
    func stopRecording() { session?.stop() }

    private func record(_ kind: CaptureKind, screen: NSScreen, rect: CGRect, radius: CGFloat, options: RecordingOptions, bar: Bar, camera: CameraBubble?) {
        let s = RecordingSession(kind: kind, screen: screen, rect: rect, radius: radius, library: library, options: options, bar: bar, camera: camera)
        s.onTick = { [weak self] t in self?.onRecordingTick?(t) }
        s.onStop = { [weak self, weak s] in
            guard let self, let s else { return }
            session = nil
            finishing.append(s)
            onRecordingTick?(nil)
        }
        s.onEnd = { [weak self, weak s] in self?.finishing.removeAll { $0 === s } }
        session = s
        Task { await s.start() }
    }

    private func askForPermission() {
        ScreenGrabber.requestPermission()
        let alert = NSAlert()
        alert.messageText = "Capio needs Screen Recording"
        alert.informativeText = "Turn on Capio in System Settings, Privacy & Security, Screen & System Audio Recording. Then use the shortcut again. macOS may ask you to reopen Capio."
        alert.addButton(withTitle: "Open System Settings")
        alert.addButton(withTitle: "Cancel")
        NSApp.activate()
        if alert.runModal() == .alertFirstButtonReturn,
           let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
            NSWorkspace.shared.open(url)
        }
    }
}

/// The moment itself: a short light over what was just taken and a ring that runs off its edge.
@MainActor
enum Flash {
    private static let room: CGFloat = 60

    /// `rect` in Cocoa screen coordinates. Shown after the picture is taken, so it is never in it.
    static func show(_ rect: CGRect) {
        let w = NSPanel(contentRect: rect.insetBy(dx: -room, dy: -room), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        w.isOpaque = false
        w.backgroundColor = .clear
        w.hasShadow = false
        w.ignoresMouseEvents = true
        w.isReleasedWhenClosed = false
        w.hidesOnDeactivate = false
        w.level = .statusBar
        w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        let view = NSView(frame: NSRect(origin: .zero, size: w.frame.size))
        view.wantsLayer = true
        w.contentView = view
        let area = CGRect(x: room, y: room, width: rect.width, height: rect.height)
        let light = CALayer(), ring = CALayer()
        light.frame = area
        light.cornerRadius = 10
        light.backgroundColor = CGColor(gray: 1, alpha: 1)
        light.opacity = 0
        light.add(fade(from: Theme.isCalm ? 0.35 : 0.9, seconds: 0.3), forKey: nil)
        ring.frame = area
        ring.cornerRadius = 10
        ring.borderColor = Theme.accent.cgColor
        ring.borderWidth = 5
        ring.opacity = 0
        ring.add(fade(from: 0.85, seconds: 0.52), forKey: nil)
        if !Theme.isCalm {
            let out = area.insetBy(dx: 6 - room, dy: 6 - room)
            for (key, a, b) in [("bounds.size", NSValue(size: area.size), NSValue(size: out.size)), ("cornerRadius", NSNumber(value: 10), NSNumber(value: Double(room))),
                                ("borderWidth", NSNumber(value: 5), NSNumber(value: 1))] {
                let move = CABasicAnimation(keyPath: key)
                move.fromValue = a
                move.toValue = b
                move.duration = 0.52
                move.timingFunction = CAMediaTimingFunction(controlPoints: 0.16, 1, 0.3, 1)
                ring.add(move, forKey: key)
            }
        }
        view.layer?.addSublayer(light)
        view.layer?.addSublayer(ring)
        w.orderFrontRegardless()
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { w.orderOut(nil) }
    }

    private static func fade(from: Double, seconds: Double) -> CABasicAnimation {
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = from
        a.toValue = 0
        a.duration = seconds
        a.timingFunction = CAMediaTimingFunction(name: .easeOut)
        return a
    }
}
