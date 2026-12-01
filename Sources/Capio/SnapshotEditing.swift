import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// 0.8.0 editing in the snapshot run: sizes in the overview and the notices, the Trim Video window with a real
/// generated video and a real trim through the Save path, and the Edit Image window driven by keys and the mouse.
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

        let noop: (CaptureRecord) -> Void = { _ in }
        let actions = HistoryActions(open: noop, reveal: noop, copyFile: noop, copyLink: noop, openLink: noop, upload: noop,
                                     pin: noop, copyText: noop, delete: noop, deleteUpload: noop, openFolder: {}, settings: {})
        try save(try await render(HistoryView(library: library, actions: actions), settle: 1.5), dir, "15-history-sizes")
        try save(try await render(HistoryView(library: library, actions: actions, filter: .kind(.screencast)), settle: 1.5), dir, "15-history-screencasts")

        try await editingToasts(into: dir, video: cast)
        try await trimWindows(castRecord, library: library, into: dir)
        try await realTrim(castRecord, library: library, into: dir)
        try await editImage(library: library, into: dir)
    }

    /// The saved notices with size and length, and the upload with its percentage, at the mockup's numbers.
    static func editingToasts(into dir: URL, video: URL) async throws {
        let thumb = await Thumbnails.load(video, kind: .screencast)
        let cast = CaptureRecord(fileName: "Capio demo.mp4", kind: .screencast, createdAt: Date(), bytes: 196_000_000,
                                 pixelWidth: 1, pixelHeight: 1, duration: 747)
        let shot = CaptureRecord(fileName: "Capio demo.png", kind: .screenshot, createdAt: Date(), bytes: 1_200_000, pixelWidth: 1, pixelHeight: 1)
        Toast.shared.demo(.saved("Screencast saved", CaptureNaming.savedDetail(cast)), thumbnail: thumb, record: cast)
        try save(try await render(ToastView(model: Toast.shared)), dir, "18-toast-saved-screencast")
        Toast.shared.demo(.saved("Screenshot saved", CaptureNaming.savedDetail(shot)), thumbnail: thumb, record: shot)
        try save(try await render(ToastView(model: Toast.shared)), dir, "18-toast-saved-screenshot")
        Toast.shared.demo(.uploading(.screencast, 0.64), thumbnail: thumb, record: cast)
        try save(try await render(ToastView(model: Toast.shared)), dir, "18-toast-uploading-size")
        let linked = cast.uploaded(link: "https://files.example.net/e/cmi7k2f9q0001", fileId: "f", shareId: "s")
        let notice = TrimMath.notice(linked)
        Toast.shared.demo(.trimmedLink(notice.title, notice.detail), thumbnail: thumb, record: linked)
        try save(try await render(ToastView(model: Toast.shared)), dir, "18-toast-trimmed-link")
    }

    /// The window as it opens from the overview (and once more for a video that has a link), on a known range.
    static func trimWindows(_ record: CaptureRecord, library: Library, into dir: URL) async throws {
        let linked = record.uploaded(link: "https://files.example.net/e/cmi7k2f9q0001", fileId: "f", shareId: "s")
        for (name, r) in [("16-trim", record), ("16-trim-link", linked)] {
            let c = TrimController(record: r, library: library, afterRecording: false)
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
        let c = TrimController(record: record, library: library, afterRecording: false)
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

    /// Keys and a real drag on the canvas, then the window with drawings, then the export at full size.
    static func editImage(library: Library, into dir: URL) async throws {
        guard let record = library.records.first(where: { $0.kind == .screenshot && library.exists($0) }),
              let (image, scale) = EditImageWindow.load(library.url(for: record)) else { throw SnapshotError("no screenshot to edit") }
        let original = try Data(contentsOf: library.url(for: record))
        let c = EditImageController(record: record, image: image, scale: scale, library: library)
        c.window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        NSApp.activate()
        c.window.makeKeyAndOrderFront(nil)
        let canvas = c.canvas
        func key(_ chars: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = []) throws {
            guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: c.window.windowNumber,
                                           context: nil, characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code)
            else { throw SnapshotError("no key event") }
            canvas.keyDown(with: e)
        }
        func mouse(_ type: NSEvent.EventType, _ p: CGPoint) throws -> NSEvent {
            guard let e = NSEvent.mouseEvent(with: type, location: canvas.convert(p, to: nil), modifierFlags: [], timestamp: 0,
                                             windowNumber: c.window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
            else { throw SnapshotError("no mouse event") }
            return e
        }
        var wrong: [String] = []
        try key("r", 15)
        try key("3", 20)
        if canvas.tool != .rectangle || canvas.color != Palette.yellow { wrong.append("keys r and 3 gave \(canvas.tool) \(canvas.color)") }
        let r = canvas.pictureRect
        let a = CGPoint(x: r.minX + 40, y: r.minY + 40), b = CGPoint(x: r.minX + 220, y: r.minY + 120)
        canvas.mouseDown(with: try mouse(.leftMouseDown, a))
        canvas.mouseDragged(with: try mouse(.leftMouseDragged, b))
        canvas.mouseUp(with: try mouse(.leftMouseUp, b))
        if canvas.annotations.count != 1 || canvas.annotations.first?.tool != .rectangle { wrong.append("a drag did not draw a rectangle") }
        if !c.saveEnabled { wrong.append("Save as New stayed off after a drawing") }
        try key("z", 6, .command)
        if !canvas.annotations.isEmpty || c.saveEnabled { wrong.append("⌘Z did not take the drawing back") }

        canvas.pick(color: Palette.indigo)
        canvas.demo(annotations: [
            Annotation(tool: .arrow, color: Palette.indigo, points: [CGPoint(x: 250, y: 150), CGPoint(x: 420, y: 100)]),
            Annotation(tool: .text, color: Palette.indigo, points: [CGPoint(x: 110, y: 150)], text: "Check this total"),
            Annotation(tool: .rectangle, color: Palette.red, points: [CGPoint(x: 424, y: 70), CGPoint(x: 560, y: 110)]),
            Annotation(tool: .number, color: Palette.indigo, points: [CGPoint(x: 424, y: 70)], number: 1),
        ], tool: .arrow)
        try await Task.sleep(nanoseconds: 500_000_000)
        guard let chrome = c.window.contentView?.superview, let shot = try cache(chrome).cgImage else { throw SnapshotError("edit window has no frame view") }
        try save(shot, dir, "17-edit-image")
        guard let out = canvas.export() else { throw SnapshotError("edit export gave nothing") }
        try save(out, dir, "17-edit-export")
        if out.width != image.width || out.height != image.height { wrong.append("export is \(out.width)x\(out.height), picture \(image.width)x\(image.height)") }
        if Exporter.png(out, scale: scale) == Exporter.png(image, scale: scale) { wrong.append("export has no drawings") }
        if (try? Data(contentsOf: library.url(for: record))) != original { wrong.append("the original file changed") }
        let asked = try await discardChecks(c, library: library, record: record, image: image, scale: scale, into: dir)
        let lines = [asked, "picture \(image.width)x\(image.height) at \(scale)x, window \(c.window.frame.size), export \(out.width)x\(out.height)",
                     "keys, drag, ⌘Z: \(wrong.isEmpty ? "ok" : wrong.joined(separator: "; "))"]
        try (lines.joined(separator: "\n") + "\n").write(to: dir.appendingPathComponent("17-edit-image.txt"), atomically: true, encoding: .utf8)
        guard wrong.isEmpty else { throw SnapshotError("edit image: " + wrong.joined(separator: "; ")) }
    }

    /// With drawings, Esc and the close button ask "Discard your drawings?": Keep Editing keeps them, Discard closes.
    /// Without drawings Cancel closes at once.
    static func discardChecks(_ c: EditImageController, library: Library, record: CaptureRecord, image: CGImage, scale: CGFloat,
                              into dir: URL) async throws -> String {
        func sheet() async throws -> NSWindow? {
            try await Task.sleep(nanoseconds: 600_000_000)
            return c.window.attachedSheet
        }
        let count = c.canvas.annotations.count
        c.cancel()
        guard let ask = try await sheet() else { throw SnapshotError("edit image: Esc with drawings did not ask") }
        if let frame = ask.contentView?.superview, let picture = try cache(frame).cgImage { try save(picture, dir, "17-edit-discard") }
        c.window.endSheet(ask, returnCode: .alertFirstButtonReturn)
        try await Task.sleep(nanoseconds: 400_000_000)
        guard c.window.isVisible, c.canvas.annotations.count == count else { throw SnapshotError("edit image: Keep Editing lost the window or drawings") }
        c.window.performClose(nil)
        guard let again = try await sheet() else { throw SnapshotError("edit image: the close button with drawings did not ask") }
        c.window.endSheet(again, returnCode: .alertSecondButtonReturn)
        try await Task.sleep(nanoseconds: 400_000_000)
        guard !c.window.isVisible else { throw SnapshotError("edit image: Discard did not close the window") }

        let empty = EditImageController(record: record, image: image, scale: scale, library: library)
        empty.window.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        empty.window.orderFront(nil)
        empty.cancel()
        try await Task.sleep(nanoseconds: 300_000_000)
        guard !empty.window.isVisible, empty.window.attachedSheet == nil else { throw SnapshotError("edit image: Cancel without drawings did not close at once") }
        return "discard: Esc and close button ask, Keep Editing keeps \(count) drawings, Discard closes, nothing drawn closes at once"
    }

    // MARK: helpers

    /// A screencast like a real one: H.264 at 30 frames a second with a key frame every 2 s, AAC sound,
    /// the invoice with a moving dot, and "Frame 075" painted in so a cut can be checked frame by frame.
    static func writeTestVideo(to url: URL, over picture: CGImage, seconds: Int) async throws -> (width: Int, height: Int, seconds: Double) {
        let (w, h, fps, rate) = (960, 540, 30, 48_000)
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
                let buffer = try paint(frame: frame, of: picture, width: w, height: h, pool: pool)
                adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(frame), timescale: CMTimeScale(fps)))
                frame += 1
                // Finished as soon as it is complete: the writer holds the other track back while it expects more here.
                if frame == frames { videoIn.markAsFinished() }
            } else if audioReady {
                let n = min(chunk, samples - sample)
                audioIn.append(try tone(from: sample, count: n, rate: rate, format: format))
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
    static func paint(frame i: Int, of picture: CGImage, width w: Int, height h: Int, pool: CVPixelBufferPool) throws -> CVPixelBuffer {
        var made: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &made)
        guard let pb = made else { throw SnapshotError("pixel buffer") }
        CVPixelBufferLockBaseAddress(pb, [])
        defer { CVPixelBufferUnlockBaseAddress(pb, []) }
        guard let ctx = CGContext(data: CVPixelBufferGetBaseAddress(pb), width: w, height: h, bitsPerComponent: 8,
                                  bytesPerRow: CVPixelBufferGetBytesPerRow(pb), space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { throw SnapshotError("frame context") }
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
    static func tone(from start: Int, count: Int, rate: Int, format: CMAudioFormatDescription) throws -> CMSampleBuffer {
        let pcm = (0..<count).map { Int16(sin(Double(start + $0) * 2 * .pi * 440 / Double(rate)) * 3_000) }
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
