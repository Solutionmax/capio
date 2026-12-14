import AppKit
import AVFoundation
import CapioCore
import ScreenCaptureKit
import SwiftUI

enum Permissions {
    static func microphone() async -> Bool { await ask(.audio) }
    static func camera() async -> Bool { await ask(.video) }

    private static func ask(_ media: AVMediaType) async -> Bool {
        switch AVCaptureDevice.authorizationStatus(for: media) {
        case .authorized: return true
        case .notDetermined: return await AVCaptureDevice.requestAccess(for: media)
        default: return false
        }
    }
}

/// How a recording starts, as set in the ready step.
struct RecordingOptions {
    var mic: MicChoice = .off
    var micMuted = false
    var computer: SystemAudio = .off
    var computerApp = ""
    var computerMuted = false
}

@MainActor
final class RecordingModel: ObservableObject {
    @Published var elapsed: Double = 0
    @Published var bytes: Int64 = 0
    @Published var level: Float = 0
    @Published var computerLevel: Float = 0
    /// Which sources are recorded at all; `micOn` and `computerOn` say whether they are muted.
    @Published var hasMic = true
    @Published var hasComputer = false
    @Published var micOn = true
    @Published var computerOn = true
    @Published var camOn = false
    @Published var paused = false
    @Published var saving = false
    let kind: CaptureKind

    init(kind: CaptureKind) { self.kind = kind }
}

/// One screencast or GIF: red frame, control bar, optional webcam bubble, click rings, then sound mixed in, save and upload.
@MainActor
final class RecordingSession {
    let kind: CaptureKind
    let screen: NSScreen
    /// Display points, top left origin.
    let rect: CGRect
    let model: RecordingModel
    var onTick: ((String) -> Void)?
    var onEnd: (() -> Void)?

    private let library: Library
    private let options: RecordingOptions
    private var recorder: ScreenRecorder?
    /// The stream ended on its own before the start was through.
    private var endedWhileStarting: Error?
    private var frame: NSWindow?
    private var bar: NSPanel?
    private var camera: CameraBubble?
    private var clicks: ClickLayer?
    /// The window numbers the stream's filter lets through, and a count that tells overlapping updates apart.
    private var filtered: Set<Int> = []
    private var pictureRun = 0
    private var clickMonitor: Any?
    private var timer: Timer?
    private var ticks = 0
    private var startedAt = Date()
    private var pausedTotal: Double = 0
    private var pausedSince: Date?
    private let temp: URL
    /// Read once, so a GIF is made at the rate it was recorded at.
    private let gifRate = Prefs.gifRate

    /// `camera` is the webcam bubble from the ready step, already on screen; nil for none.
    init(kind: CaptureKind, screen: NSScreen, rect: CGRect, library: Library, options: RecordingOptions, camera: CameraBubble?) {
        self.kind = kind
        self.screen = screen
        self.rect = rect
        self.library = library
        self.options = options
        self.camera = camera
        model = RecordingModel(kind: kind)
        temp = FileManager.default.temporaryDirectory.appendingPathComponent("capio-\(UUID().uuidString).mp4")
    }

    /// The area in Cocoa screen coordinates.
    private var cocoaRect: NSRect {
        NSRect(x: screen.frame.minX + rect.minX, y: screen.frame.maxY - rect.maxY, width: rect.width, height: rect.height)
    }

    func start() async {
        let micDevice = await microphone()
        model.hasMic = micDevice != nil
        model.micOn = !options.micMuted
        let computer = await computerSource()
        model.computerOn = !options.computerMuted
        if let camera {
            camera.level = .statusBar
            model.camOn = true
        }
        showFrame()
        showBar()
        if Prefs.clickRings { showClickLayer() }
        do {
            try await startRecorder(filter: try await pictureFilter(), micDevice: micDevice, computer: computer)
        } catch {
            fail(error)
        }
    }

    /// The windows of Capio that belong in the video: the webcam bubble and the click rings.
    private var inPicture: [NSWindow] { [camera, clicks].compactMap { $0 } }

    /// The filter for the windows that belong in the picture right now; `filtered` remembers which those were.
    private func pictureFilter() async throws -> SCContentFilter {
        let content = try await Self.content(listing: inPicture)
        guard let id = screen.displayID, let display = content.displays.first(where: { $0.displayID == id }) else {
            throw ScreenRecorder.Failure(errorDescription: "The display went away.")
        }
        // Read after the wait: the bubble can have come or gone in the meantime.
        let shown = inPicture
        filtered = Set(shown.map(\.windowNumber))
        return Self.pictureFilter(display: display, content: content, showing: shown)
    }

    /// What is on screen once the system lists every window in `windows`: one that was put up a moment ago can
    /// still be missing. After half a second the list is taken as it is.
    static func content(listing windows: [NSWindow]) async throws -> SCShareableContent {
        let wanted = windows.map { CGWindowID($0.windowNumber) }
        var content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        for _ in 0..<5 {
            let listed = Set(content.windows.map(\.windowID))
            if wanted.allSatisfy(listed.contains) { break }
            try await Task.sleep(nanoseconds: 100_000_000)
            content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        }
        return content
    }

    /// What the stream sees of a display: nothing of Capio (the control bar, the red frame, a notice, an overlay
    /// that is still closing, a window that opens later), except the windows in `showing`. By app and not by a list
    /// of windows, so it does not depend on which windows the system happened to list at the start.
    static func pictureFilter(display: SCDisplay, content: SCShareableContent, showing: [NSWindow]) -> SCContentFilter {
        let keep = Set(showing.map { CGWindowID($0.windowNumber) })
        let me = content.applications.filter { $0.processID == getpid() }
        let missing = keep.subtracting(content.windows.map(\.windowID)).count
        if missing > 0 { log.error("\(missing) of Capio's windows for the picture are not on screen yet, they stay out of the video") }
        if !me.isEmpty {
            return SCContentFilter(display: display, excludingApplications: me, exceptingWindows: content.windows.filter { keep.contains($0.windowID) })
        }
        // Capio itself is not in the list: leave out its windows one by one.
        log.error("Capio is not among the apps on screen, hiding its windows one by one")
        let own = Set(NSApp.windows.map { CGWindowID($0.windowNumber) }).subtracting(keep)
        return SCContentFilter(display: display, excludingWindows: content.windows.filter { own.contains($0.windowID) })
    }

    /// The webcam bubble came on while recording: it is a new window, and only the windows named in the filter show.
    /// Of several calls that overlap (the camera button twice in a row) only the last one sets the filter.
    private func showInPicture() async {
        guard let recorder else { return }
        pictureRun += 1
        let run = pictureRun
        do {
            let filter = try await pictureFilter()
            guard run == pictureRun else { return }
            try await recorder.update(filter: filter)
        } catch {
            log.error("the picture was not updated: \(error.localizedDescription)")
        }
    }

    /// The recorder itself. A start that fails stops whatever did start (a stream, the one app tap).
    private func startRecorder(filter: SCContentFilter, micDevice: AVCaptureDevice?, computer: ScreenRecorder.Computer) async throws {
        let rec = ScreenRecorder(output: temp)
        rec.onLevel = { [weak model] l in Task { @MainActor in model?.level = l } }
        rec.onComputerLevel = { [weak model] l in Task { @MainActor in model?.computerLevel = l } }
        rec.onStopped = { [weak self] e in Task { @MainActor in self?.streamEnded(e) } }
        // Muted in the ready step: silent from the first buffer on.
        rec.setMicMuted(!model.micOn)
        rec.setComputerMuted(!model.computerOn)
        let computerOK: Bool
        do {
            // A GIF is recorded at full size and scaled when it is made, so its width stays a free choice.
            computerOK = try await rec.start(rect: rect, scale: screen.backingScaleFactor, filter: filter,
                                             micDevice: micDevice?.uniqueID, computer: computer,
                                             fps: kind == .gif ? gifRate : Prefs.videoRate,
                                             size: kind == .gif ? .original : Prefs.videoSize)
        } catch {
            await rec.cancel()
            throw error
        }
        if !computerOK, model.hasComputer {
            model.hasComputer = false
            fitBar()
            Toast.shared.showError("No computer audio", detail: "The computer's sound could not be started. The picture and the microphone are recorded.")
        }
        recorder = rec
        startedAt = Date()
        timer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        tick()
        // The camera button was used while the stream was starting: the filter was made before that.
        if Set(inPicture.map(\.windowNumber)) != filtered { await showInPicture() }
        if let early = endedWhileStarting { streamEnded(early) }
    }

    /// The microphone to record, nil for none (a GIF, Off, or no permission).
    private func microphone() async -> AVCaptureDevice? {
        guard kind == .screencast, options.mic.isOn else { return nil }
        guard await Permissions.microphone() else {
            log.info("no microphone access, recording without it")
            return nil
        }
        return Microphones.device(for: options.mic)
    }

    /// Where the computer's sound comes from. One app that does not run gives none, with a notice.
    private func computerSource() async -> ScreenRecorder.Computer {
        model.hasComputer = false
        guard kind == .screencast else { return .none }
        switch options.computer {
        case .off:
            return .none
        case .all:
            model.hasComputer = true
            return .all
        case .app:
            if let filter = try? await AudioTap.filter(.app, app: options.computerApp, displayID: screen.displayID) {
                model.hasComputer = true
                return .app(filter)
            }
            let name = options.computerApp.isEmpty ? "No app is chosen" : "\(SoundApps.name(of: options.computerApp)) is not running"
            Toast.shared.showError("No computer audio", detail: "\(name), so its sound is not in this recording.")
            return .none
        }
    }

    // MARK: controls

    /// Mutes for this recording only; the choice in Settings stays.
    func toggleMic() {
        model.micOn.toggle()
        recorder?.setMicMuted(!model.micOn)
    }

    func toggleComputer() {
        model.computerOn.toggle()
        recorder?.setComputerMuted(!model.computerOn)
    }

    func toggleCamera() {
        Task { await setCamera(!model.camOn) }
    }

    func togglePause() {
        model.paused.toggle()
        recorder?.setPaused(model.paused)
        if model.paused {
            pausedSince = Date()
        } else if let since = pausedSince {
            pausedTotal += Date().timeIntervalSince(since)
            pausedSince = nil
        }
        tick()
    }

    func stop() { finish(trim: false) }

    /// The scissors: stop, save, and open Trim Video.
    func stopAndTrim() { finish(trim: true) }

    /// Stop, or the stream ended by itself (`early`: display asleep or changed, a stream error). Either way what was
    /// written is saved; only a recording without a single frame is thrown away.
    private func finish(trim: Bool, early: Error? = nil) {
        guard let recorder, !model.saving else { return }
        model.saving = true
        timer?.invalidate()
        tearDown(keepBar: true)
        Task {
            defer { close() }
            do {
                let result = try await recorder.stop()
                if kind == .gif {
                    try await saveGIF(result)
                    if let early { tellLater("The GIF stopped early", "\(early.localizedDescription) What was recorded until then is saved.") }
                } else {
                    let (file, kept, problem) = await withSound(result)
                    library.saveRecording(from: file, kind: .screencast, duration: result.seconds, pixelSize: recorder.pixelSize,
                                          trim: trim && early == nil)
                    var lines: [String] = []
                    if let early { lines.append("\(early.localizedDescription) What was recorded until then is saved.") }
                    if let problem { lines.append(problem + keep(kept)) }
                    if !lines.isEmpty {
                        tellLater(early != nil ? "The recording stopped early" : "The video has no sound", lines.joined(separator: " "))
                    }
                }
            } catch {
                let detail = early.map { "\($0.localizedDescription) " } ?? ""
                Toast.shared.showError(early != nil ? "Recording stopped" : "Recording failed", detail: detail + error.localizedDescription)
            }
        }
    }

    /// A notice after the saved one (which it replaces), for what the user must know about the saved file.
    private func tellLater(_ title: String, _ detail: String) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { Toast.shared.showError(title, detail: detail) }
    }

    /// The recording turned into a GIF; on failure neither the video nor a half GIF stays behind.
    private func saveGIF(_ result: ScreenRecorder.Result) async throws {
        Toast.shared.showWorking("Making your GIF…")
        let gif = temp.deletingPathExtension().appendingPathExtension("gif")
        defer { try? FileManager.default.removeItem(at: temp) }
        do {
            let width = Quality.gifMaxWidth(choice: Prefs.gifWidth, areaPoints: rect.width)
            let size = try await GIFMaker.make(from: temp, to: gif, fps: Double(gifRate), maxWidth: CGFloat(width))
            library.saveRecording(from: gif, kind: .gif, duration: result.seconds, pixelSize: size)
        } catch {
            try? FileManager.default.removeItem(at: gif)
            throw error
        }
    }

    /// Sound files that could not be mixed in go to the captures folder, next to the video, named after it.
    /// Returns where they went, for the notice.
    private func keep(_ sounds: [URL]) -> String {
        let folder = Prefs.folder
        let stem = CaptureNaming.fileName(kind: .screencast, date: Date()) { _ in false }.replacingOccurrences(of: ".mp4", with: "")
        var names: [String] = []
        for url in sounds {
            let part = AudioMerge.isMicrophone(url) ? "microphone" : "computer audio"
            var name = "\(stem) \(part).m4a"
            var n = 2
            while FileManager.default.fileExists(atPath: folder.appendingPathComponent(name).path) {
                name = "\(stem) \(part) (\(n)).m4a"
                n += 1
            }
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try FileManager.default.moveItem(at: url, to: folder.appendingPathComponent(name))
                names.append(name)
            } catch {
                log.error("could not keep \(url.lastPathComponent): \(error.localizedDescription)")
            }
        }
        guard !names.isEmpty else { return " The sound could not be kept either." }
        return " The sound is next to the video in \(Prefs.folderDisplay): " + names.joined(separator: ", ") + "."
    }

    /// The video with its sound mixed into one track. When that fails: the video alone, the sound files to keep,
    /// and what to tell the user.
    private func withSound(_ result: ScreenRecorder.Result) async -> (URL, [URL], String?) {
        guard !result.sounds.isEmpty else { return (temp, [], nil) }
        let mixed = temp.deletingLastPathComponent().appendingPathComponent("capio-\(UUID().uuidString).mp4")
        let notice = Task { @MainActor in
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            if !Task.isCancelled { Toast.shared.showWorking("Adding the sound…") }
        }
        defer { notice.cancel() }
        do {
            try await AudioMerge.merge(video: temp, sounds: result.sounds, into: mixed)
            try? FileManager.default.removeItem(at: temp)
            result.sounds.forEach { try? FileManager.default.removeItem(at: $0) }
            return (mixed, [], nil)
        } catch {
            log.error("mixing the sound failed: \(error.localizedDescription)")
            return (temp, result.sounds, "Mixing the sound into the video failed: \(error.localizedDescription)")
        }
    }

    /// The stream ended by itself: save what is there, like Stop. While starting, the start finishes first.
    private func streamEnded(_ error: Error) {
        guard recorder != nil else { endedWhileStarting = error; return }
        guard !model.saving else { log.info("stream ended while saving: \(error.localizedDescription)"); return }
        log.error("recording stream ended: \(error.localizedDescription)")
        finish(trim: false, early: error)
    }

    /// The recording could not start: nothing to save.
    private func fail(_ error: Error) {
        log.error("recording failed: \(error.localizedDescription)")
        Toast.shared.showError("Recording stopped", detail: error.localizedDescription)
        timer?.invalidate()
        recorder = nil
        close()
    }

    private func tick() {
        let paused = pausedSince.map { Date().timeIntervalSince($0) } ?? 0
        model.elapsed = Date().timeIntervalSince(startedAt) - pausedTotal - paused
        onTick?(CaptureNaming.duration(model.elapsed))
        ticks += 1
        // About once a second: the size from disk, and room for a longer time or size.
        if ticks % 4 == 1, let recorder {
            model.bytes = recorder.bytesWritten()
            fitBar()
        }
    }

    private func setCamera(_ on: Bool) async {
        if on {
            guard await Permissions.camera() else {
                Toast.shared.showError("No camera access", detail: "Allow Capio in System Settings, Privacy & Security, Camera.")
                return
            }
            camera = CameraBubble(frame: CameraBubble.frame(in: cocoaRect))
            camera?.orderFrontRegardless()
            await showInPicture()
        } else {
            camera?.shutDown()
            camera = nil
        }
        model.camOn = camera != nil
        UserDefaults.standard.set(model.camOn, forKey: Prefs.Key.camOn)
    }

    // MARK: windows

    private func showFrame() {
        let w = NSWindow(contentRect: cocoaRect.insetBy(dx: -4, dy: -4), styleMask: .borderless, backing: .buffered, defer: false)
        w.isOpaque = false
        w.backgroundColor = .clear
        w.ignoresMouseEvents = true
        w.hasShadow = false
        w.level = .statusBar
        w.isReleasedWhenClosed = false
        w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        w.contentView = RedFrame()
        w.orderFrontRegardless()
        frame = w
    }

    private func showBar() {
        let host = NSHostingView(rootView: RecordingBar(model: model, mic: { [weak self] in self?.toggleMic() },
                                                        camera: { [weak self] in self?.toggleCamera() },
                                                        pause: { [weak self] in self?.togglePause() },
                                                        stop: { [weak self] in self?.stop() },
                                                        computer: { [weak self] in self?.toggleComputer() },
                                                        trim: { [weak self] in self?.stopAndTrim() }))
        let size = host.fittingSize
        let local = SelectionMath.barOrigin(selection: rect, barSize: size, bounds: CGRect(origin: .zero, size: screen.frame.size))
        let origin = NSPoint(x: screen.frame.minX + local.x, y: screen.frame.maxY - local.y - size.height)
        let p = NSPanel(contentRect: NSRect(origin: origin, size: size), styleMask: [.borderless, .nonactivatingPanel],
                        backing: .buffered, defer: false)
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.level = NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1)
        p.isMovableByWindowBackground = true
        p.isReleasedWhenClosed = false
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        p.contentView = host
        p.orderFrontRegardless()
        bar = p
    }

    /// Keeps the bar as wide as its content (the time and size grow, a source can drop out), centred where it was.
    private func fitBar() {
        guard let bar, let host = bar.contentView else { return }
        let want = host.fittingSize
        guard abs(want.width - bar.frame.width) > 0.5 else { return }
        let f = bar.frame
        bar.setFrame(NSRect(x: f.midX - want.width / 2, y: f.minY, width: want.width, height: f.height), display: true)
    }

    private func showClickLayer() {
        let layer = ClickLayer(frame: cocoaRect)
        layer.orderFrontRegardless()
        clicks = layer
        clickMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            let p = NSEvent.mouseLocation
            MainActor.assumeIsolated {
                guard let self, let clicks = self.clicks, clicks.frame.contains(p) else { return }
                clicks.ring(at: NSPoint(x: p.x - clicks.frame.minX, y: p.y - clicks.frame.minY))
            }
        }
    }

    private func tearDown(keepBar: Bool) {
        if let clickMonitor { NSEvent.removeMonitor(clickMonitor) }
        clickMonitor = nil
        frame?.orderOut(nil)
        clicks?.orderOut(nil)
        camera?.shutDown()
        camera = nil
        if !keepBar { bar?.orderOut(nil) }
    }

    private func close() {
        tearDown(keepBar: false)
        frame = nil
        clicks = nil
        bar = nil
        onEnd?()
        onEnd = nil
    }
}

/// The red border around the recorded area. Drawn just outside it, so it never ends up in the video.
final class RedFrame: NSView {
    override func draw(_ dirtyRect: NSRect) {
        let r = bounds.insetBy(dx: 2, dy: 2)
        NSGraphicsContext.saveGraphicsState()
        let glow = NSShadow()
        glow.shadowBlurRadius = 8
        glow.shadowColor = NSColor.systemRed.withAlphaComponent(0.6)
        glow.set()
        NSColor.systemRed.setStroke()
        let path = NSBezierPath(rect: r)
        path.lineWidth = 2
        path.stroke()
        NSGraphicsContext.restoreGraphicsState()
    }
}

/// Transparent, click-through layer over the area; a ring grows where you click (it is in the video).
final class ClickLayer: NSPanel {
    init(frame: NSRect) {
        super.init(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        level = .statusBar
        isReleasedWhenClosed = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        contentView = NSView(frame: NSRect(origin: .zero, size: frame.size))
        contentView?.wantsLayer = true
    }

    func ring(at p: NSPoint) {
        guard let host = contentView?.layer else { return }
        let ring = CAShapeLayer()
        ring.path = CGPath(ellipseIn: CGRect(x: -22, y: -22, width: 44, height: 44), transform: nil)
        ring.position = p
        ring.fillColor = Theme.accent.withAlphaComponent(0.25).cgColor
        ring.strokeColor = Theme.accent.cgColor
        ring.lineWidth = 2.5
        host.addSublayer(ring)
        let grow = CABasicAnimation(keyPath: "transform.scale")
        grow.fromValue = 0.3
        grow.toValue = 1.2
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 1
        fade.toValue = 0
        let group = CAAnimationGroup()
        group.animations = [grow, fade]
        group.duration = 0.6
        group.timingFunction = CAMediaTimingFunction(controlPoints: 0.16, 1, 0.3, 1)
        ring.opacity = 0
        ring.add(group, forKey: "ring")
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) { ring.removeFromSuperlayer() }
    }
}

/// Round webcam preview, movable, recorded with the screen.
final class CameraBubble: NSPanel {
    private let session = AVCaptureSession()
    /// Start and stop in order, so the camera light cannot stay on after the bubble is gone.
    private let control = DispatchQueue(label: "net.solutionmax.capio.camera")
    /// Shown when the camera gives no picture, so the bubble does not just stay black.
    private let note = NSTextField(wrappingLabelWithString: "No picture from this camera")
    private var watch: FrameWatch?
    private var hasPicture = false
    /// How long a camera gets to give its first frame.
    static let patience: TimeInterval = 2

    init(frame: NSRect, device: AVCaptureDevice? = Cameras.device()) {
        super.init(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        level = .statusBar
        isMovableByWindowBackground = true
        isReleasedWhenClosed = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        let view = NSView(frame: NSRect(origin: .zero, size: frame.size))
        view.wantsLayer = true
        view.layer?.cornerRadius = frame.width / 2
        view.layer?.masksToBounds = true
        view.layer?.borderWidth = 3
        view.layer?.borderColor = NSColor.white.cgColor
        view.layer?.backgroundColor = NSColor.black.cgColor
        if let device, let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) {
            session.addInput(input)
            let preview = AVCaptureVideoPreviewLayer(session: session)
            preview.videoGravity = .resizeAspectFill
            preview.frame = view.bounds
            preview.connection?.automaticallyAdjustsVideoMirroring = false
            preview.connection?.isVideoMirrored = true
            view.layer?.insertSublayer(preview, at: 0)
            // Only there to see the first frame arrive; the preview layer draws the picture.
            let output = AVCaptureVideoDataOutput()
            output.alwaysDiscardsLateVideoFrames = true
            let watch = FrameWatch { [weak self, weak output] in
                output?.setSampleBufferDelegate(nil, queue: nil)
                DispatchQueue.main.async { self?.gotPicture() }
            }
            output.setSampleBufferDelegate(watch, queue: control)
            if session.canAddOutput(output) { session.addOutput(output) }
            self.watch = watch
            let s = session
            control.async { s.startRunning() }
        }
        note.font = .systemFont(ofSize: 11, weight: .semibold)
        note.textColor = .white
        note.alignment = .center
        note.isHidden = true
        note.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(note)
        NSLayoutConstraint.activate([note.centerXAnchor.constraint(equalTo: view.centerXAnchor),
                                     note.centerYAnchor.constraint(equalTo: view.centerYAnchor),
                                     note.widthAnchor.constraint(lessThanOrEqualTo: view.widthAnchor, constant: -28)])
        contentView = view
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.patience) { [weak self] in
            guard let self, !self.hasPicture else { return }
            self.note.isHidden = false
        }
    }

    private func gotPicture() {
        hasPicture = true
        note.isHidden = true
    }

    /// Where the bubble goes in an area (Cocoa screen coordinates): the bottom right corner, at most 150 points.
    static func frame(in area: NSRect) -> NSRect {
        let size: CGFloat = min(150, area.width / 3, area.height / 2)
        return NSRect(x: area.maxX - size - 14, y: area.minY + 14, width: size, height: size)
    }

    func shutDown() {
        let s = session
        control.async { s.stopRunning() }
        orderOut(nil)
    }
}

/// Tells once that a camera delivered a frame.
private final class FrameWatch: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
    private var onFirst: (() -> Void)?

    init(onFirst: @escaping @Sendable () -> Void) { self.onFirst = onFirst }

    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        onFirst?()
        onFirst = nil
    }
}
