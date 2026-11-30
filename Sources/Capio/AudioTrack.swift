import AVFoundation
import CapioCore

/// Small helpers for PCM sample buffers: a level for the meters, and silence in the same format.
enum AudioSamples {
    /// Rough RMS of a PCM buffer (32 bit float or 16 bit integer), scaled for a meter.
    static func level(_ sb: CMSampleBuffer) -> Float {
        guard let desc = CMSampleBufferGetFormatDescription(sb),
              let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(desc)?.pointee,
              asbd.mFormatID == kAudioFormatLinearPCM, let block = CMSampleBufferGetDataBuffer(sb) else { return 0 }
        var length = 0
        var pointer: UnsafeMutablePointer<CChar>?
        guard CMBlockBufferGetDataPointer(block, atOffset: 0, lengthAtOffsetOut: nil, totalLengthOut: &length, dataPointerOut: &pointer) == noErr,
              let pointer else { return 0 }
        let isFloat = asbd.mFormatFlags & kAudioFormatFlagIsFloat != 0
        var sum: Float = 0
        var count = 0
        if isFloat, asbd.mBitsPerChannel == 32, length >= 4 {
            let floats = UnsafeRawPointer(pointer).assumingMemoryBound(to: Float.self)
            for i in stride(from: 0, to: length / 4, by: 4) { sum += floats[i] * floats[i]; count += 1 }
        } else if !isFloat, asbd.mBitsPerChannel == 16, length >= 2 {
            let ints = UnsafeRawPointer(pointer).assumingMemoryBound(to: Int16.self)
            for i in stride(from: 0, to: length / 2, by: 4) { let v = Float(ints[i]) / 32_768; sum += v * v; count += 1 }
        } else {
            return 0
        }
        let rms = (sum / Float(max(count, 1))).squareRoot()
        return min(1, rms * 6)
    }

    static func sampleRate(of sb: CMSampleBuffer) -> Double? {
        guard let desc = CMSampleBufferGetFormatDescription(sb),
              let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(desc)?.pointee, asbd.mSampleRate > 0 else { return nil }
        return asbd.mSampleRate
    }

    /// `frames` of silence in the format of `sb`, starting at `pts`. Nil for anything but linear PCM.
    static func silence(like sb: CMSampleBuffer, frames: Int, at pts: CMTime) -> CMSampleBuffer? {
        guard frames > 0, let desc = CMSampleBufferGetFormatDescription(sb),
              let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(desc)?.pointee,
              asbd.mFormatID == kAudioFormatLinearPCM, asbd.mBytesPerFrame > 0 else { return nil }
        // Non interleaved PCM keeps one plane per channel, one after the other in the block.
        let planes = asbd.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0 ? Int(asbd.mChannelsPerFrame) : 1
        let length = frames * Int(asbd.mBytesPerFrame) * planes
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: length,
                                                 blockAllocator: kCFAllocatorDefault, customBlockSource: nil, offsetToData: 0,
                                                 dataLength: length, flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block) == kCMBlockBufferNoErr,
              let block,
              CMBlockBufferFillDataBytes(with: 0, blockBuffer: block, offsetIntoDestination: 0, dataLength: length) == kCMBlockBufferNoErr
        else { return nil }
        var out: CMSampleBuffer?
        guard CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: kCFAllocatorDefault, dataBuffer: block, formatDescription: desc,
                                                                   sampleCount: frames, presentationTimeStamp: pts, packetDescriptions: nil,
                                                                   sampleBufferOut: &out) == noErr else { return nil }
        return out
    }
}

/// One sound source written to a file of its own while recording; used on the recorder queue only.
/// Its own writer, because AVAssetWriter holds every track back until each one has data: an app that is quiet
/// sends no buffers, and the whole video would wait in memory. Silence fills the gaps, so the sound stays in step
/// with the picture, and a muted source writes silence instead of nothing. The file takes the format of the first
/// buffer (see `SoundFormat`), so a 44.1 kHz stereo microphone or a 16 kHz headset is written as it comes.
final class AudioTrackWriter: @unchecked Sendable {
    let url: URL
    private var writer: AVAssetWriter?
    private var input: AVAssetWriterInput?
    /// Where the next buffer should start; nil until the first one.
    private var next: CMTime?
    /// Start of the last buffer written, so the end of the file is never set before it.
    private var lastStart: CMTime?
    private(set) var hasSamples = false
    /// Finished or cancelled: nothing more goes in.
    private var closed = false
    /// Whether the next buffer would be taken (before the first one there is no writer to wait for).
    var isReady: Bool { input?.isReadyForMoreMediaData ?? true }
    /// Timestamps jitter by a few samples; closer than this a buffer is moved onto `next`.
    static let tolerance = CMTime(value: 1, timescale: 100)

    init(url: URL) {
        self.url = url
        try? FileManager.default.removeItem(at: url)
    }

    /// `sb` is on the video's timeline already; `start` is where the video starts. `muted` writes silence instead.
    func append(_ sb: CMSampleBuffer, start: CMTime, muted: Bool) {
        let pts = CMSampleBufferGetPresentationTimeStamp(sb)
        let frames = CMSampleBufferGetNumSamples(sb)
        guard !closed, frames > 0, pts.isValid, let rate = AudioSamples.sampleRate(of: sb) else { return }
        if next == nil { open(like: sb, rate: rate, start: start) }
        guard let writer, let input, writer.status == .writing, let expected = next, expected.isNumeric,
              input.isReadyForMoreMediaData else { return }
        let length = CMTime(value: CMTimeValue(frames), timescale: CMTimeScale(rate.rounded()))
        if pts < expected - Self.tolerance { return } // overlaps what is written (before the start, or just after a pause)
        if pts > expected + Self.tolerance { fill(from: expected, to: pts, like: sb, rate: rate, into: input) }
        let at = pts > expected + Self.tolerance ? pts : expected
        guard let body = muted ? AudioSamples.silence(like: sb, frames: frames, at: at) : ScreenRecorder.retimed(sb, by: pts - at),
              input.append(body) else { return }
        hasSamples = true
        lastStart = at
        next = at + length
    }

    /// The writer, in the format of the first buffer. A failure leaves `next` at infinity: nothing more is tried.
    private func open(like sb: CMSampleBuffer, rate: Double, start: CMTime) {
        next = .positiveInfinity
        guard let desc = CMSampleBufferGetFormatDescription(sb),
              let asbd = CMAudioFormatDescriptionGetStreamBasicDescription(desc)?.pointee else { return }
        let format = SoundFormat.aac(sampleRate: rate, channels: Int(asbd.mChannelsPerFrame))
        var settings: [String: Any] = [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: format.sampleRate,
                                       AVNumberOfChannelsKey: format.channels]
        if let bitRate = format.bitRate { settings[AVEncoderBitRateKey] = bitRate }
        do {
            let w = try AVAssetWriter(outputURL: url, fileType: .m4a)
            let i = AVAssetWriterInput(mediaType: .audio, outputSettings: settings)
            i.expectsMediaDataInRealTime = true
            guard w.canAdd(i) else { throw ScreenRecorder.Failure(errorDescription: "\(rate) Hz, \(asbd.mChannelsPerFrame) channels") }
            w.add(i)
            guard w.startWriting() else { throw w.error ?? ScreenRecorder.Failure(errorDescription: "start") }
            w.startSession(atSourceTime: start)
            writer = w
            input = i
            next = start
            log.info("sound file \(self.url.lastPathComponent): \(rate) Hz, \(asbd.mChannelsPerFrame) channels in, \(format.channels) out")
        } catch {
            log.error("sound writer for \(self.url.lastPathComponent) did not start: \(error.localizedDescription)")
        }
    }

    /// Silence from `a` to `b`, in pieces of at most a second.
    private func fill(from a: CMTime, to b: CMTime, like sb: CMSampleBuffer, rate: Double, into input: AVAssetWriterInput) {
        var at = a
        var left = Int(((b - a).seconds * rate).rounded())
        while left > 0, input.isReadyForMoreMediaData {
            let n = min(left, Int(rate))
            guard let quiet = AudioSamples.silence(like: sb, frames: n, at: at), input.append(quiet) else { return }
            hasSamples = true
            lastStart = at
            at = at + CMTime(value: CMTimeValue(n), timescale: CMTimeScale(rate.rounded()))
            left -= n
        }
    }

    /// Finishes the file, cut at `end` (the end of the video) when the sound runs past it; nil (and no file) when
    /// nothing was written.
    func finish(at end: CMTime? = nil, _ done: @escaping @Sendable (URL?) -> Void) {
        closed = true
        guard hasSamples, let writer, let input, writer.status == .writing else {
            cancel()
            done(nil)
            return
        }
        input.markAsFinished()
        // Only trims: sound that ends before the picture just stops (the mix reads silence after it).
        if let end, let lastStart, let next, end > lastStart, end < next { writer.endSession(atSourceTime: end) }
        let url = url
        writer.finishWriting { [writer] in
            if writer.status == .completed { done(url) } else {
                log.error("sound file not finished: \(writer.error?.localizedDescription ?? "-")")
                try? FileManager.default.removeItem(at: url)
                done(nil)
            }
        }
    }

    func cancel() {
        closed = true
        if let writer, writer.status == .writing { writer.cancelWriting() }
        try? FileManager.default.removeItem(at: url)
    }
}
