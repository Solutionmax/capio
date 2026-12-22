import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// Setting up a video and a GIF in the bar, the countdown, recording, Settings with One app, and the sound mix on a made up recording.
extension Snapshot {
    static func recordingScenes(frozen: FrozenScreen, into dir: URL) async throws {
        // Nothing here may listen: the levels are made up.
        Prefs.micChoice = .off
        let c = choose(on: frozen), canvas = c.windows[0].canvas, bar = c.bar.model
        defer { c.bar.hide() }
        var wrong: [String] = []

        // Drawings made before choosing video stay out of sight (they are not in a video) and come back.
        canvas.demo(selection: selection, annotations: marks)
        bar.tools.pick(.arrow)
        bar.pick(.screencast)
        guard let step = c.ready else { throw SnapshotError("no ready step") }
        step.model.mic = .systemDefault
        step.model.micLevel = 0.6
        step.model.computer = .all
        try await shoot(c, dir, "15-ready-video")
        if bar.tools.tool != nil || canvas.showsMarks { wrong.append("drawing stays on while a video is set up") }
        let podsUnder = c.bar.pods
        let area = c.windows[0].cocoa(selection)
        if podsUnder.count != 3 || podsUnder.contains(where: { $0.maxY > area.minY }) { wrong.append("the bar is not under the selection: \(podsUnder)") }
        // An area down to the bottom: the bar goes above it.
        let low = CGRect(x: 172, y: 420, width: 596, height: 470)
        canvas.demo(selection: low, annotations: [])
        try await shoot(c, dir, "15-ready-low")
        if c.bar.pods.contains(where: { $0.minY < c.windows[0].cocoa(low).maxY }) { wrong.append("the bar of a low selection is not above it") }
        let video = width(of: c.bar)

        canvas.demo(selection: selection, annotations: marks)
        bar.pick(.gif)
        c.ready?.model.countdown = 5
        try await shoot(c, dir, "15-ready-gif")
        if width(of: c.bar) >= video { wrong.append("the bar of a GIF is not shorter than that of a video") }
        if c.ready === step || c.ready?.kind != .gif { wrong.append("a GIF still has the sources of a video") }

        c.ready?.go()
        try await Task.sleep(nanoseconds: 300_000_000)
        try await shoot(c, dir, "15-countdown")
        if bar.stage != .counting || !canvas.isLocked || c.windows[0].ignoresMouseEvents == false { wrong.append("the countdown does not let go of the screen") }
        c.ready?.stopCountdown()
        if bar.stage != .choosing || canvas.isLocked || c.windows[0].ignoresMouseEvents { wrong.append("Esc in the countdown does not go back to setting up") }
        bar.pick(.capture)
        if !canvas.showsMarks || canvas.annotations.count != marks.count || c.ready != nil { wrong.append("the drawings do not come back after setting up a video") }

        let rec = RecordingModel(kind: .screencast)
        rec.elapsed = 768
        rec.bytes = 201_000_000
        rec.hasComputer = true
        rec.computerLevel = 0.5
        rec.demo(level: 0.6, wave: (0..<15).map { 0.25 + 0.6 * abs(sin(Float($0) * 0.9)) })
        bar.recording = rec
        bar.set(stage: .recording)
        try await shoot(c, dir, "16-recording")
        bar.set(mini: true)
        try await shoot(c, dir, "16-recording-mini")
        let gif = RecordingModel(kind: .gif)
        gif.elapsed = 9
        bar.set(mini: false)
        bar.recording = gif
        bar.set(stage: .saving)
        try await shoot(c, dir, "16-saving")
        bar.set(stage: .recording)
        try await shoot(c, dir, "16-recording-gif")

        try await checkAudioMerge(into: dir)
        try await checkQuietMicrophone(into: dir)
        guard wrong.isEmpty else { throw SnapshotError("recording scenes: " + wrong.joined(separator: "; ")) }
    }

    private static func width(of bar: Bar) -> CGFloat { bar.pods.reduce(0) { $0 + $1.width } }

    // MARK: sound mix

    /// A made up recording, written the way the recorder writes one: a 4 s video that starts at a host time of 1000 s
    /// and has no new frame in its last second (a still screen; the session ends at Stop), the microphone at 44.1 kHz
    /// stereo like a USB microphone (tone, muted, missing, tone) and the computer at 48 kHz (starts late, tone, then
    /// nothing). After the mix there must be one sound track next to the untouched picture, 4 s long, with every
    /// sound where it was.
    static func checkAudioMerge(into dir: URL) async throws {
        let start = CMTime(value: 1000, timescale: 1)
        let video = dir.appendingPathComponent("17-mix-video.mp4")
        let mixed = dir.appendingPathComponent("17-mix.mp4")
        let end = start + CMTime(value: 4, timescale: 1)
        try await writeTestVideo(video, start: start, frameSeconds: 3, end: end)
        let mic = AudioTrackWriter(url: dir.appendingPathComponent("17-mix-mic.m4a"))
        let computer = AudioTrackWriter(url: dir.appendingPathComponent("17-mix-computer.m4a"))
        for i in 0..<400 { // 10 ms buffers, like ScreenCaptureKit
            let t = Double(i) / 100
            if t < 2 || t >= 3 {
                try await wait("the microphone file") { mic.isReady }
                let pts = start + CMTime(value: CMTimeValue(i * 441), timescale: 44_100)
                mic.append(tone(frames: 441, rate: 44_100, channels: 2, interleaved: true, at: pts, hz: 440), start: start, muted: t >= 1 && t < 2)
            }
            if t >= 1.5 && t < 2.5 {
                try await wait("the computer audio file") { computer.isReady }
                let pts = start + CMTime(value: CMTimeValue(i * 480), timescale: 48_000)
                computer.append(tone(frames: 480, rate: 48_000, channels: 2, interleaved: false, at: pts, hz: 660), start: start, muted: false)
            }
        }
        var sounds: [URL] = []
        for writer in [mic, computer] {
            let url: URL? = await withCheckedContinuation { done in writer.finish(at: end) { done.resume(returning: $0) } }
            if let url { sounds.append(url) }
        }
        guard sounds.count == 2 else { throw SnapshotError("mix: \(sounds.count) sound files instead of 2") }
        try await AudioMerge.merge(video: video, sounds: sounds, into: mixed)

        let asset = AVURLAsset(url: mixed)
        let audio = try await asset.loadTracks(withMediaType: .audio)
        let pictures = try await asset.loadTracks(withMediaType: .video)
        guard audio.count == 1, let picture = pictures.first else { throw SnapshotError("mix: \(audio.count) sound and \(pictures.count) video tracks") }
        let pictureRange = try await picture.load(.timeRange)
        let codec = try await picture.load(.formatDescriptions).first.map(CMFormatDescriptionGetMediaSubType)
        let (samples, first) = try await readSound(asset, track: audio[0])
        func rms(_ a: Double, _ b: Double) -> Float {
            let lo = max(0, Int((a - first) * 48_000) * 2), hi = min(samples.count, Int((b - first) * 48_000) * 2)
            guard hi > lo else { return -1 }
            let sum = samples[lo..<hi].reduce(Float(0)) { $0 + $1 * $1 }
            return (sum / Float(hi - lo)).squareRoot()
        }
        let windows: [(String, Double, Double, Bool)] = [("microphone", 0.2, 0.8, true), ("muted", 1.1, 1.4, false), ("computer", 1.7, 2.3, true),
                                                        ("missing", 2.6, 2.9, false), ("microphone again", 3.2, 3.8, true)]
        var lines = ["video \(pictureRange.start.seconds)...\(pictureRange.end.seconds) s, codec \(codec.map(fourCC) ?? "-"), sound from \(first) s, \(Double(samples.count) / 96_000) s"]
        var wrong: [String] = []
        for (name, a, b, loud) in windows {
            let level = rms(a, b)
            lines.append("\(name) \(a)-\(b) s: rms \(level)")
            if loud ? level < 0.1 : (level < 0 || level > 0.02) { wrong.append("\(name) at \(a)-\(b) s has rms \(level)") }
        }
        if abs(pictureRange.start.seconds) > 0.01 || abs(pictureRange.duration.seconds - 4) > 0.1 { wrong.append("video is \(pictureRange.start.seconds)+\(pictureRange.duration.seconds) s") }
        if codec != kCMVideoCodecType_H264 { wrong.append("video was re-encoded or lost") }
        if Double(samples.count) / 96_000 < 3.8 { wrong.append("sound is only \(Double(samples.count) / 96_000) s") }
        try (lines.joined(separator: "\n") + "\n").write(to: dir.appendingPathComponent("17-mix.txt"), atomically: true, encoding: .utf8)
        for url in [video, mixed] + sounds { try? FileManager.default.removeItem(at: url) }
        guard wrong.isEmpty else { throw SnapshotError("sound mix: " + wrong.joined(separator: "; ")) }
    }

    /// Waits until a writer takes more; a writer that failed never does, so after five seconds this gives up.
    static func wait(_ what: String, until ready: () -> Bool) async throws {
        var tries = 0
        while !ready() {
            tries += 1
            guard tries < 2_500 else { throw SnapshotError("\(what) did not take more data") }
            try await Task.sleep(nanoseconds: 2_000_000)
        }
    }

    /// A call as it is recorded: your own voice comes in soft (a tone at 0.03), the people in the call loud (0.5,
    /// in the second half). In the video the voice must be at the level of speech, and the call as loud as it was.
    static func checkQuietMicrophone(into dir: URL) async throws {
        let start = CMTime(value: 1000, timescale: 1), end = start + CMTime(value: 2, timescale: 1)
        let video = dir.appendingPathComponent("18-quiet-video.mp4"), mixed = dir.appendingPathComponent("18-quiet.mp4")
        try await writeTestVideo(video, start: start, frameSeconds: 2, end: end)
        let mic = AudioTrackWriter(url: dir.appendingPathComponent("18-quiet" + AudioMerge.microphoneSuffix))
        let computer = AudioTrackWriter(url: dir.appendingPathComponent("18-quiet-computer.m4a"))
        for i in 0..<200 {
            try await wait("the microphone file") { mic.isReady }
            mic.append(tone(frames: 441, rate: 44_100, channels: 2, interleaved: true, at: start + CMTime(value: CMTimeValue(i * 441), timescale: 44_100),
                            hz: 440, amplitude: 0.03), start: start, muted: false)
            guard i >= 100 else { continue }
            try await wait("the computer audio file") { computer.isReady }
            computer.append(tone(frames: 480, rate: 48_000, channels: 2, interleaved: false, at: start + CMTime(value: CMTimeValue(i * 480), timescale: 48_000),
                                 hz: 660), start: start, muted: false)
        }
        var sounds: [URL] = []
        for writer in [mic, computer] {
            let url: URL? = await withCheckedContinuation { done in writer.finish(at: end) { done.resume(returning: $0) } }
            if let url { sounds.append(url) }
        }
        guard sounds.count == 2 else { throw SnapshotError("quiet microphone: \(sounds.count) sound files instead of 2") }
        try await AudioMerge.merge(video: video, sounds: sounds, into: mixed)
        let asset = AVURLAsset(url: mixed)
        guard let track = try await asset.loadTracks(withMediaType: .audio).first else { throw SnapshotError("quiet microphone: no sound track") }
        let (samples, first) = try await readSound(asset, track: track)
        func rms(_ a: Double, _ b: Double) -> Float {
            let lo = max(0, Int((a - first) * 48_000) * 2), hi = min(samples.count, Int((b - first) * 48_000) * 2)
            guard hi > lo else { return -1 }
            return (samples[lo..<hi].reduce(Float(0)) { $0 + $1 * $1 } / Float(hi - lo)).squareRoot()
        }
        let voice = rms(0.2, 0.8), call = rms(1.2, 1.8)
        try "voice alone 0.2-0.8 s: rms \(voice) (recorded at 0.021, wanted \(MicLevel.target))\nvoice and call 1.2-1.8 s: rms \(call)\n"
            .write(to: dir.appendingPathComponent("18-quiet-mic.txt"), atomically: true, encoding: .utf8)
        for url in [video, mixed] + sounds { try? FileManager.default.removeItem(at: url) }
        guard voice > 0.08, voice < 0.125 else { throw SnapshotError("quiet microphone: the voice is at rms \(voice), not near \(MicLevel.target)") }
        guard call > 0.3 else { throw SnapshotError("quiet microphone: the call is at rms \(call)") }
    }

    private static func fourCC(_ code: FourCharCode) -> String {
        String(bytes: [24, 16, 8, 0].map { UInt8((code >> $0) & 0xFF) }, encoding: .ascii) ?? "\(code)"
    }

    /// Every sample of the track as interleaved stereo floats, and the time of the first one.
    private static func readSound(_ asset: AVAsset, track: AVAssetTrack) async throws -> ([Float], Double) {
        let reader = try AVAssetReader(asset: asset)
        let out = AVAssetReaderTrackOutput(track: track, outputSettings: AudioMerge.pcm)
        reader.add(out)
        guard reader.startReading() else { throw SnapshotError("mix unreadable: \(reader.error?.localizedDescription ?? "-")") }
        var samples: [Float] = []
        var first: Double?
        while let sb = out.copyNextSampleBuffer() {
            if first == nil { first = CMSampleBufferGetPresentationTimeStamp(sb).seconds }
            guard let block = CMSampleBufferGetDataBuffer(sb) else { continue }
            let length = CMBlockBufferGetDataLength(block)
            var chunk = [Float](repeating: 0, count: length / 4)
            _ = chunk.withUnsafeMutableBytes { CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: $0.baseAddress!) }
            samples += chunk
        }
        return (samples, first ?? 0)
    }

    /// A sine tone in 32 bit float PCM, as ScreenCaptureKit hands out sound.
    private static func tone(frames: Int, rate: Double, channels: Int, interleaved: Bool, at pts: CMTime, hz: Double, amplitude: Float = 0.5) -> CMSampleBuffer {
        let bytesPerFrame = UInt32(4 * (interleaved ? channels : 1))
        var asbd = AudioStreamBasicDescription(mSampleRate: rate, mFormatID: kAudioFormatLinearPCM,
                                               mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked | (interleaved ? 0 : kAudioFormatFlagIsNonInterleaved),
                                               mBytesPerPacket: bytesPerFrame, mFramesPerPacket: 1, mBytesPerFrame: bytesPerFrame,
                                               mChannelsPerFrame: UInt32(channels), mBitsPerChannel: 32, mReserved: 0)
        var format: CMAudioFormatDescription?
        CMAudioFormatDescriptionCreate(allocator: nil, asbd: &asbd, layoutSize: 0, layout: nil, magicCookieSize: 0, magicCookie: nil,
                                       extensions: nil, formatDescriptionOut: &format)
        var values = [Float](repeating: 0, count: frames * channels)
        for f in 0..<frames {
            let v = amplitude * Float(sin(2 * Double.pi * hz * (pts.seconds + Double(f) / rate)))
            for c in 0..<channels { values[interleaved ? f * channels + c : c * frames + f] = v }
        }
        var block: CMBlockBuffer?
        let length = values.count * 4
        CMBlockBufferCreateWithMemoryBlock(allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: length, blockAllocator: kCFAllocatorDefault,
                                           customBlockSource: nil, offsetToData: 0, dataLength: length, flags: kCMBlockBufferAssureMemoryNowFlag,
                                           blockBufferOut: &block)
        _ = values.withUnsafeBytes { CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block!, offsetIntoDestination: 0, dataLength: length) }
        var sb: CMSampleBuffer?
        CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: kCFAllocatorDefault, dataBuffer: block!, formatDescription: format!,
                                                             sampleCount: frames, presentationTimeStamp: pts, packetDescriptions: nil, sampleBufferOut: &sb)
        return sb!
    }

    /// A small H.264 video whose session starts at `start`, like the recorder's (host time): frames for
    /// `frameSeconds`, then nothing new until the session ends at `end`.
    private static func writeTestVideo(_ url: URL, start: CMTime, frameSeconds: Int, end: CMTime) async throws {
        try? FileManager.default.removeItem(at: url)
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 320, AVVideoHeightKey: 180])
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: 320, kCVPixelBufferHeightKey as String: 180,
        ])
        writer.add(input)
        guard writer.startWriting() else { throw SnapshotError("test video: \(writer.error?.localizedDescription ?? "-")") }
        writer.startSession(atSourceTime: start)
        for i in 0..<(frameSeconds * 30) {
            try await wait("the test video") { input.isReadyForMoreMediaData }
            guard writer.status == .writing else { throw SnapshotError("test video: \(writer.error?.localizedDescription ?? "writer stopped")") }
            var pb: CVPixelBuffer?
            CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &pb)
            guard let pb else { throw SnapshotError("pixel buffer") }
            CVPixelBufferLockBaseAddress(pb, [])
            memset(CVPixelBufferGetBaseAddress(pb), Int32(i * 2 % 255), CVPixelBufferGetBytesPerRow(pb) * 180)
            CVPixelBufferUnlockBaseAddress(pb, [])
            adaptor.append(pb, withPresentationTime: start + CMTime(value: CMTimeValue(i), timescale: 30))
        }
        input.markAsFinished()
        writer.endSession(atSourceTime: end)
        await writer.finishWriting()
        guard writer.status == .completed else { throw SnapshotError("test video not finished") }
    }
}
