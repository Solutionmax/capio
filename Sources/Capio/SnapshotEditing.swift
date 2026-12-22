import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// 0.8.0 editing in the snapshot run: sizes in the notices, the Trim Video window with a real generated video and a
/// real trim through the Save path.
@MainActor
extension Snapshot {
    static func editing(into dir: URL, exported: CGImage, scale: CGFloat) async throws {
        let cast = Prefs.folder.appendingPathComponent("Capio demo cast.mp4")
        let made = try await writeTestVideo(to: cast, over: exported, seconds: 12)
        let gif = Prefs.folder.appendingPathComponent("Capio demo loop.gif")
        _ = try await GIFMaker.make(from: cast, to: gif, fps: 5, maxWidth: 320)
        let now = Date()
        let castRecord = CaptureRecord(fileName: cast.lastPathComponent, kind: .screencast, createdAt: now.addingTimeInterval(-30),
                                       bytes: fileSize(cast), pixelWidth: made.width, pixelHeight: made.height, duration: made.seconds)
        let gifRecord = CaptureRecord(fileName: gif.lastPathComponent, kind: .gif, createdAt: now.addingTimeInterval(-3_600 * 3),
                                      bytes: fileSize(gif), pixelWidth: 320, pixelHeight: 180, duration: made.seconds)
        let store = HistoryStore(indexURL: Prefs.historyURL)
        try store.add(gifRecord)
        try store.add(castRecord)
        let library = Library()

        try await editingToasts(into: dir, video: cast)
        try await trimWindows(castRecord, library: library, into: dir)
        try await realTrim(castRecord, library: library, into: dir)
    }

    /// The saved notices with size and length, and the upload with its percentage, at the mockup's numbers.
    static func editingToasts(into dir: URL, video: URL) async throws {
        let thumb = await Thumbnails.load(video, kind: .screencast)
        let cast = CaptureRecord(fileName: "Capio demo.mp4", kind: .screencast, createdAt: Date(), bytes: 196_000_000,
                                 pixelWidth: 1440, pixelHeight: 900, duration: 747)
        let shot = CaptureRecord(fileName: "Capio demo.png", kind: .screenshot, createdAt: Date(), bytes: 1_200_000, pixelWidth: 1600, pixelHeight: 4000)
        Toast.shared.demo(.saved("Screencast saved", CaptureNaming.savedDetail(cast)), thumbnail: thumb, record: cast)
        try save(try await render(ToastView(model: Toast.shared)), dir, "18-card-screencast")
        Toast.shared.demo(.saved("Screenshot saved", CaptureNaming.savedDetail(shot)), thumbnail: thumb, record: shot)
        try save(try await render(ToastView(model: Toast.shared)), dir, "18-card-full-page")
        Toast.shared.demo(.uploading(.screencast, 0.64), thumbnail: thumb, record: cast)
        try save(try await render(ToastView(model: Toast.shared)), dir, "18-card-uploading")
        let linked = cast.uploaded(link: "https://files.example.net/e/cmi7k2f9q0001", fileId: "f", shareId: "s")
        let notice = TrimMath.notice(linked)
        Toast.shared.demo(.trimmedLink(notice.title, notice.detail), thumbnail: thumb, record: linked)
        try save(try await render(ToastView(model: Toast.shared)), dir, "18-card-trimmed")
    }

    /// The window as it opens from the overview (and once more for a video that has a link), on a known range.
    static func trimWindows(_ record: CaptureRecord, library: Library, into dir: URL) async throws {
        let linked = record.uploaded(link: "https://files.example.net/e/cmi7k2f9q0001", fileId: "f", shareId: "s")
        for (name, r) in [("16-trim", record), ("16-trim-link", linked)] {
            let c = TrimController(record: r, library: library)
            c.model.showsPlayer = false
            await c.model.load()
            await c.model.demo(range: TrimRange(start: 1, end: 11), playhead: 4)
            c.window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
            NSApp.activate()
            c.window.makeKeyAndOrderFront(nil)
            try await Task.sleep(nanoseconds: 800_000_000)
            guard let chrome = c.window.contentView?.superview, let image = try cache(chrome).cgImage else { throw SnapshotError("trim window has no frame view") }
            try save(image, dir, name)
            c.window.close()
        }
    }

    /// A real cut through the window's Save: from 2.5 s (between two key frames) to 9.5 s. Then the file must play,
    /// have a picture and sound, be about 7 s long, and the history must know. A broken file must stay untouched.
    static func realTrim(_ record: CaptureRecord, library: Library, into dir: URL) async throws {
        let url = library.url(for: record)
        let before = fileSize(url)
        let c = TrimController(record: record, library: library)
        c.model.showsPlayer = false
        c.model.player.isMuted = true // the Space check below plays for a moment
        await c.model.load()
        c.model.drag(c.model.grab(atX: 0, width: 820), toX: TrimMath.x(of: 2.5, width: 820, duration: c.model.duration), width: 820)
        c.model.drag(c.model.grab(atX: 820, width: 820), toX: TrimMath.x(of: 9.5, width: 820, duration: c.model.duration), width: 820)
        let asked = c.model.range
        // Space on the real window plays and pauses (the play button's shortcut).
        c.window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        NSApp.activate()
        c.window.makeKeyAndOrderFront(nil)
        try await Task.sleep(nanoseconds: 400_000_000)
        func space() throws -> Bool {
            guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: c.window.windowNumber,
                                           context: nil, characters: " ", charactersIgnoringModifiers: " ", isARepeat: false, keyCode: 49)
            else { throw SnapshotError("no key event") }
            return c.window.performKeyEquivalent(with: e)
        }
        let playedBySpace = try space() && c.model.isPlaying
        try await Task.sleep(nanoseconds: 300_000_000)
        let pausedBySpace = try space() && !c.model.isPlaying
        c.save()
        // While the cut runs, no link may be made (it would upload the old video) and no delete.
        let busyDuringTrim = library.isTrimming(record.id) && library.work.isBusy(record.id)
        for _ in 0..<100 {
            let current = library.records.first { $0.id == record.id }
            if !c.model.isSaving || current?.bytes != record.bytes { break }
            try await Task.sleep(nanoseconds: 100_000_000)
        }
        try await Task.sleep(nanoseconds: 300_000_000)
        Toast.shared.hide()

        let asset = AVURLAsset(url: url)
        let (duration, playable) = try await asset.load(.duration, .isPlayable)
        let video = try await asset.loadTracks(withMediaType: .video)
        let audio = try await asset.loadTracks(withMediaType: .audio)
        let segments = try await video.first?.load(.segments) ?? []
        let samples = try await sampleTimes(url)
        let first = try await firstFrameText(url)
        let stored = HistoryStore(indexURL: Prefs.historyURL).record(id: record.id)
        var lines = [
            "asked \(asked.start) to \(asked.end) s (\(asked.length) s) of \(c.model.duration) s",
            "file \(before) bytes before, \(fileSize(url)) after; history \(stored?.bytes ?? -1) bytes, \(stored?.duration ?? -1) s",
            "result \(duration.seconds) s, playable \(playable), video tracks \(video.count), audio tracks \(audio.count)",
            "video samples in the file \(samples.count), first at \(samples.first) s, last at \(samples.last) s",
            "edit list: " + segments.map { "\($0.timeMapping.source.start.seconds)+\($0.timeMapping.source.duration.seconds) → \($0.timeMapping.target.start.seconds)" }.joined(separator: ", "),
            "first frame shows: \(first.replacingOccurrences(of: "\n", with: " | "))",
            "space plays \(playedBySpace), space pauses \(pausedBySpace)",
        ]
        var wrong: [String] = []
        if abs(asked.start - 2.5) > 0.05 || abs(asked.end - 9.5) > 0.05 { wrong.append("handles ended at \(asked)") }
        if !playable || video.isEmpty || audio.isEmpty { wrong.append("not playable or a track is missing") }
        if abs(duration.seconds - 7) > 0.2 { wrong.append("length \(duration.seconds) s, wanted 7") }
        if stored?.bytes != fileSize(url) || abs((stored?.duration ?? 0) - duration.seconds) > 0.01 { wrong.append("history not updated") }
        if fileSize(url) >= before { wrong.append("file did not get smaller") }
        if !playedBySpace || !pausedBySpace { wrong.append("Space did not play and pause") }
        if !busyDuringTrim || library.work.isBusy(record.id) { wrong.append("trim not marked busy while running, or still busy after") }
        lines.append("busy while trimming \(busyDuringTrim), busy after \(library.work.isBusy(record.id))")

        // A file that is no video: the trim must fail and leave it exactly as it was.
        let broken = Prefs.folder.appendingPathComponent("Capio not a video.mp4")
        let junk = Data("not a video".utf8)
        try junk.write(to: broken)
        do {
            _ = try await VideoTrimmer.trim(broken, to: TrimRange(start: 0, end: 1))
            wrong.append("trimming a broken file did not fail")
        } catch {
            lines.append("broken file: \(error.localizedDescription)")
        }
        if (try? Data(contentsOf: broken)) != junk { wrong.append("a failed trim changed the file") }
        try (lines.joined(separator: "\n") + "\n").write(to: dir.appendingPathComponent("16-trim.txt"), atomically: true, encoding: .utf8)
        guard wrong.isEmpty else { throw SnapshotError("trim: " + wrong.joined(separator: "; ")) }
    }

    // MARK: helpers

    /// A screencast like a real one: H.264 at 30 frames a second with a key frame every 2 s, AAC sound,
    /// the invoice with a moving dot, and "Frame 075" painted in so a cut can be checked frame by frame.
    static func writeTestVideo(to url: URL, over picture: CGImage, seconds: Int, isPlain: Bool = false) async throws -> (width: Int, height: Int, seconds: Double) {
        let (w, h, fps, rate) = (isPlain ? picture.width / 2 * 2 : 960, isPlain ? picture.height / 2 * 2 : 540, 30, 48_000)
        try? FileManager.default.removeItem(at: url)
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let videoIn = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: w, AVVideoHeightKey: h,
            AVVideoCompressionPropertiesKey: [AVVideoMaxKeyFrameIntervalKey: 2 * fps, AVVideoAverageBitRateKey: 2_000_000],
        ])
        let audioIn = AVAssetWriterInput(mediaType: .audio, outputSettings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: rate, AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 64_000,
        ])
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: videoIn, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: w, kCVPixelBufferHeightKey as String: h,
        ])
        writer.add(videoIn)
        writer.add(audioIn)
        guard writer.startWriting() else { throw SnapshotError("test video: \(writer.error?.localizedDescription ?? "-")") }
        writer.startSession(atSourceTime: .zero)
        let format = try pcmFormat(rate: rate)
        let frames = seconds * fps, chunk = rate / 10, samples = seconds * rate
        var frame = 0, sample = 0, idle = 0
        // Whichever track is behind goes next, so the writer can interleave. When that one is not taking data and the
        // other is, the other goes: the writer holds a track back until the other has caught up, and waiting for the
        // track that is behind then never ends.
        while frame < frames || sample < samples {
            let videoLeft = frame < frames, audioLeft = sample < samples
            let videoBehind = videoLeft && (!audioLeft || Double(frame) / Double(fps) <= Double(sample) / Double(rate))
            let videoReady = videoLeft && videoIn.isReadyForMoreMediaData, audioReady = audioLeft && audioIn.isReadyForMoreMediaData
            if videoReady, videoBehind || !audioReady {
                guard let pool = adaptor.pixelBufferPool else { throw SnapshotError("test video: no pixel buffer pool") }
                let buffer = try paint(frame: frame, of: picture, width: w, height: h, pool: pool, isPlain: isPlain)
                adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(frame), timescale: CMTimeScale(fps)))
                frame += 1
                // Finished as soon as it is complete: the writer holds the other track back while it expects more here.
                if frame == frames { videoIn.markAsFinished() }
            } else if audioReady {
                let n = min(chunk, samples - sample)
                audioIn.append(try tone(from: sample, count: n, rate: rate, format: format, isPlain: isPlain))
                sample += n
                if sample == samples { audioIn.markAsFinished() }
            } else {
                // A writer that failed never takes more: stop instead of waiting for ever.
                guard writer.status == .writing else { throw SnapshotError("test video: \(writer.error?.localizedDescription ?? "writer stopped")") }
                idle += 1
                guard idle < 5_000 else {
                    throw SnapshotError("test video stalled at frame \(frame) of \(frames), sample \(sample) of \(samples): video ready \(videoIn.isReadyForMoreMediaData), audio ready \(audioIn.isReadyForMoreMediaData)")
                }
                try await Task.sleep(nanoseconds: 2_000_000)
                continue
            }
            idle = 0
        }
        await writer.finishWriting()
        guard writer.status == .completed else { throw SnapshotError("test video not finished: \(writer.error?.localizedDescription ?? "-")") }
        return (w, h, Double(seconds))
    }

    /// One frame: light desk, the picture, the frame number top left and a dot that moves.
    static func paint(frame i: Int, of picture: CGImage, width w: Int, height h: Int, pool: CVPixelBufferPool, isPlain: Bool = false) throws -> CVPixelBuffer {
        var made: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &made)
        guard let pb = made else { throw SnapshotError("pixel buffer") }
        CVPixelBufferLockBaseAddress(pb, [])
        defer { CVPixelBufferUnlockBaseAddress(pb, []) }
        guard let ctx = CGContext(data: CVPixelBufferGetBaseAddress(pb), width: w, height: h, bitsPerComponent: 8,
                                  bytesPerRow: CVPixelBufferGetBytesPerRow(pb), space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { throw SnapshotError("frame context") }
        if isPlain {
            // Slowly closer, so there is something to see.
            let k = 1 + CGFloat(i) * 0.0008
            ctx.interpolationQuality = .high
            ctx.draw(picture, in: CGRect(x: CGFloat(w) * (1 - k) / 2, y: CGFloat(h) * (1 - k) / 2, width: CGFloat(w) * k, height: CGFloat(h) * k))
            return pb
        }
        ctx.setFillColor(CGColor(gray: 0.93, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        let pw = CGFloat(w) - 80, ph = pw * CGFloat(picture.height) / CGFloat(picture.width)
        ctx.draw(picture, in: CGRect(x: 40, y: 40, width: pw, height: ph))
        ctx.setFillColor(Palette.indigo.cgColor)
        ctx.fillEllipse(in: CGRect(x: 60 + CGFloat(i) * 2, y: 40 + ph / 2, width: 22, height: 22))
        let label = NSAttributedString(string: String(format: "Frame %03d", i), attributes: [
            .font: NSFont.monospacedDigitSystemFont(ofSize: 46, weight: .bold), .foregroundColor: NSColor.black,
        ])
        let line = CTLineCreateWithAttributedString(label)
        ctx.textPosition = CGPoint(x: 40, y: CGFloat(h) - 90)
        CTLineDraw(line, ctx)
        return pb
    }

    static func pcmFormat(rate: Int) throws -> CMAudioFormatDescription {
        var asbd = AudioStreamBasicDescription(mSampleRate: Double(rate), mFormatID: kAudioFormatLinearPCM,
                                               mFormatFlags: kLinearPCMFormatFlagIsSignedInteger | kLinearPCMFormatFlagIsPacked,
                                               mBytesPerPacket: 2, mFramesPerPacket: 1, mBytesPerFrame: 2, mChannelsPerFrame: 1,
                                               mBitsPerChannel: 16, mReserved: 0)
        var format: CMAudioFormatDescription?
        guard CMAudioFormatDescriptionCreate(allocator: kCFAllocatorDefault, asbd: &asbd, layoutSize: 0, layout: nil, magicCookieSize: 0,
                                             magicCookie: nil, extensions: nil, formatDescriptionOut: &format) == noErr, let format
        else { throw SnapshotError("audio format") }
        return format
    }

    /// A quiet 440 Hz tone, `count` samples from `start`.
    static func tone(from start: Int, count: Int, rate: Int, format: CMAudioFormatDescription, isPlain: Bool = false) throws -> CMSampleBuffer {
        let pcm = (0..<count).map { i -> Int16 in
            let t = Double(start + i) / Double(rate)
            // Plain goes up and down like somebody talking.
            let loud = isPlain ? 400 + 14_000 * pow(abs(sin(t * 1.9) * sin(t * 7.3 + 1)), 1.6) : 3_000
            return Int16(sin(t * 2 * .pi * 440) * loud)
        }
        let length = count * 2
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: length, blockAllocator: kCFAllocatorDefault,
                                                 customBlockSource: nil, offsetToData: 0, dataLength: length, flags: kCMBlockBufferAssureMemoryNowFlag,
                                                 blockBufferOut: &block) == noErr, let block else { throw SnapshotError("audio block") }
        let copied = pcm.withUnsafeBytes { CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: length) }
        var buffer: CMSampleBuffer?
        guard copied == noErr,
              CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: kCFAllocatorDefault, dataBuffer: block, formatDescription: format,
                                                                   sampleCount: count, presentationTimeStamp: CMTime(value: CMTimeValue(start), timescale: CMTimeScale(rate)),
                                                                   packetDescriptions: nil, sampleBufferOut: &buffer) == noErr, let buffer
        else { throw SnapshotError("audio buffer") }
        return buffer
    }

    static func fileSize(_ url: URL) -> Int64 { Int64((try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0) }

    /// Every video sample in the file (the reader decodes nothing), with the first and last time.
    static func sampleTimes(_ url: URL) async throws -> (count: Int, first: Double, last: Double) {
        let asset = AVURLAsset(url: url)
        guard let track = try await asset.loadTracks(withMediaType: .video).first else { throw SnapshotError("no video track") }
        let reader = try AVAssetReader(asset: asset)
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
        reader.add(output)
        guard reader.startReading() else { throw SnapshotError("reader: \(reader.error?.localizedDescription ?? "-")") }
        var count = 0, first = Double.infinity, last = -Double.infinity
        while let buffer = output.copyNextSampleBuffer() {
            guard CMSampleBufferGetNumSamples(buffer) > 0 else { continue }
            let t = CMSampleBufferGetPresentationTimeStamp(buffer).seconds
            count += 1
            first = min(first, t)
            last = max(last, t)
        }
        return (count, first, last)
    }

    /// The frame number painted in the first frame that plays, read back with text recognition.
    static func firstFrameText(_ url: URL) async throws -> String {
        let gen = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        gen.requestedTimeToleranceBefore = .zero
        gen.requestedTimeToleranceAfter = .zero
        return OCR.text(in: try await gen.image(at: .zero).image)
    }
}
