import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// 0.8.0 recording scenes: the ready bar (video and GIF), the countdown, the recording bar with the size, computer audio
/// and the scissors, Settings with One app, and the sound mix on a made up recording.
extension Snapshot {
    static func recordingScenes(frozen: FrozenScreen, into dir: URL) async throws {
        let size = CGSize(width: 1440, height: 900)
        let canvas = CanvasView(frozen: frozen)
        let root = OverlayRoot(frozen: frozen, canvas: canvas)
        root.frame = CGRect(origin: .zero, size: size)
        let host = offscreenWindow(size: size)
        host.contentView = root
        var wrong: [String] = []

        // Drawings made before choosing video stay out of sight in the ready step (they are not in a video).
        canvas.demo(selection: selection, annotations: marks, tool: .arrow)
        root.setLive(true)
        canvas.setStage(.ready)
        let video = ReadyModel(kind: .screencast, mic: .systemDefault, micName: "MacBook Pro Microphone", computerMode: .all, countdown: 3)
        video.micLevel = 0.6
        video.computerLevel = 0.45
        video.camOn = true
        video.megabytesPerMinute = Quality.recordingMegabytesPerMinute(width: Int(selection.width * 2), height: Int(selection.height * 2),
                                                                        size: .original, fps: 30, microphone: true, computer: true)
        let videoBar = ReadyBarView(model: video, actions: ReadyActions())
        root.readyBar = videoBar
        try await shoot(root, frozen: frozen, dir, "15-ready-video")
        if canvas.tool != nil { wrong.append("the drawing tool stays on in the ready step") }
        if !root.bar.isHidden || !root.strip.isHidden { wrong.append("round buttons or tool strip show in the ready step") }
        if videoBar.isHidden || videoBar.frame.minY < selection.maxY { wrong.append("ready bar not under the selection: \(videoBar.frame)") }

        let gif = ReadyModel(kind: .gif, mic: .off, micName: "Off", computerMode: .off, countdown: 5)
        let gifBar = ReadyBarView(model: gif, actions: ReadyActions())
        root.readyBar = gifBar
        try await shoot(root, frozen: frozen, dir, "15-ready-gif")
        if gifBar.frame.width >= videoBar.frame.width { wrong.append("GIF bar is not shorter than the video bar") }

        canvas.setStage(.countdown)
        let count = CountdownView(frame: root.bounds)
        count.number = 3
        count.progress = 1.0 / 3
        root.countdownView = count
        try await shoot(root, frozen: frozen, dir, "15-countdown")
        if !gifBar.isHidden { wrong.append("ready bar shows during the countdown") }
        canvas.demo(selection: CGRect(x: 0, y: 300, width: 1440, height: 600), annotations: [], tool: nil)
        count.number = 10
        count.progress = 0.8
        try await shoot(root, frozen: frozen, dir, "15-countdown-low")
        root.countdownView = nil

        // An area down to the bottom: the ready bar goes above it, like the round buttons.
        let low = CGRect(x: 172, y: 420, width: 596, height: 470)
        canvas.setStage(.ready)
        root.readyBar = videoBar
        canvas.demo(selection: low, annotations: [], tool: nil)
        try await shoot(root, frozen: frozen, dir, "15-ready-low")
        if videoBar.frame.maxY > low.minY { wrong.append("ready bar under a low selection is not above it: \(videoBar.frame)") }

        // Esc: back to the round buttons over the frozen picture.
        root.readyBar = nil
        root.setLive(false)
        canvas.setStage(.selecting)
        if root.bar.isHidden || root.strip.isHidden { wrong.append("round buttons do not come back after the ready step") }

        let rec = RecordingModel(kind: .screencast)
        rec.elapsed = 768
        rec.bytes = 201_000_000
        rec.level = 0.6
        rec.hasComputer = true
        rec.computerLevel = 0.5
        rec.camOn = true
        try save(try await render(RecordingBar(model: rec, mic: {}, camera: {}, pause: {}, stop: {}, computer: {}, trim: {})), dir, "16-recording-bar")
        let gifRec = RecordingModel(kind: .gif)
        gifRec.elapsed = 9
        gifRec.bytes = 3_400_000
        try save(try await render(RecordingBar(model: gifRec, mic: {}, camera: {}, pause: {}, stop: {})), dir, "16-recording-bar-gif")

        try await oneAppSettings(into: dir)
        try await checkAudioMerge(into: dir)
        try await checkQuietMicrophone(into: dir)
        guard wrong.isEmpty else { throw SnapshotError("recording scenes: " + wrong.joined(separator: "; ")) }
    }

    /// The overlay after SwiftUI in the ready bar has had a moment to lay out.
    private static func shoot(_ root: OverlayRoot, frozen: FrozenScreen, _ dir: URL, _ name: String) async throws {
        root.placeBar()
        try await Task.sleep(nanoseconds: 300_000_000)
        root.placeBar()
        try save(overlay(root, frozen: frozen), dir, name)
    }

    /// Screencasts settings with One app chosen, from a defaults suite of its own so the real settings stay untouched.
    private static func oneAppSettings(into dir: URL) async throws {
        let suite = "net.solutionmax.capio.snapshot"
        guard let store = UserDefaults(suiteName: suite) else { throw SnapshotError("no defaults suite") }
        store.removePersistentDomain(forName: suite)
        defer { store.removePersistentDomain(forName: suite) }
        store.set(SystemAudio.app.rawValue, forKey: Prefs.Key.systemAudio)
        store.set("com.apple.finder", forKey: Prefs.Key.systemAudioApp)
        store.set(MicChoice.systemDefault.stored, forKey: Prefs.Key.micDevice)
        store.set(5, forKey: Prefs.Key.countdown)
        let image = try await render(SettingsPane(tab: .screencasts).defaultAppStorage(store), settle: 1.0)
        try save(image, dir, "15-settings-screencasts-one-app")
    }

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
