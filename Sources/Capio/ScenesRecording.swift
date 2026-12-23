import AppKit
import CapioCore
import Carbon.HIToolbox

/// Scenes: the film strip with the zoom to where you clicked, and the keys you press in the video.
@MainActor
enum RecordingScenes {
    /// The window of the shop on the stage, and the product in it (screen points, top left origin).
    private static let window = CGRect(x: 72, y: 78, width: 800, height: 590), product = CGRect(x: 86, y: 170, width: 772, height: 316)

    static func play(_ stage: SceneStage) async throws {
        if stage.wants("zoom-strip") || stage.wants("zoom-in") { try await zoom(stage) }
        if stage.wants("keys-chip") || stage.wants("keys-ask") { try await chip(stage) }
        if stage.wants("set-recording-more") { try await settings(stage) }
        if stage.wants("keys-real") { try await real(stage) }
        if stage.wants("keys-on") || stage.wants("keys-all") { try await keys(stage) }
    }

    /// Six seconds of the shop, with a click on the button and one on the basket.
    private static func zoom(_ stage: SceneStage) async throws {
        stage.point(at: CGPoint(x: 700, y: 820))
        let file = Prefs.folder.deletingLastPathComponent().appendingPathComponent("zoom.mp4")
        _ = try await Snapshot.writeTestVideo(to: file, over: try await CaptureScenes.picture(of: window, stage), seconds: 6, isPlain: true)
        let clicks = [ZoomClick(time: 1.4, point: CGPoint(x: 0.66, y: 0.58)), ZoomClick(time: 3.2, point: CGPoint(x: 0.14, y: 0.9))]
        let zoom = VideoZoom(path: ZoomPath(clicks: clicks, duration: 6), rate: 30, isOn: false)
        TrimStrip.show(video: file, area: CaptureScenes.cocoa(window, stage), screen: stage.screen, zoom: zoom) { _ in }
        guard let strip = TrimStrip.current else { throw Scenes.Failure(errorDescription: "no strip") }
        for _ in 0..<60 where strip.model.wave.isEmpty { await stage.wait(0.1) }
        let before = strip.model.frames
        strip.model.pressPlay() // it plays by itself: still for the picture
        strip.model.look(at: 0.4)
        await stage.wait(0.6)
        if stage.wants("zoom-strip") { try await stage.shoot("zoom-strip") }
        guard let key = NSApp.keyWindow, let z = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: key.windowNumber,
                                                                 context: nil, characters: "z", charactersIgnoringModifiers: "z", isARepeat: false, keyCode: 6)
        else { throw Scenes.Failure(errorDescription: "the strip does not have the keyboard") }
        NSApp.postEvent(z, atStart: false)
        for _ in 0..<40 where strip.model.frames == before { await stage.wait(0.1) }
        guard strip.model.isZoomed, zoom.isOn, Prefs.autoZoom, strip.model.frames != before else { throw Scenes.Failure(errorDescription: "Z does not turn the zoom on") }
        strip.model.look(at: 2.1)
        await stage.wait(0.8)
        if stage.wants("zoom-in") { try await stage.shoot("zoom-in") }
        strip.finish(.delete)
        Prefs.defaults.removeObject(forKey: Prefs.Key.autoZoom)
        await stage.wait(0.4)
        try? FileManager.default.removeItem(at: file)
    }

    /// Setting up a video, with the shortcuts in it.
    private static func chip(_ stage: SceneStage) async throws {
        Prefs.micChoice = .off
        Prefs.defaults.set(false, forKey: Prefs.Key.camOn)
        stage.point(at: CGPoint(x: stage.screen.frame.width - 40, y: stage.screen.frame.height - 120))
        guard let shot = try await ScreenGrabber.grabAll().first(where: { $0.screen.displayID == stage.screen.displayID }) else { throw Scenes.Failure(errorDescription: "no picture of the screen") }
        let c = Choosing(shots: [shot], mode: .capture)
        c.show()
        defer { c.ready?.shutDown(); c.bar.hide(); c.close(fading: false) }
        c.windows[0].canvas.demo(selection: product, annotations: [])
        c.bar.model.pick(.screencast)
        guard let step = c.ready else { throw Scenes.Failure(errorDescription: "no recording to set up") }
        c.bar.model.change { step.model.keys = .shortcuts; step.model.mic = .systemDefault; step.model.micLevel = 0.62; step.model.computer = .all }
        await stage.wait(1)
        if stage.wants("keys-chip") { try await stage.shoot("keys-chip") }
        guard stage.wants("keys-ask") else { return }
        KeysOverlay.isDemoDenied = true
        defer { KeysOverlay.isDemoDenied = false }
        // A press on the chip without the permission: it stays off and has a mark.
        c.bar.model.change { step.model.keys = .off }
        step.model.actions.toggleKeys()
        guard step.model.keys == .off, step.model.keysNote != nil, step.options().keys == .off else { throw Scenes.Failure(errorDescription: "keys are on without the permission") }
        await stage.wait(0.6)
        try await stage.shoot("keys-ask")
    }

    /// The rows of the recording page that are below the camera.
    private static func settings(_ stage: SceneStage) async throws {
        Prefs.defaults.set(LookChoice.light.rawValue, forKey: Prefs.Key.look)
        defer { Prefs.defaults.set(LookChoice.auto.rawValue, forKey: Prefs.Key.look) }
        let (window, model) = SettingsWindow.make(.recording)
        model.demoCamera = CameraFeed(device: nil)
        window.open()
        let size = window.frame.size, frame = stage.screen.frame
        window.setFrameOrigin(NSPoint(x: frame.midX - size.width / 2, y: frame.midY - size.height / 2))
        await stage.wait(0.8)
        func scroller(in v: NSView) -> NSScrollView? { v as? NSScrollView ?? v.subviews.lazy.compactMap(scroller).first }
        guard let scroll = window.contentView.flatMap(scroller), let page = scroll.documentView else { throw Scenes.Failure(errorDescription: "nothing to scroll in the settings") }
        page.scroll(NSPoint(x: 0, y: page.isFlipped ? 470 : page.frame.height - scroll.contentSize.height - 470))
        await stage.wait(0.6)
        try await stage.shoot("set-recording-more")
        window.close()
        await stage.wait(0.4)
    }

    /// A real click and real keys: what macOS tells Capio about another app. Only with Accessibility, and the keys only when the shop on the
    /// stage has the keyboard. They are keys a web page knows, so nothing beeps.
    private static func real(_ stage: SceneStage) async throws {
        guard KeysOverlay.isAllowed else { try stage.note("no Accessibility for this build: not tried", "keys-real"); return }
        guard let id = stage.screen.displayID else { throw Scenes.Failure(errorDescription: "no display") }
        let area = CaptureScenes.cocoa(product, stage), start = ScreenRecorder.hostNow()
        let watch = ClickWatch(area: area, hasRings: true) { _ in false }, overlay = KeysOverlay(area: area, choice: .all)
        overlay.listen()
        defer { watch.stop(); overlay.stop() }
        await stage.wait(0.4)
        let place = CGPoint(x: 700, y: 330), bounds = CGDisplayBounds(id), at = CGPoint(x: bounds.minX + place.x, y: bounds.minY + place.y)
        for type in [CGEventType.leftMouseDown, .leftMouseUp] { CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap) }
        await stage.wait(0.5)
        let clicks = watch.log.clicks(on: PauseTimeline(), from: start)
        guard clicks.count == 1, let c = clicks.first, abs(c.point.x - (place.x - product.minX) / product.width) < 0.01, abs(c.point.y - (place.y - product.minY) / product.height) < 0.01, c.time > 0.3, c.time < 1.5
        else { throw Scenes.Failure(errorDescription: "a real click gives \(clicks)") }
        DistributedNotificationCenter.default().postNotificationName(Notification.Name("capio.stage"), object: "front", userInfo: nil, deliverImmediately: true)
        if let shop = NSWorkspace.shared.runningApplications.first(where: { $0.localizedName == "stage" }) {
            NSApp.yieldActivation(to: shop)
            shop.activate(from: .current)
        }
        await stage.wait(0.8)
        guard NSWorkspace.shared.frontmostApplication?.localizedName == "stage" else { try stage.note("click seen at \(c); the stage is not in front, no keys", "keys-real"); return }
        func press(_ code: CGKeyCode, _ flags: CGEventFlags) async {
            for down in [true, false] {
                let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
                e?.flags = flags
                e?.post(tap: .cghidEventTap)
            }
            await stage.wait(0.15)
        }
        await press(125, .maskCommand)
        await press(126, .maskCommand)
        await press(126, .maskCommand)
        // While a password is typed somewhere macOS keeps the keyboard to itself.
        EnableSecureEventInput()
        await press(125, [])
        DisableSecureEventInput()
        await stage.wait(0.3)
        let seen = overlay.model.pill.items.map { "\($0.press) x\($0.count)" }
        try await stage.shoot("keys-real")
        await stage.wait(1.6)
        try stage.note("click \(c)\nkeys \(seen)\nafter a moment \(overlay.model.pill.items.count)", "keys-real")
        guard overlay.model.pill.isEmpty, seen == ["\(PressedKey.caps(["⌘", "↓"])) x1", "\(PressedKey.caps(["⌘", "↑"])) x2"] else { throw Scenes.Failure(errorDescription: "real keys give \(seen)") }
    }

    /// Recording, with keys that go straight to the pill: nothing is typed here.
    private static func keys(_ stage: SceneStage) async throws {
        let area = CaptureScenes.cocoa(product, stage), edge = RecordingEdge(screen: stage.screen.frame, area: product, radius: 10)
        let overlay = KeysOverlay(area: area, choice: .all), command = PressedKey.caps(["⇧", "⌘", "S"])
        edge.show()
        defer { edge.orderOut(nil); overlay.stop() }
        await stage.wait(0.5)
        overlay.show(.caps(["⌘", "K"]))
        for _ in 0..<3 { await stage.wait(0.12); overlay.show(command) }
        await stage.wait(0.5)
        if stage.wants("keys-on") { try await stage.shoot("keys-on") }
        guard stage.wants("keys-all") else { return }
        await stage.wait(1.6)
        for letter in "red bike" { overlay.show(.text(String(letter))) }
        overlay.show(.caps(["Return"]))
        await stage.wait(0.5)
        try await stage.shoot("keys-all")
    }
}
