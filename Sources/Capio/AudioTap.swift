import AVFoundation
import CapioCore
import ScreenCaptureKit

/// An audio only ScreenCaptureKit stream: the computer's sound, of every app or of one app. Gives the blue level
/// in the ready bar, and records One app (a filter with one app on the video stream would cut the picture down too).
final class AudioTap: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    /// Every sound buffer, on the queue given to `start`.
    var onSample: (@Sendable (CMSampleBuffer) -> Void)?
    var onStopped: (@Sendable (Error) -> Void)?
    private var stream: SCStream?

    /// What to listen to for `mode` on the display `displayID`; nil when there is nothing (off, or the app does not run).
    static func filter(_ mode: SystemAudio, app bundleID: String, displayID: CGDirectDisplayID?) async throws -> SCContentFilter? {
        guard mode != .off else { return nil }
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let display = content.displays.first(where: { $0.displayID == displayID }) ?? content.displays.first else { return nil }
        switch mode {
        case .off:
            return nil
        case .all:
            return SCContentFilter(display: display, excludingApplications: [], exceptingWindows: [])
        case .app:
            guard !bundleID.isEmpty, let app = content.applications.first(where: { $0.bundleIdentifier == bundleID }) else { return nil }
            return SCContentFilter(display: display, including: [app], exceptingWindows: [])
        }
    }

    func start(filter: SCContentFilter, queue: DispatchQueue) async throws {
        let cfg = SCStreamConfiguration()
        cfg.capturesAudio = true
        cfg.excludesCurrentProcessAudio = true
        cfg.sampleRate = 48_000
        cfg.channelCount = 2
        // The picture is not used: as small and as rare as the stream allows.
        cfg.width = 64
        cfg.height = 64
        cfg.minimumFrameInterval = CMTime(value: 1, timescale: 2)
        cfg.showsCursor = false
        let s = SCStream(filter: filter, configuration: cfg, delegate: self)
        try s.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue)
        try s.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        stream = s
        try await s.startCapture()
    }

    func stop() async {
        guard let s = stream else { return }
        stream = nil
        try? await s.stopCapture()
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio, sb.isValid else { return }
        onSample?(sb)
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        log.error("computer audio stopped: \(error.localizedDescription)")
        onStopped?(error)
    }
}

/// The microphone's level before recording, from a capture session of its own.
final class MicMeter: NSObject, AVCaptureAudioDataOutputSampleBufferDelegate, @unchecked Sendable {
    var onLevel: (@Sendable (Float) -> Void)?
    private let session = AVCaptureSession()
    private let queue = DispatchQueue(label: "net.solutionmax.capio.micmeter")
    /// Start and stop in order on one queue: a stop can never overtake its start and leave the microphone on.
    private let control = DispatchQueue(label: "net.solutionmax.capio.micmeter.control")

    init?(device: AVCaptureDevice) {
        super.init()
        guard let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) else { return nil }
        session.addInput(input)
        let out = AVCaptureAudioDataOutput()
        out.setSampleBufferDelegate(self, queue: queue)
        guard session.canAddOutput(out) else { return nil }
        session.addOutput(out)
    }

    func start() {
        let s = session
        control.async { s.startRunning() }
    }

    func stop() {
        onLevel = nil
        let s = session
        control.async { s.stopRunning() }
    }

    func captureOutput(_ output: AVCaptureOutput, didOutput sb: CMSampleBuffer, from connection: AVCaptureConnection) {
        onLevel?(AudioSamples.level(sb))
    }
}
