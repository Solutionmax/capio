import AppKit
import CapioCore

/// The step between choosing video or GIF and the recording. The overlay stays (now over the live screen) and the
/// area can still move and change size; the ready bar shows the levels, the webcam, the megabytes a minute and the
/// countdown. Record counts down, then `onGo` hands over to a `RecordingSession`.
@MainActor
final class ReadyStep {
    let kind: CaptureKind
    let screen: NSScreen
    let model: ReadyModel
    /// Esc or Cancel: back to the selection with the round buttons.
    var onBack: (() -> Void)?
    /// The countdown starts (true) or stops (false): the overlays let clicks through while it runs.
    var onCountdown: ((Bool) -> Void)?
    var onGo: ((ReadyStep) -> Void)?

    private weak var root: OverlayRoot?
    private var bar: ReadyBarView?
    private var countdown: CountdownView?
    private var countdownStart: Date?
    private var timer: Timer?
    private var keys: CountdownKeys?
    private var micMeter: MicMeter?
    private var tap: AudioTap?
    private let tapQueue = DispatchQueue(label: "net.solutionmax.capio.readytap")
    /// Bumped whenever a meter is stopped, so one that is still starting knows it is not wanted any more.
    private var micRun = 0
    private var tapRun = 0
    private var camera: CameraBubble?
    /// Where the bubble was put last; somewhere else means the user moved it, and it stays there.
    private var cameraSpot: NSRect?
    private var lastMic: MicChoice
    private var isDone = false

    init(kind: CaptureKind, root: OverlayRoot, screen: NSScreen) {
        self.kind = kind
        self.root = root
        self.screen = screen
        let mic = Prefs.micChoice
        lastMic = mic.isOn ? mic : .systemDefault
        model = ReadyModel(kind: kind, mic: mic, micName: Microphones.name(for: mic),
                           computerMode: kind == .gif ? .off : Prefs.systemAudio, countdown: Prefs.countdown)
    }

    var selection: CGRect? { root?.canvas.selection }
    var isCountingDown: Bool { countdownStart != nil }

    func begin() {
        guard let root else { return }
        root.canvas.setStage(.ready)
        let view = ReadyBarView(model: model, actions: actions())
        bar = view
        root.readyBar = view
        root.onPlace = { [weak self] s in self?.selectionMoved(s) }
        if kind == .screencast {
            startMicMeter()
            startComputerMeter()
            if Prefs.camOn { Task { await setCamera(true) } }
        }
        updateEstimate()
    }

    /// Return and Esc from the overlay (and from the countdown keys).
    func handle(_ key: CanvasView.StageKey) {
        switch (key, isCountingDown) {
        case (.start, false): record()
        case (.start, true): go()
        case (.back, false): back()
        case (.back, true): stopCountdown()
        }
    }

    /// What the recording starts with.
    func options() -> RecordingOptions {
        RecordingOptions(mic: model.mic, micMuted: model.micMuted, computer: model.computerMode,
                         computerApp: Prefs.systemAudioApp, computerMuted: !model.computerOn)
    }

    /// The webcam bubble goes on into the recording, without a restart.
    func takeCamera() -> CameraBubble? {
        defer { camera = nil }
        return camera
    }

    /// Everything off and out of the overlay; the bubble too, unless it was taken.
    func shutDown() {
        isDone = true
        endCountdown()
        stopMeters()
        camera?.shutDown()
        camera = nil
        root?.onPlace = nil
        root?.readyBar = nil
    }

    // MARK: actions

    private func actions() -> ReadyActions {
        ReadyActions(chooseMic: { [weak self] in self?.chooseMic() },
                     toggleMic: { [weak self] in self?.toggleMic() },
                     toggleComputer: { [weak self] in self?.toggleComputer() },
                     toggleCamera: { [weak self] in self?.toggleCamera() },
                     chooseCamera: { [weak self] in self?.chooseCamera() },
                     cycleCountdown: { [weak self] in self?.cycleCountdown() },
                     cancel: { [weak self] in self?.back() },
                     start: { [weak self] in self?.record() })
    }

    private func back() {
        guard !isDone else { return }
        shutDown()
        root?.canvas.setStage(.selecting)
        onBack?()
    }

    /// Record or Start GIF: the countdown, or straight away when it is off.
    private func record() {
        guard !isDone, !isCountingDown, let root, let s = selection else { return }
        guard model.countdown > 0 else { go(); return }
        root.canvas.setStage(.countdown)
        let view = CountdownView(frame: root.bounds)
        view.selection = s
        view.number = model.countdown
        countdown = view
        root.countdownView = view
        onCountdown?(true)
        keys = CountdownKeys(onReturn: { [weak self] in self?.handle(.start) }, onEscape: { [weak self] in self?.handle(.back) })
        countdownStart = Date()
        timer = Timer.scheduledTimer(withTimeInterval: 1.0 / 30, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.countdownTick() }
        }
    }

    private func countdownTick() {
        guard let start = countdownStart, let countdown else { return }
        let now = Countdown.state(total: model.countdown, elapsed: Date().timeIntervalSince(start))
        if now.done { go(); return }
        countdown.number = now.number
        countdown.progress = CGFloat(now.progress)
    }

    /// Esc while counting down: back to the ready bar.
    private func stopCountdown() {
        endCountdown()
        onCountdown?(false)
        root?.canvas.setStage(.ready)
        refocus()
    }

    private func endCountdown() {
        timer?.invalidate()
        timer = nil
        keys?.release()
        keys = nil
        countdownStart = nil
        countdown = nil
        root?.countdownView = nil
    }

    private func go() {
        guard !isDone, selection != nil else { return }
        isDone = true
        endCountdown()
        stopMeters()
        onGo?(self)
    }

    private func toggleMic() {
        if model.mic.isOn {
            model.micMuted.toggle()
        } else {
            setMic(lastMic)
        }
        refocus()
    }

    private func setMic(_ choice: MicChoice) {
        if choice.isOn { lastMic = choice }
        Prefs.micChoice = choice
        model.mic = choice
        model.micName = Microphones.name(for: choice)
        model.micMuted = false
        startMicMeter()
        updateEstimate()
        relayout()
    }

    /// The device list as a menu at the mouse: Off, the system default, every microphone.
    private func chooseMic() {
        let menu = NSMenu()
        menu.addItem(NSMenuItem.sectionHeader(title: "Microphone"))
        var choices: [(String, MicChoice)] = [("Off", .off), ("System default", .systemDefault)]
        choices += Microphones.all().map { ($0.name, .device($0.id)) }
        for (i, entry) in choices.enumerated() {
            if i == 2 { menu.addItem(.separator()) }
            let item = MenuAction.item(entry.0) { [weak self] in self?.setMic(entry.1) }
            item.state = entry.1 == model.mic ? .on : .off
            menu.addItem(item)
        }
        menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
        refocus()
    }

    private func toggleComputer() {
        model.computerOn.toggle()
        relayout()
        refocus()
    }

    private func toggleCamera() {
        Task {
            await setCamera(!model.camOn)
            refocus()
        }
    }

    /// The cameras as a menu at the mouse. Picking one turns the webcam on; No camera turns it off.
    private func chooseCamera() {
        let menu = NSMenu()
        menu.addItem(NSMenuItem.sectionHeader(title: "Camera"))
        let current = model.camOn ? Cameras.device()?.uniqueID : nil
        for cam in Cameras.all() {
            let item = MenuAction.item(cam.name) { [weak self] in self?.useCamera(cam.id) }
            item.state = cam.id == current ? .on : .off
            menu.addItem(item)
        }
        menu.addItem(.separator())
        let none = MenuAction.item("No camera") { [weak self] in
            Task {
                await self?.setCamera(false)
                self?.refocus()
            }
        }
        none.state = model.camOn ? .off : .on
        menu.addItem(none)
        menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
        refocus()
    }

    /// Another camera: remembered for next time, and the bubble switches at once, where it is.
    private func useCamera(_ id: String) {
        // The camera that is on already: nothing to switch, the bubble stays as it is.
        let same = model.camOn && Cameras.device()?.uniqueID == id
        Prefs.camDevice = id
        guard !same else { refocus(); return }
        Task {
            let old = camera?.frame, spot = cameraSpot
            await setCamera(false)
            await setCamera(true)
            if let old, let camera {
                camera.setFrame(old, display: true)
                cameraSpot = spot
            }
            refocus()
        }
    }

    private func cycleCountdown() {
        model.countdown = Countdown.next(after: model.countdown)
        Prefs.countdown = model.countdown
        relayout()
        refocus()
    }

    /// The bar changes width after SwiftUI has drawn the change.
    private func relayout() {
        DispatchQueue.main.async { [weak self] in self?.root?.placeBar() }
    }

    /// A click in the bar must not take the keyboard from the selection (Return, Esc, arrows).
    private func refocus() {
        guard let root else { return }
        root.window?.makeFirstResponder(root.canvas)
    }

    // MARK: selection, estimate, webcam

    private func selectionMoved(_ s: CGRect?) {
        updateEstimate()
        placeCamera()
        if let s { countdown?.selection = s }
    }

    private func updateEstimate() {
        guard kind == .screencast, let s = selection else { return }
        let scale = screen.backingScaleFactor
        model.megabytesPerMinute = Quality.recordingMegabytesPerMinute(
            width: Int(s.width * scale), height: Int(s.height * scale), size: Prefs.videoSize, fps: Prefs.videoRate,
            microphone: model.mic.isOn, computer: model.computerMode != .off)
    }

    /// The selection in Cocoa screen coordinates.
    private var area: NSRect? {
        selection.map { s in NSRect(x: screen.frame.minX + s.minX, y: screen.frame.maxY - s.maxY, width: s.width, height: s.height) }
    }

    private func setCamera(_ on: Bool) async {
        if on {
            guard await Permissions.camera() else {
                model.camNote = "No camera access. Allow Capio in System Settings, Privacy & Security, Camera."
                return
            }
            guard !isDone, camera == nil, let area else { return }
            let spot = CameraBubble.frame(in: area)
            let bubble = CameraBubble(frame: spot)
            // Above the overlay while it is up; the recording puts it back at its own level.
            bubble.level = NSWindow.Level(rawValue: OverlayWindow.overlayLevel.rawValue + 1)
            bubble.orderFrontRegardless()
            camera = bubble
            cameraSpot = spot
            model.camNote = nil
        } else {
            camera?.shutDown()
            camera = nil
        }
        model.camOn = camera != nil
        UserDefaults.standard.set(model.camOn, forKey: Prefs.Key.camOn)
    }

    /// The bubble follows the selection's bottom right corner, unless the user moved it.
    private func placeCamera() {
        guard let camera, let area, let spot = cameraSpot, camera.frame == spot else { return }
        let size = camera.frame.width
        let moved = NSRect(x: area.maxX - size - 14, y: area.minY + 14, width: size, height: size)
        camera.setFrame(moved, display: true)
        cameraSpot = moved
    }

    // MARK: meters

    private func startMicMeter() {
        micRun += 1
        let run = micRun
        micMeter?.stop()
        micMeter = nil
        model.micLevel = 0
        model.micNote = nil
        guard model.mic.isOn else { return }
        let choice = model.mic
        let model = model
        Task {
            guard await Permissions.microphone() else {
                if run == micRun { model.micNote = "No microphone access. Allow Capio in System Settings, Privacy & Security, Microphone." }
                return
            }
            guard run == micRun, let device = Microphones.device(for: choice), let meter = MicMeter(device: device) else { return }
            meter.onLevel = { l in Task { @MainActor in model.micLevel = l } }
            meter.start()
            micMeter = meter
        }
    }

    private func startComputerMeter() {
        guard model.computerMode != .off else { return }
        tapRun += 1
        let run = tapRun
        let mode = model.computerMode, app = Prefs.systemAudioApp, display = screen.displayID
        let model = model
        Task {
            do {
                guard let filter = try await AudioTap.filter(mode, app: app, displayID: display) else {
                    if run == tapRun {
                        model.computerNote = app.isEmpty ? "No app chosen for computer audio. Choose one in Settings, Screencasts."
                            : "\(SoundApps.name(of: app)) is not running, so there is no sound to record."
                    }
                    return
                }
                guard run == tapRun else { return }
                let tap = AudioTap()
                tap.onSample = { sb in
                    let l = AudioSamples.level(sb)
                    Task { @MainActor in model.computerLevel = l }
                }
                try await tap.start(filter: filter, queue: tapQueue)
                guard run == tapRun else { await tap.stop(); return }
                self.tap = tap
            } catch {
                log.error("computer audio level before recording: \(error.localizedDescription)")
                if run == tapRun { model.computerNote = "No level before recording (\(error.localizedDescription)). The sound is still recorded." }
            }
        }
    }

    private func stopMeters() {
        micRun += 1
        tapRun += 1
        micMeter?.stop()
        micMeter = nil
        if let tap {
            self.tap = nil
            Task { await tap.stop() }
        }
    }
}

/// A menu item that runs a closure.
final class MenuAction: NSObject {
    private let run: () -> Void

    private init(_ run: @escaping () -> Void) { self.run = run }

    static func item(_ title: String, run: @escaping () -> Void) -> NSMenuItem {
        let target = MenuAction(run)
        let item = NSMenuItem(title: title, action: #selector(fire), keyEquivalent: "")
        item.target = target
        item.representedObject = target
        return item
    }

    @objc private func fire() { run() }
}
