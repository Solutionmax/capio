import AppKit
import CapioCore
import CoreMedia
import ScreenCaptureKit

/// Looks at every screen while a guide is made, about ten times a second, so there is a picture of the moment before a click.
@MainActor
final class StepWatch {
    private var eyes: [StepEye] = []
    private var isOn = false
    private var retries = 0
    private var observer: NSObjectProtocol?
    /// The screen cannot be seen any more.
    var onLost: (() -> Void)?

    func start() async throws {
        isOn = true
        try await open()
        guard isOn else { return } // stopped while it was opening
        // Another screen, or another size: look again at what there is now.
        observer = NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.reopen() }
        }
    }

    private func open() async throws {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        var next: [StepEye] = [], refused: Error?
        for display in content.displays {
            let eye = StepEye(bounds: CGDisplayBounds(display.displayID))
            eye.onStopped = { [weak self] in Task { @MainActor in self?.stopped() } }
            let scale = NSScreen.screens.first { $0.displayID == display.displayID }?.backingScaleFactor ?? 2
            // One screen that does not want to (asleep, just gone) does not stop the others.
            do { try await eye.start(filter: Self.filter(display, content), scale: scale); next.append(eye) } catch {
                log.error("the step guide can not see a screen: \(error.localizedDescription)")
                eye.stop()
                refused = error
            }
        }
        guard isOn else { next.forEach { $0.stop() }; return }
        guard !next.isEmpty else { throw refused ?? ScreenRecorder.Failure(errorDescription: "There is no screen to look at.") }
        eyes.forEach { $0.stop() }
        eyes = next
    }

    /// Nothing of Capio is in the pictures: not the bar, not the number that pops up at a click.
    private static func filter(_ display: SCDisplay, _ content: SCShareableContent) -> SCContentFilter {
        guard !Scenes.isPlaying else {
            return SCContentFilter(display: display, including: content.applications.filter { Scenes.belongs($0) && $0.processID != getpid() }, exceptingWindows: [])
        }
        return SCContentFilter(display: display, excludingApplications: content.applications.filter { $0.processID == getpid() }, exceptingWindows: [])
    }

    private func reopen() {
        Task {
            // The screens are still settling.
            try? await Task.sleep(for: .seconds(0.6))
            guard isOn else { return }
            do { try await open(); retries = 0 } catch { log.error("the step guide lost the screen: \(error.localizedDescription)"); stopped() }
        }
    }

    /// A stream ended by itself: the Mac slept, a screen went away.
    private func stopped() {
        guard isOn else { return }
        retries += 1
        if retries <= 3 { reopen() } else { stop(); onLost?() }
    }

    func stop() {
        isOn = false
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
        eyes.forEach { $0.stop() }
        eyes = []
    }

    /// The screen as it was just before `time` (seconds since the Mac started), of `rect` in CG global points.
    func picture(of rect: CGRect, before time: TimeInterval) async -> (image: CGImage, scale: CGFloat)? {
        guard let eye = eyes.first(where: { $0.bounds.contains(CGPoint(x: rect.midX, y: rect.midY)) }) else { return nil }
        // Clicked before the first picture was there: a moment later is better than nothing.
        for _ in 0..<20 {
            if let hit = await eye.picture(of: rect, before: time) { return hit }
            try? await Task.sleep(for: .milliseconds(50))
        }
        return nil
    }

    /// The bounds of the screen with `p`, in CG global points.
    func screen(with p: CGPoint) -> CGRect? { eyes.first { $0.bounds.contains(p) }?.bounds }
}

/// One screen. Keeps its last three pictures, as macOS handed them over: nothing is copied until there is a click.
private final class StepEye: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    let bounds: CGRect
    var onStopped: (@Sendable () -> Void)?
    private let queue = DispatchQueue(label: "net.solutionmax.capio.steps", qos: .userInitiated)
    private var stream: SCStream?
    private var frames: [(time: TimeInterval, buffer: CVPixelBuffer)] = []
    private static let kept = 3

    init(bounds: CGRect) { self.bounds = bounds }

    func start(filter: SCContentFilter, scale: CGFloat) async throws {
        let cfg = SCStreamConfiguration()
        cfg.width = Int(bounds.width * scale)
        cfg.height = Int(bounds.height * scale)
        cfg.minimumFrameInterval = CMTime(value: 1, timescale: 10)
        cfg.showsCursor = false
        cfg.pixelFormat = kCVPixelFormatType_32BGRA
        cfg.colorSpaceName = CGColorSpace.sRGB
        cfg.captureResolution = .best
        cfg.queueDepth = Self.kept + 2 // the ones that are kept come out of this
        let stream = SCStream(filter: filter, configuration: cfg, delegate: self)
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        self.stream = stream
        try await stream.startCapture()
    }

    func stop() {
        onStopped = nil
        let stream = stream
        self.stream = nil
        Task { try? await stream?.stopCapture() }
        queue.async { self.frames = [] }
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
        // A screen that stands still sends no new picture: the last one is then still right.
        guard type == .screen, ScreenRecorder.isComplete(sb), let buffer = sb.imageBuffer else { return }
        frames = frames.suffix(Self.kept - 1) + [(CMSampleBufferGetPresentationTimeStamp(sb).seconds, buffer)]
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        log.error("a screen of the step guide stopped: \(error.localizedDescription)")
        onStopped?()
    }

    /// Chosen in line with the pictures that come in, so a later one never takes the place of the right one.
    func picture(of rect: CGRect, before time: TimeInterval) async -> (image: CGImage, scale: CGFloat)? {
        await withCheckedContinuation { done in
            queue.async {
                let frame = self.frames.last { $0.time < time } ?? self.frames.first
                done.resume(returning: frame.flatMap { self.cut(rect, from: $0.buffer) })
            }
        }
    }

    private func cut(_ rect: CGRect, from buffer: CVPixelBuffer) -> (image: CGImage, scale: CGFloat)? {
        let w = CVPixelBufferGetWidth(buffer), h = CVPixelBufferGetHeight(buffer), scale = CGFloat(w) / bounds.width
        let px = SelectionMath.pixelRect(rect.offsetBy(dx: -bounds.minX, dy: -bounds.minY), scale: scale).intersection(CGRect(x: 0, y: 0, width: w, height: h))
        guard px.width >= 1, px.height >= 1, CVPixelBufferLockBaseAddress(buffer, .readOnly) == kCVReturnSuccess else { return nil }
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(buffer), let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        // Copied row by row: macOS writes the next picture into the same memory.
        let from = CVPixelBufferGetBytesPerRow(buffer), row = Int(px.width) * 4, rows = Int(px.height)
        var data = Data(count: row * rows)
        data.withUnsafeMutableBytes { to in
            guard let to = to.baseAddress else { return }
            for y in 0..<rows { memcpy(to + y * row, base + (Int(px.minY) + y) * from + Int(px.minX) * 4, row) }
        }
        return CGDataProvider(data: data as CFData).flatMap {
            CGImage(width: Int(px.width), height: rows, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: row, space: space,
                    bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue),
                    provider: $0, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        }.map { ($0, scale) }
    }
}
