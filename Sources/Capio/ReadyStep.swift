import AppKit
import CapioCore

/// Setting up a video or GIF: the sources in the bar with their levels, the webcam bubble, and the countdown. The overlay
/// lies over the live screen and the area can still move and change size. Then `onGo` hands over to a `RecordingSession`.
@MainActor
final class ReadyStep {
    let kind: CaptureKind
    let window: OverlayWindow
    let bar: Bar
    let model: ReadyModel
    /// The countdown starts (true) or stops (false): the overlays let clicks through while it runs.
    var onCountdown: ((Bool) -> Void)?
    var onGo: ((ReadyStep) -> Void)?

    private var countdown: CountdownView?
    private var countdownStart: Date?
    private var ticker: Ticker?
    private var keys: CountdownKeys?
    private var micMeter: MicMeter?
    private var tap: AudioTap?
    private let tapQueue = DispatchQueue(label: "net.solutionmax.capio.readytap")
    /// Bumped whenever a meter is stopped, so one that is still starting knows it is not wanted any more.
    private var micRun = 0
    private var tapRun = 0
    private(set) var camera: CameraBubble?
    /// What a press on a source that is off turns on.
    private var lastMic: MicChoice
    private var lastComputer: SystemAudio
    private var lastKeys: KeysChoice
    private var isDone = false

    init(kind: CaptureKind, window: OverlayWindow, bar: Bar) {
        self.kind = kind
        self.window = window
        self.bar = bar
        let mic = Prefs.micChoice, computer = Prefs.systemAudio
        lastMic = mic.isOn ? mic : .systemDefault
        lastComputer = computer == .off ? .all : computer
        let keys = Prefs.showKeys
        lastKeys = keys == .off ? .shortcuts : keys
        model = ReadyModel(kind: kind, mic: mic, computer: computer, countdown: Prefs.countdown, keys: KeysOverlay.isAllowed ? keys : .off)
        model.actions = ReadyActions(toggleMic: { [weak self] in self?.toggleMic() }, toggleComputer: { [weak self] in self?.toggleComputer() },
                                     toggleCamera: { [weak self] in self?.toggleCamera() }, toggleKeys: { [weak self] in self?.toggleKeys() }, chooseMic: { [weak self] in self?.chooseMic($0) },
                                     chooseComputer: { [weak self] in self?.chooseComputer($0) }, chooseCamera: { [weak self] in self?.chooseCamera($0) },
                                     chooseKeys: { [weak self] in self?.chooseKeys($0) }, chooseCountdown: { [weak self] in self?.chooseCountdown($0) })
        if keys != .off, model.keys == .off { model.keysNote = Self.keysNote } // it was allowed before
        bar.model.ready = model
    }

    var selection: CGRect? { window.canvas.selection }
    var isCounting: Bool { countdownStart != nil }

    func begin() {
        guard kind == .screencast else { return }
        startMicMeter()
        startComputerMeter()
        if Prefs.camOn { Task { await setCamera(true) } }
    }

    /// Return and the red button: the countdown, straight away when it is off, or now when it is running.
    func go() {
        guard !isDone, selection != nil else { return }
        guard model.countdown > 0, !isCounting else { start(); return }
        let view = CountdownView(frame: .zero)
        view.selection = selection ?? .zero
        view.radius = window.canvas.shown.corner
        view.number = model.countdown
        window.canvas.isCounting = true
        window.root.countdown = view
        countdown = view
        bar.model.set(stage: .counting)
        onCountdown?(true)
        keys = CountdownKeys(onReturn: { [weak self] in self?.go() }, onEscape: { [weak self] in self?.stopCountdown() })
        countdownStart = Date()
        let ticker = Ticker { [weak self] _ in self?.count() ?? false }
        ticker.run(in: window.root)
        self.ticker = ticker
    }

    /// Esc or Cancel while counting down: back to setting up.
    func stopCountdown() {
        guard isCounting else { return }
        endCountdown()
        onCountdown?(false)
        window.canvas.isCounting = false
        bar.model.set(stage: .choosing)
        refocus()
    }

    /// What the recording starts with.
    func options() -> RecordingOptions {
        RecordingOptions(mic: model.mic, micMuted: model.micMuted, computer: kind == .gif ? .off : model.computer,
                         computerApp: Prefs.systemAudioApp, computerMuted: model.computerMuted, keys: model.keys)
    }

    /// The webcam bubble goes on into the recording, without a restart.
    func takeCamera() -> CameraBubble? {
        defer { camera = nil }
        return camera
    }

    /// Everything off; the bubble too, unless it was taken.
    func shutDown() {
        isDone = true
        endCountdown()
        stopMeters()
        camera?.shutDown()
        camera = nil
    }

    // MARK: countdown

    private func count() -> Bool {
        guard let start = countdownStart, let countdown else { return false }
        let gone = Date().timeIntervalSince(start), now = Countdown.state(total: model.countdown, elapsed: gone)
        if now.done { self.start(); return false }
        countdown.show(number: now.number, second: now.progress, all: gone / Double(model.countdown))
        return true
    }

    private func endCountdown() {
        ticker?.stop()
        ticker = nil
        keys?.release()
        keys = nil
        countdownStart = nil
        countdown = nil
        window.root.countdown = nil
    }

    private func start() {
        guard !isDone, selection != nil else { return }
        isDone = true
        endCountdown()
        stopMeters()
        onGo?(self)
    }

    // MARK: sources

    /// The bar moves along when a source gets wider or narrower.
    private func change(_ body: () -> Void) {
        bar.model.change(body)
        refocus()
    }

    /// A click in the bar must not take the keyboard from the selection (Return, Esc, arrows).
    private func refocus() {
        guard !isDone else { return }
        window.makeKey()
        window.makeFirstResponder(window.canvas)
    }

    private func toggleMic() {
        if model.mic.isOn { change { model.micMuted.toggle() } } else { setMic(lastMic) }
        if !model.micOn { camera?.hear(0) }
    }

    private func setMic(_ choice: MicChoice) {
        if choice.isOn { lastMic = choice }
        Prefs.micChoice = choice
        change { model.mic = choice; model.micMuted = false }
        startMicMeter()
    }

    private func toggleComputer() {
        if model.computer != .off { change { model.computerMuted.toggle() } } else { setComputer(lastComputer) }
    }

    private func setComputer(_ choice: SystemAudio, app: String? = nil) {
        if choice != .off { lastComputer = choice }
        if let app { Prefs.defaults.set(app, forKey: Prefs.Key.systemAudioApp) }
        Prefs.defaults.set(choice.rawValue, forKey: Prefs.Key.systemAudio)
        change { model.computer = choice; model.computerMuted = false }
        startComputerMeter()
    }

    private func toggleCamera() { Task { await setCamera(!model.camOn) } }

    private func chooseMic(_ at: NSPoint) {
        let menu = BarMenu()
        for (name, choice) in [("System default", MicChoice.systemDefault)] + Microphones.all().map({ ($0.name, .device($0.id)) }) {
            menu.add(name, isOn: choice == model.mic) { [weak self] in self?.setMic(choice) }
        }
        menu.add("Off", isOn: !model.mic.isOn) { [weak self] in self?.setMic(.off) }
        menu.open(above: at)
        refocus()
    }

    private func chooseComputer(_ at: NSPoint) {
        let menu = BarMenu()
        menu.add("All apps", isOn: model.computer == .all) { [weak self] in self?.setComputer(.all) }
        for app in SoundApps.running() {
            menu.add(app.name, icon: app.icon, isOn: model.computer == .app && Prefs.systemAudioApp == app.id) { [weak self] in self?.setComputer(.app, app: app.id) }
        }
        menu.add("Off", isOn: model.computer == .off) { [weak self] in self?.setComputer(.off) }
        menu.open(above: at)
        refocus()
    }

    /// Picking a camera turns the webcam on.
    private func chooseCamera(_ at: NSPoint) {
        let menu = BarMenu(), current = model.camOn ? Cameras.device()?.uniqueID : nil
        for cam in Cameras.all() { menu.add(cam.name, isOn: cam.id == current) { [weak self] in self?.useCamera(cam.id) } }
        menu.add("Off", isOn: !model.camOn) { [weak self] in Task { await self?.setCamera(false) } }
        menu.open(above: at)
        refocus()
    }

    /// Another camera: remembered for next time, and the bubble switches at once.
    private func useCamera(_ id: String) {
        // The camera that is on already: nothing to switch, the bubble stays as it is.
        let same = model.camOn && Cameras.device()?.uniqueID == id
        Prefs.camDevice = id
        guard !same else { return }
        Task {
            await setCamera(false)
            await setCamera(true)
        }
    }

    // MARK: keys

    private static let keysNote = "Capio needs Accessibility to see your keys. Press the arrow to allow it."

    private func toggleKeys() { setKeys(model.keys == .off ? lastKeys : .off) }

    /// Without the permission it stays off, and says what is needed.
    private func setKeys(_ choice: KeysChoice) {
        if choice != .off { lastKeys = choice }
        let isMissing = choice != .off && !KeysOverlay.isAllowed
        if !isMissing { Prefs.defaults.set(choice.rawValue, forKey: Prefs.Key.showKeys) }
        change {
            model.keys = isMissing ? .off : choice
            model.keysNote = isMissing ? Self.keysNote : nil
        }
    }

    private func chooseKeys(_ at: NSPoint) {
        let menu = BarMenu()
        for choice in [KeysChoice.shortcuts, .all, .off] { menu.add(choice.title, isOn: choice == model.keys) { [weak self] in self?.setKeys(choice) } }
        if !KeysOverlay.isAllowed {
            // The overlay lies over System Settings: this stops choosing.
            menu.add("Allow in System Settings…", isOn: false) { [weak self] in
                self?.bar.model.onBack?()
                PageScroll.ask()
            }
        }
        menu.open(above: at)
        refocus()
    }

    private func chooseCountdown(_ at: NSPoint) {
        let menu = BarMenu()
        for s in Countdown.choices {
            menu.add(s == 0 ? "No countdown" : "\(s) seconds", isOn: s == model.countdown) { [weak self] in
                Prefs.countdown = s
                self?.change { self?.model.countdown = s }
            }
        }
        menu.open(above: at)
        refocus()
    }

    // MARK: webcam

    private func setCamera(_ on: Bool) async {
        if on {
            guard await Permissions.camera() else {
                model.camNote = "No camera access. Allow Capio in System Settings, Privacy & Security, Camera."
                return
            }
            guard !isDone, camera == nil else { return }
            guard let device = Cameras.device() else { model.camNote = "There is no camera."; return }
            show(CameraFeed(device: device))
        } else {
            show(nil)
        }
        Prefs.defaults.set(model.camOn, forKey: Prefs.Key.camOn)
    }

    /// The bubble in the area and the small picture in the bar, or none.
    func show(_ feed: CameraFeed?) {
        camera?.shutDown()
        camera = nil
        if let feed, let selection {
            let bubble = CameraBubble(area: window.cocoa(selection), feed: feed)
            bubble.onClose = { [weak self] in Task { await self?.setCamera(false) } }
            if !isAside { bubble.show(level: bar.panel.level) }
            camera = bubble
        }
        change {
            model.camNote = nil
            model.camera = camera?.feed
            model.camOn = camera != nil
        }
    }

    private var isAside = false

    /// A new area is being drawn: the webcam waits until it is there.
    func stepAside(_ on: Bool) {
        guard on != isAside else { return }
        isAside = on
        if on { camera?.hide() } else { selectionMoved(); camera?.show(level: bar.panel.level) }
    }

    func selectionMoved() {
        guard let selection else { return }
        camera?.follow(window.cocoa(selection))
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
        Task { [self] in
            guard await Permissions.microphone() else {
                if run == micRun { model.micNote = "No microphone access. Allow Capio in System Settings, Privacy & Security, Microphone." }
                return
            }
            guard run == micRun, let device = Microphones.device(for: choice), let meter = MicMeter(device: device) else { return }
            meter.onLevel = { [weak self] l in Task { @MainActor in self?.hear(l) } }
            meter.start()
            micMeter = meter
        }
    }

    private func hear(_ level: Float) {
        guard !isDone, model.micOn else { return }
        model.micLevel = level
        camera?.hear(level)
    }

    /// Computer sound is only listened to so that a problem shows before the recording: an app that is not there, no access.
    private func startComputerMeter() {
        tapRun += 1
        let run = tapRun
        model.computerNote = nil
        if let tap { self.tap = nil; Task { await tap.stop() } }
        guard model.computer != .off else { return }
        let mode = model.computer, app = Prefs.systemAudioApp, display = window.canvas.frozen.screen.displayID
        Task {
            do {
                guard let filter = try await AudioTap.filter(mode, app: app, displayID: display) else {
                    if run == tapRun {
                        model.computerNote = app.isEmpty ? "No app is chosen. Press the arrow to choose one."
                            : "\(SoundApps.name(of: app)) is not running, so there is no sound to record."
                    }
                    return
                }
                guard run == tapRun else { return }
                let tap = AudioTap()
                try await tap.start(filter: filter, queue: tapQueue)
                guard run == tapRun else { await tap.stop(); return }
                self.tap = tap
            } catch {
                log.error("computer sound before recording: \(error.localizedDescription)")
                if run == tapRun { model.computerNote = "Could not listen before recording (\(error.localizedDescription)). The sound is still recorded." }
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

/// A menu of the bar: dark like the bar, above the button it belongs to, a check in front of what is picked.
@MainActor
final class BarMenu {
    private let menu = NSMenu()

    init() {
        menu.appearance = NSAppearance(named: .darkAqua)
        menu.font = .systemFont(ofSize: 14, weight: .medium)
        menu.minimumWidth = 214
    }

    func add(_ title: String, icon: NSImage? = nil, isOn: Bool, run: @escaping () -> Void) {
        let item = MenuAction.item(title, run: run)
        item.image = icon
        item.state = isOn ? .on : .off
        menu.addItem(item)
    }

    /// Returns when it is closed.
    func open(above p: NSPoint) {
        menu.popUp(positioning: nil, at: NSPoint(x: p.x, y: p.y + menu.size.height + 10), in: nil)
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
