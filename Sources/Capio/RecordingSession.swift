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
    var keys: KeysChoice = .off
}

/// One video or GIF: the red edge round the area, the bar that came along from choosing, the webcam bubble and the click
/// rings; then the sound mixed in, the film strip to cut it, save and upload.
@MainActor
final class RecordingSession {
    let kind: CaptureKind
    let screen: NSScreen
    /// Display points, top left origin.
    let rect: CGRect
    /// The corners of the red edge: those of the selection.
    private let radius: CGFloat
    let model: RecordingModel
    var onTick: ((String) -> Void)?
    /// Nothing is recorded any more; the film strip can still be there.
    var onStop: (() -> Void)?
    /// Saved, thrown away or failed: all done.
    var onEnd: (() -> Void)?

    private let library: Library
    private let options: RecordingOptions
    private var recorder: ScreenRecorder?
    /// The stream ended on its own before the start was through.
    private var endedWhileStarting: Error?
    private var frame: NSWindow?
    private let bar: Bar
    /// When the pointer was last near the bar: a while after that only the time stays.
    private var nearAt = Date()
    private static let miniAfter: TimeInterval = 2.6
    private var camera: CameraBubble?
    private(set) var clicks: ClickWatch?
    private var keys: KeysOverlay?
    /// The window numbers the stream's filter lets through, and a count that tells overlapping updates apart.
    private var filtered: Set<Int> = []
    private var pictureRun = 0
    private var timer: Timer?
    private var ticks = 0
    private var startedAt = Date()
    private var pausedTotal: Double = 0
    private var pausedSince: Date?
    private let temp: URL
    /// The whole recording as it is now: `temp`, or the one with its sound mixed in.
    private var unsaved: URL?
    /// Read once, so a GIF is made at the rate it was recorded at.
    private let gifRate = Prefs.gifRate
    private var isSaving = false
    private var isQuitting = false

    /// `bar` is the one from choosing, still on screen. `camera` is the webcam bubble from the ready step, already on screen; nil for none.
    init(kind: CaptureKind, screen: NSScreen, rect: CGRect, radius: CGFloat, library: Library, options: RecordingOptions, bar: Bar, camera: CameraBubble?) {
        self.radius = radius
        self.kind = kind
        self.screen = screen
        self.rect = rect
        self.library = library
        self.options = options
        self.bar = bar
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
        model.camera = camera?.feed
        model.camOn = camera != nil
        camera?.onClose = { [weak self] in self?.closeCamera() }
        showFrame()
        camera?.show(level: .statusBar)
        showBar()
        clicks = ClickWatch(area: cocoaRect, hasRings: Prefs.clickRings) { [weak bar] in bar?.isNear($0) ?? false }
        if options.keys != .off { showKeys() }
        do {
            try await startRecorder(filter: try await pictureFilter(), micDevice: micDevice, computer: computer)
        } catch {
            fail(error)
        }
    }

    /// The windows of Capio that belong in the video: the webcam bubble, the click rings and the keys.
    private var inPicture: [NSWindow] { [camera, clicks?.rings, keys?.panel].compactMap { $0 } }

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
        rec.onLevel = { [weak self] l in Task { @MainActor in self?.hear(l) } }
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
            bar.model.change { model.hasComputer = false }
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
        if isQuitting { stop() } // asked while it was starting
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

    private func hear(_ level: Float) {
        model.hear(level)
        camera?.hear(model.level)
    }

    /// Mutes for this recording only; the choice in Settings stays.
    private func toggleMic() {
        bar.model.change { model.micOn.toggle() }
        recorder?.setMicMuted(!model.micOn)
        hear(0)
    }

    private func toggleComputer() {
        bar.model.change { model.computerOn.toggle() }
        recorder?.setComputerMuted(!model.computerOn)
    }

    private func toggleCamera() {
        Task { await setCamera(!model.camOn) }
    }

    private func closeCamera() {
        Task { await setCamera(false) }
    }

    private func togglePause() {
        model.paused.toggle()
        recorder?.setPaused(model.paused)
        keys?.isPaused = model.paused
        if model.paused {
            pausedSince = Date()
        } else if let since = pausedSince {
            pausedTotal += Date().timeIntervalSince(since)
            pausedSince = nil
        }
        tick()
    }

    /// Stop, or the stream ended by itself (`early`: display asleep or changed, a stream error). Either way what was
    /// written is saved; only a recording without a single frame is thrown away.
    func stop(early: Error? = nil) {
        guard let recorder, !isSaving else { return }
        let log = clicks?.log
        endPicture()
        bar.model.set(stage: .saving)
        Task {
            do {
                unsaved = temp
                let result = try await recorder.stop()
                let (file, kept, problem) = kind == .gif ? (temp, [], nil) : await withSound(result)
                unsaved = file
                var lines: [String] = []
                if let early { lines.append("\(early.localizedDescription) What was recorded until then is saved.") }
                if let problem { lines.append(problem + keep(kept)) }
                let later = lines.isEmpty ? nil : (early != nil ? "The recording stopped early" : "The video has no sound", lines.joined(separator: " "))
                bar.hide()
                // Something went wrong: save it first, cutting can wait.
                if early != nil || isQuitting { await save(file, seconds: result.seconds, cut: nil, tell: later) } else { trim(file, seconds: result.seconds, zoom: zoom(log, in: result), tell: later) }
            } catch {
                let detail = early.map { "\($0.localizedDescription) " } ?? ""
                Toast.shared.showError(early != nil ? "Recording stopped" : "Recording failed", detail: detail + error.localizedDescription)
                close()
            }
        }
    }

    /// Capio quits: saved as it is, nobody is there to cut it.
    func finishForQuit() {
        isQuitting = true
        stop()
    }

    /// The trash button: the file goes to the Trash, not away for ever, in case of a slip.
    private func discard() {
        guard let recorder, !isSaving else { return }
        endPicture()
        bar.hide()
        Task {
            if let result = try? await recorder.stop() { result.sounds.forEach { try? FileManager.default.removeItem(at: $0) } }
            throwAway(temp)
            close()
        }
    }

    private func throwAway(_ file: URL) {
        // A check run leaves nothing in the Trash of whoever uses this Mac.
        guard Prefs.dataDir == nil else { try? FileManager.default.removeItem(at: file); return }
        let name = CaptureNaming.fileName(kind: .screencast, date: Date()) { _ in false }, named = file.deletingLastPathComponent().appendingPathComponent(name)
        do {
            try? FileManager.default.removeItem(at: named)
            try FileManager.default.moveItem(at: file, to: named)
            try FileManager.default.trashItem(at: named, resultingItemURL: nil)
        } catch {
            log.error("could not move the recording to the Trash: \(error.localizedDescription)")
            library.rescue(FileManager.default.fileExists(atPath: named.path) ? named : file, title: "Could not move it to the Trash", why: error)
        }
    }

    /// Everything that belongs to recording goes from the screen, except the bar.
    private func endPicture() {
        isSaving = true
        timer?.invalidate()
        tearDown()
        onStop?()
        onStop = nil
    }

    /// The way the picture can go to the clicks; nil when there were none.
    private func zoom(_ log: ClickLog?, in result: ScreenRecorder.Result) -> VideoZoom? {
        let path = ZoomPath(clicks: log?.clicks(on: result.timeline, from: result.first) ?? [], duration: result.seconds)
        guard !path.isEmpty, let recorder else { return nil }
        return VideoZoom(path: path, rate: kind == .gif ? gifRate : recorder.rate, isOn: Prefs.autoZoom)
    }

    /// The film strip where the bar was: what to keep, or nothing at all.
    private func trim(_ file: URL, seconds: Double, zoom: VideoZoom?, tell: (String, String)?) {
        TrimStrip.show(video: file, area: cocoaRect, screen: screen, zoom: zoom) { [self] result in
            switch result {
            case .keep(let range): Task { await save(file, seconds: seconds, cut: range, zoom: zoom, tell: tell) }
            case .delete: throwAway(file); close()
            }
        }
    }

    private func save(_ file: URL, seconds: Double, cut: ClosedRange<Double>?, zoom: VideoZoom? = nil, tell: (String, String)?) async {
        defer { close() }
        var seconds = seconds, problem = tell, range = cut.map { TrimRange(start: $0.lowerBound, end: $0.upperBound) }
        // Without a movement in what stays, everything goes as if there is no zoom: no frame is made again.
        let zoom = zoom.flatMap { $0.isOn && !$0.path.isStill(from: range?.start ?? 0, to: range?.end ?? seconds) ? $0 : nil }
        if let zoom, kind == .screencast {
            Toast.shared.showWorking("Zooming to your clicks…")
            do {
                seconds = try await VideoTrimmer.trim(file, to: range, zoom: zoom).duration
                range = nil
            } catch {
                log.error("zoom failed: \(error.localizedDescription)")
                problem = ("The video has no zoom", "\(error.localizedDescription) It is saved without it.")
            }
        }
        /// False when it could not be cut: all of it stays then.
        func shorten() async -> Bool {
            guard let part = range else { return true }
            range = nil
            do { seconds = try await VideoTrimmer.trim(file, to: part).duration; return true } catch {
                problem = ("The video could not be cut", "\(error.localizedDescription) All of it is saved.")
                return false
            }
        }
        // A GIF with a zoom is cut while it is made.
        if kind == .screencast || zoom == nil { _ = await shorten() }
        // When the folder refuses it, that notice must stay.
        if kind == .gif {
            do {
                if try await saveGIF(file, seconds: seconds, range: range, zoom: zoom), let problem { tellLater(problem.0, problem.1) }
                return
            } catch {
                // What was cut off is not in the video either.
                let isCut = await shorten()
                problem = ("Could not make the GIF", "\(error.localizedDescription) The recording is saved as a video instead.\(isCut ? "" : " It could not be cut: all of it is in there.")")
            }
        }
        let isSaved = library.saveRecording(from: file, kind: .screencast, duration: seconds, pixelSize: recorder?.pixelSize ?? (0, 0))
        if isSaved, let problem { tellLater(problem.0, problem.1) }
    }

    /// A notice after the saved one (which it replaces), for what the user must know about the saved file.
    private func tellLater(_ title: String, _ detail: String) {
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { Toast.shared.showError(title, detail: detail) }
    }

    /// The recording turned into a GIF, and whether that is saved. It throws when there is no GIF; the video is still there.
    private func saveGIF(_ file: URL, seconds: Double, range: TrimRange?, zoom: VideoZoom?) async throws -> Bool {
        Toast.shared.showWorking("Making your GIF…")
        let gif = temp.deletingPathExtension().appendingPathExtension("gif")
        do {
            let width = Quality.gifMaxWidth(choice: Prefs.gifWidth, areaPoints: rect.width)
            let size = try await GIFMaker.make(from: file, to: gif, fps: Double(gifRate), maxWidth: CGFloat(width), range: range, zoom: zoom)
            let isSaved = library.saveRecording(from: gif, kind: .gif, duration: range?.length ?? seconds, pixelSize: size)
            try? FileManager.default.removeItem(at: file)
            return isSaved
        } catch {
            log.error("GIF failed: \(error.localizedDescription)")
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
        guard !isSaving else { log.info("stream ended while saving: \(error.localizedDescription)"); return }
        log.error("recording stream ended: \(error.localizedDescription)")
        stop(early: error)
    }

    /// The recording could not start: nothing to save.
    private func fail(_ error: Error) {
        log.error("recording failed: \(error.localizedDescription)")
        Toast.shared.showError("Recording stopped", detail: error.localizedDescription)
        timer?.invalidate()
        recorder = nil
        tearDown()
        bar.hide()
        onStop?()
        onStop = nil
        close()
    }

    private func tick() {
        let paused = pausedSince.map { Date().timeIntervalSince($0) } ?? 0
        model.elapsed = Date().timeIntervalSince(startedAt) - pausedTotal - paused
        onTick?(CaptureNaming.duration(model.elapsed))
        ticks += 1
        // About once a second: the size from disk.
        if ticks % 4 == 1, let recorder { model.bytes = recorder.bytesWritten() }
    }

    private func setCamera(_ on: Bool) async {
        if on {
            guard await Permissions.camera() else {
                Toast.shared.showError("No camera access", detail: "Allow Capio in System Settings, Privacy & Security, Camera.")
                return
            }
            guard camera == nil, !isSaving, let device = Cameras.device() else { return }
            let bubble = CameraBubble(area: cocoaRect, feed: CameraFeed(device: device))
            bubble.onClose = { [weak self] in self?.closeCamera() }
            bubble.show(level: .statusBar)
            camera = bubble
            await showInPicture()
        } else {
            camera?.shutDown()
            camera = nil
        }
        bar.model.change {
            model.camera = camera?.feed
            model.camOn = camera != nil
        }
        Prefs.defaults.set(model.camOn, forKey: Prefs.Key.camOn)
    }

    // MARK: windows

    /// Over the whole screen: a little dark round the area, and a red edge.
    private func showFrame() {
        let w = RecordingEdge(screen: screen.frame, area: rect, radius: radius)
        w.show()
        frame = w
    }

    /// The bar from choosing gets the time, the sources and Stop, and stays where it is.
    private func showBar() {
        model.actions = RecordingActions(mic: { [weak self] in self?.toggleMic() }, computer: { [weak self] in self?.toggleComputer() },
                                         camera: { [weak self] in self?.toggleCamera() }, pause: { [weak self] in self?.togglePause() },
                                         discard: { [weak self] in self?.discard() }, stop: { [weak self] in self?.stop() })
        bar.model.recording = model
        bar.model.set(stage: .recording)
        nearAt = Date()
        bar.onPointer = { [weak self] in self?.pointer(at: $0) }
    }

    /// Out of your way: some seconds after the pointer left the bar only the time stays, and the rest comes back when it is near.
    private func pointer(at p: NSPoint) {
        guard !isSaving else { return }
        if model.paused || bar.isNear(p, 70) { nearAt = Date() }
        let isMini = Date().timeIntervalSince(nearAt) > Self.miniAfter
        if isMini != bar.model.isMini { bar.model.set(mini: isMini) }
    }

    /// The keys are only there when macOS lets Capio see them; without that the recording goes on.
    private func showKeys() {
        guard KeysOverlay.isAllowed else {
            Toast.shared.showError("Your keys are not in this video", detail: "Allow Capio in System Settings, Privacy & Security, Accessibility.")
            return
        }
        let overlay = KeysOverlay(area: cocoaRect, choice: options.keys)
        overlay.listen()
        keys = overlay
    }

    private func tearDown() {
        bar.onPointer = nil
        frame?.orderOut(nil)
        frame = nil
        clicks?.stop()
        clicks = nil
        keys?.stop()
        keys = nil
        camera?.shutDown()
        camera = nil
    }

    /// Capio quits before this was saved.
    func rescue() {
        guard let unsaved, FileManager.default.fileExists(atPath: unsaved.path) else { return }
        library.rescue(unsaved, title: "The recording is not finished", why: ScreenRecorder.Failure(errorDescription: "Saving it took too long."))
    }

    private func close() {
        onEnd?()
        onEnd = nil
    }
}
