import AVFoundation
import CapioCore
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers

/// Records one area of one display: ScreenCaptureKit frames into an MP4, and each sound source (microphone,
/// computer) into a file of its own that is mixed into the video after Stop (see `AudioTrackWriter`, `AudioMerge`).
/// Pausing drops samples and shifts later timestamps back, so the files have no gap (see `PauseTimeline`).
final class ScreenRecorder: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    struct Failure: LocalizedError { let errorDescription: String? }

    /// Where the computer's sound comes from: nowhere, every app (on the video stream), or one app (a stream of its own).
    enum Computer {
        case none
        case all
        case app(SCContentFilter)
    }

    /// The length in seconds and the sound files, still to be mixed into `output`.
    struct Result {
        let seconds: Double
        let sounds: [URL]
        /// Where a moment on the clock of the Mac is in the recording: the pauses, and the first frame.
        let timeline: PauseTimeline
        let first: CMTime
    }

    let output: URL
    /// Microphone level 0...1, on the recorder queue.
    var onLevel: (@Sendable (Float) -> Void)?
    /// Computer sound level 0...1, on the recorder queue.
    var onComputerLevel: (@Sendable (Float) -> Void)?
    /// The stream stopped by itself (display gone, permission pulled).
    var onStopped: (@Sendable (Error) -> Void)?

    private let queue = DispatchQueue(label: "net.solutionmax.capio.recorder")
    private var stream: SCStream?
    private var tap: AudioTap?
    private var writer: AVAssetWriter?
    private var videoIn: AVAssetWriterInput?
    private var mic: AudioTrackWriter?
    private var computer: AudioTrackWriter?
    private var firstPTS: CMTime?
    private var lastPTS = CMTime.zero
    private var timeline = PauseTimeline()
    private var micMuted = false
    private var computerMuted = false
    /// Set on the recorder queue once the files are being finished: late buffers are dropped.
    private var isFinished = false
    /// Pixel size of the video, known once `start` has run.
    private(set) var pixelSize = (width: 0, height: 0)
    /// Frames a second at most, known once `start` has run.
    private(set) var rate = Quality.defaultVideoRate
    /// Every file this recording writes, for the size so far.
    private(set) var files: [URL] = []

    init(output: URL) {
        self.output = output
    }

    /// `rect` is in display points with a top left origin, like the overlay. `size` caps the height; the stream scales down itself.
    /// `filter` says which display and which windows are in the picture (see `RecordingSession.pictureFilter`).
    /// `micDevice` is the unique ID of the microphone, nil for none. Returns false when the computer's sound could not be started
    /// (the picture and the microphone still record).
    @discardableResult
    func start(rect: CGRect, scale: CGFloat, filter: SCContentFilter, micDevice: String?, computer source: Computer,
               fps: Int, size: VideoSize) async throws -> Bool {
        let (w, h) = Quality.videoPixels(width: Int(rect.width * scale), height: Int(rect.height * scale), size: size)
        guard w >= 16, h >= 16 else { throw Failure(errorDescription: "The area is too small to record.") }
        pixelSize = (w, h)
        let rate = Quality.videoRate(width: w, height: h, wanted: fps)
        self.rate = rate
        if rate != fps { log.info("area \(w)x\(h) is too large for \(fps) frames a second, recording at \(rate)") }
        let cfg = SCStreamConfiguration()
        cfg.sourceRect = rect
        cfg.width = w
        cfg.height = h
        cfg.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(rate))
        cfg.showsCursor = true
        cfg.pixelFormat = Self.pixelFormat
        cfg.queueDepth = 6
        cfg.captureMicrophone = micDevice != nil
        if let micDevice { cfg.microphoneCaptureDeviceID = micDevice }
        var allApps = false
        if case .all = source { allApps = true }
        cfg.capturesAudio = allApps
        if allApps {
            cfg.excludesCurrentProcessAudio = true
            cfg.sampleRate = 48_000
            cfg.channelCount = 2
        }

        try? FileManager.default.removeItem(at: output)
        let writer = try AVAssetWriter(outputURL: output, fileType: .mp4)
        let video = AVAssetWriterInput(mediaType: .video, outputSettings: Self.videoSettings(width: w, height: h, rate: rate))
        video.expectsMediaDataInRealTime = true
        writer.add(video)
        self.writer = writer
        videoIn = video
        let base = output.deletingPathExtension().path
        if micDevice != nil { mic = AudioTrackWriter(url: URL(fileURLWithPath: base + AudioMerge.microphoneSuffix)) }
        if case .none = source {} else { computer = AudioTrackWriter(url: URL(fileURLWithPath: base + "-computer.m4a")) }
        files = [output] + [mic, computer].compactMap { $0?.url }

        let stream = SCStream(filter: filter, configuration: cfg, delegate: self)
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        if micDevice != nil { try stream.addStreamOutput(self, type: .microphone, sampleHandlerQueue: queue) }
        if allApps { try stream.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue) }
        self.stream = stream
        try await stream.startCapture()

        guard case .app(let appFilter) = source else { return true }
        let tap = AudioTap()
        tap.onSample = { [weak self] sb in self?.appendComputer(sb) }
        do {
            try await tap.start(filter: appFilter, queue: queue)
            self.tap = tap
            return true
        } catch {
            log.error("one app sound did not start: \(error.localizedDescription)")
            queue.async { self.computer?.cancel(); self.computer = nil }
            return false
        }
    }

    /// What the stream sees changed while it runs (the webcam bubble came on).
    func update(filter: SCContentFilter) async throws {
        try await stream?.updateContentFilter(filter)
    }

    /// The moment is read on the recorder queue: every buffer handled before it was taken earlier, so nothing that is
    /// already written can end up after a later one.
    func setPaused(_ p: Bool) {
        queue.async {
            let now = Self.hostNow()
            if p { self.timeline.pause(at: now) } else { self.timeline.resume(at: now) }
        }
    }

    /// How the picture is written, in the recording and in the zoomed version of it.
    static func videoSettings(width w: Int, height h: Int, rate: Int) -> [String: Any] {
        [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: w, AVVideoHeightKey: h,
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: Quality.videoBitRate(width: w, height: h, fps: rate), AVVideoExpectedSourceFrameRateKey: rate,
                AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
            ],
        ]
    }

    static let pixelFormat = kCVPixelFormatType_32BGRA

    static func hostNow() -> CMTime { CMClockGetTime(CMClockGetHostTimeClock()) }

    func setMicMuted(_ m: Bool) { queue.async { self.micMuted = m } }
    func setComputerMuted(_ m: Bool) { queue.async { self.computerMuted = m } }

    /// What the files hold so far, read from disk.
    func bytesWritten() -> Int64 {
        files.reduce(Int64(0)) { sum, url in
            let size = (try? FileManager.default.attributesOfItem(atPath: url.path))?[.size] as? NSNumber
            return sum + (size?.int64Value ?? 0)
        }
    }

    /// Stops and finishes the files: the video in `output`, the sound in `Result.sounds`.
    func stop() async throws -> Result {
        if let stream { try? await stream.stopCapture() }
        stream = nil
        if let tap { await tap.stop() }
        tap = nil
        return try await withCheckedThrowingContinuation { (done: CheckedContinuation<Result, Error>) in
            queue.async { self.finish(done) }
        }
    }

    /// After the stream failed: stops whatever still runs and throws the files away.
    func cancel() async {
        if let stream { try? await stream.stopCapture() }
        stream = nil
        if let tap { await tap.stop() }
        tap = nil
        queue.async {
            self.isFinished = true
            if self.writer?.status == .writing { self.writer?.cancelWriting() }
            [self.mic, self.computer].forEach { $0?.cancel() }
            try? FileManager.default.removeItem(at: self.output)
        }
    }

    /// On the recorder queue: every writer finished, then one answer.
    private func finish(_ done: CheckedContinuation<Result, Error>) {
        isFinished = true
        let sounds = [mic, computer].compactMap { $0 }
        guard let writer, writer.status == .writing, let first = firstPTS else {
            if writer?.status == .writing { writer?.cancelWriting() }
            sounds.forEach { $0.cancel() }
            try? FileManager.default.removeItem(at: output)
            done.resume(throwing: Failure(errorDescription: "Nothing was recorded. Try again."))
            return
        }
        // The recording ends now (or where a pause began), also when the screen stood still since the last frame.
        let end = max(timeline.position(at: Self.hostNow()), lastPTS)
        videoIn?.markAsFinished()
        writer.endSession(atSourceTime: end)
        let length = max(CMTimeGetSeconds(CMTimeSubtract(end, first)), 0)
        let group = DispatchGroup()
        let found = FoundSounds()
        for s in sounds {
            group.enter()
            s.finish(at: end) { url in
                found.add(url)
                group.leave()
            }
        }
        group.enter()
        writer.finishWriting { group.leave() }
        group.notify(queue: queue) {
            if writer.status == .completed {
                done.resume(returning: Result(seconds: length, sounds: found.urls, timeline: self.timeline, first: first))
            } else {
                (found.urls + [self.output]).forEach { try? FileManager.default.removeItem(at: $0) }
                done.resume(throwing: writer.error ?? Failure(errorDescription: "The video could not be finished."))
            }
        }
    }

    private final class FoundSounds: @unchecked Sendable {
        private let lock = NSLock()
        private var list: [URL] = []
        var urls: [URL] { lock.withLock { list } }
        func add(_ url: URL?) { if let url { lock.withLock { list.append(url) } } }
    }

    // MARK: SCStreamOutput (recorder queue)

    func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
        guard sb.isValid, !isFinished, let writer else { return }
        switch type {
        case .screen:
            guard Self.isComplete(sb), let offset = timeline.offset(at: CMSampleBufferGetPresentationTimeStamp(sb)) else { return }
            let shifted = CMTimeSubtract(CMSampleBufferGetPresentationTimeStamp(sb), offset)
            if firstPTS == nil {
                guard writer.startWriting() else { return }
                writer.startSession(atSourceTime: shifted)
                firstPTS = shifted
            }
            guard let videoIn, videoIn.isReadyForMoreMediaData, let out = Self.retimed(sb, by: offset) else { return }
            if videoIn.append(out) { lastPTS = shifted }
        case .microphone:
            onLevel?(micMuted ? 0 : AudioSamples.level(sb))
            appendSound(sb, to: mic, muted: micMuted)
        case .audio:
            appendComputer(sb)
        default:
            return
        }
    }

    /// The computer's sound, from the video stream (all apps) or from the tap (one app); on the recorder queue.
    private func appendComputer(_ sb: CMSampleBuffer) {
        guard sb.isValid, !isFinished else { return }
        onComputerLevel?(computerMuted ? 0 : AudioSamples.level(sb))
        appendSound(sb, to: computer, muted: computerMuted)
    }

    private func appendSound(_ sb: CMSampleBuffer, to track: AudioTrackWriter?, muted: Bool) {
        guard let track, let first = firstPTS, let offset = timeline.offset(at: CMSampleBufferGetPresentationTimeStamp(sb)),
              let out = Self.retimed(sb, by: offset) else { return }
        track.append(out, start: first, muted: muted)
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        onStopped?(error)
    }

    static func isComplete(_ sb: CMSampleBuffer) -> Bool {
        guard let infos = CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let raw = infos.first?[.status] as? Int, let status = SCFrameStatus(rawValue: raw) else { return false }
        return status == .complete
    }

    static func retimed(_ sb: CMSampleBuffer, by offset: CMTime) -> CMSampleBuffer? {
        guard offset != .zero else { return sb }
        var count: CMItemCount = 0
        CMSampleBufferGetSampleTimingInfoArray(sb, entryCount: 0, arrayToFill: nil, entriesNeededOut: &count)
        var infos = [CMSampleTimingInfo](repeating: CMSampleTimingInfo(), count: count)
        CMSampleBufferGetSampleTimingInfoArray(sb, entryCount: count, arrayToFill: &infos, entriesNeededOut: &count)
        for i in infos.indices {
            infos[i].presentationTimeStamp = CMTimeSubtract(infos[i].presentationTimeStamp, offset)
            if infos[i].decodeTimeStamp.isValid { infos[i].decodeTimeStamp = CMTimeSubtract(infos[i].decodeTimeStamp, offset) }
        }
        var out: CMSampleBuffer?
        CMSampleBufferCreateCopyWithNewTiming(allocator: nil, sampleBuffer: sb, sampleTimingEntryCount: count,
                                              sampleTimingArray: &infos, sampleBufferOut: &out)
        return out
    }
}

enum GIFMaker {
    /// Turns a recording, or a part of it, into a looping GIF: `fps` frames a second, at most `maxWidth` pixels wide.
    static func make(from video: URL, to gif: URL, fps: Double, maxWidth: CGFloat, range: TrimRange? = nil, zoom: VideoZoom? = nil) async throws -> (width: Int, height: Int) {
        let asset = AVURLAsset(url: video)
        let whole = try await asset.load(.duration).seconds
        let first = ((range?.start ?? 0) * fps).rounded(), seconds = min(range?.length ?? whole, whole - first / fps)
        let gen = AVAssetImageGenerator(asset: asset)
        gen.appliesPreferredTrackTransform = true
        gen.requestedTimeToleranceBefore = CMTime(value: 1, timescale: 60)
        gen.requestedTimeToleranceAfter = CMTime(value: 1, timescale: 60)
        if let zoom {
            gen.videoComposition = try await zoom.composition(for: asset)
            gen.requestedTimeToleranceBefore = .zero
            gen.requestedTimeToleranceAfter = .zero
        }
        gen.maximumSize = CGSize(width: maxWidth * 2, height: maxWidth * 2)
        let frames = max(1, Int(seconds * fps))
        guard let dest = CGImageDestinationCreateWithURL(gif as CFURL, UTType.gif.identifier as CFString, frames, nil) else {
            throw ScreenRecorder.Failure(errorDescription: "Could not create the GIF file.")
        }
        CGImageDestinationSetProperties(dest, [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFLoopCount: 0]] as CFDictionary)
        let frameProps = [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: 1 / fps]] as CFDictionary
        var size = (width: 0, height: 0)
        for i in 0..<frames {
            // A zoom moves so fast that a rounded time shows as a stutter: exactly on its frames.
            let time = zoom == nil ? CMTime(seconds: (first + Double(i)) / fps, preferredTimescale: 600) : CMTime(value: CMTimeValue(first) + CMTimeValue(i), timescale: CMTimeScale(fps))
            let frame = try await gen.image(at: time).image
            let scaled = scaleDown(frame, maxWidth: Int(maxWidth))
            size = (scaled.width, scaled.height)
            CGImageDestinationAddImage(dest, scaled, frameProps)
        }
        guard CGImageDestinationFinalize(dest) else { throw ScreenRecorder.Failure(errorDescription: "Could not write the GIF.") }
        return size
    }

    static func scaleDown(_ image: CGImage, maxWidth: Int) -> CGImage {
        guard image.width > maxWidth else { return image }
        let h = Int(Double(image.height) * Double(maxWidth) / Double(image.width))
        guard let ctx = CGContext(data: nil, width: maxWidth, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
        else { return image }
        ctx.interpolationQuality = .high
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: maxWidth, height: h))
        return ctx.makeImage() ?? image
    }
}
