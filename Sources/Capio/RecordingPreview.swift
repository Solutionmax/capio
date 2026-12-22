import AVFoundation
import CapioCore
import SwiftUI

/// The camera, the microphone and the lists of them for the Recording page. The camera and the microphone are only on while that
/// page can be seen, when macOS allows them already, and never while a capture is being made: that needs them itself.
@MainActor
final class RecordingPreview: ObservableObject {
    enum State { case off, notAsked, denied, none, live }

    @Published private(set) var state = State.off
    @Published private(set) var feed: CameraFeed?
    /// It takes a camera a second to send something.
    @Published private(set) var hasPicture = false
    @Published private(set) var level: Float = 0
    @Published private(set) var isListening = false
    @Published private(set) var cameras = Cameras.all()
    @Published private(set) var mics = Microphones.all()
    @Published private(set) var apps: [SoundApp] = []
    /// The names of what macOS uses when nothing is chosen.
    @Published private(set) var standardCamera: String?
    @Published private(set) var standardMic: String?
    private var isSeen = false
    /// False while a capture runs: the camera and the microphone are for that one.
    static var isFree: () -> Bool = { true }
    private var timer: Timer?
    private var ticks = 0
    private var meter: MicMeter?
    private var cameraID: String?
    private var micID: String?
    /// A picture instead of a camera, for the scenes.
    private var demo: CameraFeed?

    init() { look() }

    func set(seen on: Bool, demo: CameraFeed? = nil) {
        guard on != isSeen else { return }
        self.demo = demo
        isSeen = on
        timer?.invalidate()
        timer = nil
        if on {
            let t = Timer(timeInterval: 0.5, repeats: true) { [weak self] _ in MainActor.assumeIsolated { self?.tick() } }
            RunLoop.main.add(t, forMode: .common)
            timer = t
        }
        refresh()
    }

    /// A choice changed.
    func refresh() {
        look()
        follow()
    }

    func ask() {
        Task { _ = await Permissions.camera(); follow() }
    }

    /// Cameras and microphones come and go (AirPods, a USB webcam), and so do apps and their sound.
    private func tick() {
        ticks += 1
        if ticks % 6 == 0 { look() }
        follow()
    }

    private func look() {
        guard demo == nil else { standardCamera = "FaceTime Camera"; standardMic = "MacBook Pro Microphone"; return }
        let c = Cameras.all(), m = Microphones.all()
        if c != cameras { cameras = c }
        if m != mics { mics = m }
        let names = (AVCaptureDevice.default(for: .video)?.localizedName, AVCaptureDevice.default(for: .audio)?.localizedName)
        if names.0 != standardCamera { standardCamera = names.0 }
        if names.1 != standardMic { standardMic = names.1 }
        apps = SoundApps.running()
    }

    /// On or off, as it should be now.
    private func follow() {
        if let demo {
            feed = demo
            hasPicture = true
            state = .live
            isListening = true
            level = 0.55
            return
        }
        let isFree = isSeen && Self.isFree()
        followCamera(isFree)
        // A test run listens to nobody.
        let choice = Prefs.micChoice, mayHear = Prefs.dataDir == nil && AVCaptureDevice.authorizationStatus(for: .audio) == .authorized
        let mic = isFree && mayHear && choice.isOn ? Microphones.device(for: choice) : nil
        guard mic?.uniqueID != micID else { return }
        meter?.stop()
        meter = mic.flatMap(MicMeter.init(device:))
        meter?.onLevel = { [weak self] l in Task { @MainActor in self?.level = l } }
        meter?.start()
        micID = mic?.uniqueID
        isListening = meter != nil
        level = 0
    }

    private func followCamera(_ isFree: Bool) {
        let allowed = AVCaptureDevice.authorizationStatus(for: .video)
        let device = isFree && allowed == .authorized && Prefs.dataDir == nil ? Cameras.device() : nil
        let next: State = !isFree ? .off : allowed == .notDetermined ? .notAsked : allowed != .authorized ? .denied : device == nil ? .none : .live
        if next != state { state = next }
        guard device?.uniqueID != cameraID else { return }
        feed?.stop()
        cameraID = device?.uniqueID
        hasPicture = false
        feed = device.map { CameraFeed(device: $0) }
        feed?.onFirstPicture = { [weak self] in withAnimation(Theme.spring(0.3, damping: 0.9)) { self?.hasPicture = true } }
    }
}
