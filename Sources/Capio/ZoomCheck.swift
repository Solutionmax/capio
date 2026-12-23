import AppKit
import AVFoundation
import CapioCore

/// `Capio --zoom-check <dir>`: videos made here, with clicks at known moments and a beep at each of them, zoomed as the app does it,
/// and measured. The videos stay in the folder to look at. Then keys, as macOS makes them. Needs no permission.
@MainActor
enum ZoomCheck {
    struct Failure: LocalizedError { let errorDescription: String? }

    static func runIfAsked() -> Bool {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: "--zoom-check"), i + 1 < args.count else { return false }
        let dir = URL(fileURLWithPath: args[i + 1], isDirectory: true)
        Snapshot.stayAwake()
        Task {
            do {
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                let lines = try keys() + (try await run(into: dir))
                try (lines.joined(separator: "\n") + "\n").write(to: dir.appendingPathComponent("DONE.txt"), atomically: true, encoding: .utf8)
                exit(0)
            } catch {
                try? "\(error)\n".write(to: dir.appendingPathComponent("FAILED.txt"), atomically: true, encoding: .utf8)
                exit(1)
            }
        }
        return true
    }

    private static func run(into dir: URL) async throws -> [String] {
        let clicks = [ZoomClick(time: 2, point: CGPoint(x: 0.3, y: 0.35)), ZoomClick(time: 3.8, point: CGPoint(x: 0.8, y: 0.7)), ZoomClick(time: 8.5, point: CGPoint(x: 0.02, y: 0.02))]
        var lines: [String] = []
        func make(_ name: String, _ width: Int, _ height: Int, _ seconds: Double, _ rate: Int, isWide: Bool = false, range: TrimRange? = nil, path: ZoomPath? = nil) async throws {
            let source = dir.appendingPathComponent("\(name).mp4"), out = dir.appendingPathComponent("\(name)-zoom.mp4")
            if !FileManager.default.fileExists(atPath: source.path) { try await write(source, width: width, height: height, seconds: seconds, rate: rate, clicks: clicks, isWide: isWide) }
            try? FileManager.default.removeItem(at: out)
            try FileManager.default.copyItem(at: source, to: out)
            let zoom = VideoZoom(path: path ?? ZoomPath(clicks: clicks, duration: seconds), rate: rate, isOn: true), start = Date()
            let made = try await VideoTrimmer.trim(out, to: range, zoom: zoom), took = Date().timeIntervalSince(start)
            let frames = try await count(.video, in: out), length = range?.length ?? seconds, wanted = Int((length * Double(rate)).rounded())
            let sound = try await span(of: .audio, in: out)
            lines.append(String(format: "%@: %dx%d at %d, %.2f s asked, %.3f s made, %d frames of %d, sound %.3f s, took %.2f s", name, width, height, rate, length, made.duration, frames, wanted, sound, took))
            guard abs(made.duration - length) < 1.5 / Double(rate), abs(frames - wanted) <= 1, abs(sound - length) < 0.05 else { throw Failure(errorDescription: lines.last) }
        }
        try await make("grid", 1920, 1200, 12, 30)
        try FileManager.default.copyItem(at: dir.appendingPathComponent("grid.mp4"), to: dir.appendingPathComponent("cut.mp4"))
        try await make("cut", 1920, 1200, 12, 30, range: TrimRange(start: 2.51, end: 6.77))
        try await make("wide", 1920, 1200, 6, 30, isWide: true)
        try await make("tiny", 64, 48, 12, 30)
        try await make("4k", 3840, 2160, 10, 60)
        try await make("minute", 2560, 1600, 60, 60)

        // A pause of 40 seconds between the first and the second click: the log has the clock of the Mac, the video does not have the pause.
        let host = { (s: Double) in CMTime(seconds: s, preferredTimescale: 600) }, area = CGRect(x: 100, y: 200, width: 960, height: 600)
        var log = ClickLog(area: area), pauses = PauseTimeline()
        for (i, c) in clicks.enumerated() { log.press(at: 1000 + c.time + (i > 0 ? 40 : 0), CGPoint(x: area.minX + c.point.x * area.width, y: area.maxY - c.point.y * area.height)) }
        pauses.pause(at: host(1003))
        log.press(at: 1020, CGPoint(x: 900, y: 700))
        pauses.resume(at: host(1043))
        try FileManager.default.copyItem(at: dir.appendingPathComponent("grid.mp4"), to: dir.appendingPathComponent("paused.mp4"))
        try await make("paused", 1920, 1200, 12, 30, path: ZoomPath(clicks: log.clicks(on: pauses, from: host(1000)), duration: 12))

        for (name, rate) in [("grid", 30), ("minute", 60), ("4k", 60)] {
            lines.append("\(name) in the strip: " + (try await play(dir.appendingPathComponent("\(name).mp4"), VideoZoom(path: ZoomPath(clicks: clicks, duration: 10), rate: rate, isOn: true))))
        }

        for (name, range) in [("gif", nil), ("gif-cut", TrimRange(start: 2.51, end: 6.77))] {
            let zoom = VideoZoom(path: ZoomPath(clicks: clicks, duration: 12), rate: 15, isOn: true), start = Date()
            let size = try await GIFMaker.make(from: dir.appendingPathComponent("grid.mp4"), to: dir.appendingPathComponent("\(name).gif"), fps: 15, maxWidth: 800, range: range, zoom: zoom)
            lines.append(String(format: "%@: %dx%d, took %.2f s", name, size.width, size.height, Date().timeIntervalSince(start)))
        }
        return lines
    }

    /// Six seconds as the strip plays them, with all the movements in it: how many different pictures come in time.
    private static func play(_ url: URL, _ zoom: VideoZoom) async throws -> String {
        let still = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        still.videoComposition = try await zoom.composition(for: still.asset, isPlaying: true)
        still.requestedTimeToleranceBefore = .zero
        still.requestedTimeToleranceAfter = .zero
        let picture = try await still.image(at: CMTime(value: 5, timescale: 2)).image
        try NSBitmapImageRep(cgImage: picture).representation(using: .png, properties: [:])?.write(to: url.deletingPathExtension().appendingPathExtension("strip.png"))
        let item = AVPlayerItem(asset: AVURLAsset(url: url)), output = AVPlayerItemVideoOutput(pixelBufferAttributes: nil), player = AVPlayer(playerItem: item)
        item.videoComposition = try await zoom.composition(for: item.asset, isPlaying: true)
        item.add(output)
        player.isMuted = true
        try await Snapshot.wait("the player") { item.status != .unknown }
        player.play()
        try await Snapshot.wait("the first picture") { output.hasNewPixelBuffer(forItemTime: item.currentTime()) }
        let start = Date(), from = item.currentTime().seconds
        var shown = Set<Double>(), gap = 0.0, last: Double?
        while Date().timeIntervalSince(start) < 6 {
            var time = CMTime.zero
            if output.hasNewPixelBuffer(forItemTime: item.currentTime()), output.copyPixelBuffer(forItemTime: item.currentTime(), itemTimeForDisplay: &time) != nil {
                if let last { gap = max(gap, time.seconds - last) }
                last = time.seconds
                shown.insert(time.seconds)
            }
            try await Task.sleep(nanoseconds: 2_000_000)
        }
        let length = item.currentTime().seconds - from
        player.pause()
        return String(format: "%dx%d, %d pictures of %.0f in %.2f s, longest step %.0f ms", picture.width, picture.height, shown.count, length * Double(zoom.rate), length, gap * 1000)
    }

    /// Events that are made but not sent: nothing is typed on this Mac. What they give depends on its keyboard layout, so letters are only checked
    /// on one that has them where a US one has.
    private static func keys() throws -> [String] {
        var reader = KeyReader(), lines = ["may see the keys of other apps: \(KeysOverlay.isAllowed)"]
        func read(_ code: CGKeyCode, _ flags: CGEventFlags = [], _ choice: KeysChoice = .all) throws -> PressedKey? {
            guard let raw = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true) else { throw Failure(errorDescription: "no key event") }
            raw.flags = flags
            guard let e = NSEvent(cgEvent: raw) else { throw Failure(errorDescription: "no key event") }
            return reader.read(e, choice: choice)
        }
        let fixed: [(CGKeyCode, CGEventFlags, PressedKey)] = [(36, [], .caps(["Return"])), (123, [.maskSecondaryFn, .maskNumericPad], .caps(["←"])), (96, .maskSecondaryFn, .caps(["F5"])), (53, [], .caps(["Esc"])),
                                                              (49, [], .text(" ")), (49, .maskCommand, .caps(["⌘", "Space"])), (48, [.maskCommand, .maskShift], .caps(["⇧", "⌘", "Tab"]))]
        for (code, flags, wanted) in fixed {
            let got = try read(code, flags)
            guard got == wanted else { throw Failure(errorDescription: "key \(code) gives \(String(describing: got)) and not \(wanted)") }
        }
        guard try read(1) == .text("s"), try read(14) == .text("e") else { return lines + ["another keyboard layout: letters are not checked"] }
        let letters = [try read(1, [.maskCommand, .maskShift], .shortcuts), try read(8, .maskControl, .shortcuts), try read(1, .maskShift), try read(1, [], .shortcuts), try read(18, [.maskCommand, .maskAlternate])]
        guard letters == [.caps(["⇧", "⌘", "S"]), .caps(["⌃", "C"]), .text("S"), nil, .caps(["⌥", "⌘", "1"])] else { throw Failure(errorDescription: "letters give \(letters)") }
        let accent = try read(14, .maskAlternate), letter = try read(14)
        lines.append("Option E and then E: \(String(describing: accent)), \(String(describing: letter))")
        return lines
    }

    static func count(_ media: AVMediaType, in url: URL) async throws -> Int {
        let asset = AVURLAsset(url: url), reader = try AVAssetReader(asset: asset)
        guard let track = try await asset.loadTracks(withMediaType: media).first else { return 0 }
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
        reader.add(output)
        reader.startReading()
        var n = 0
        while let sample = output.copyNextSampleBuffer() { n += CMSampleBufferGetNumSamples(sample) }
        return n
    }

    private static func span(of media: AVMediaType, in url: URL) async throws -> Double {
        let asset = AVURLAsset(url: url)
        guard let track = try await asset.loadTracks(withMediaType: media).first else { return 0 }
        return try await track.load(.timeRange).duration.seconds
    }

    /// A numbered grid with small text and thin lines, like a screen. As ScreenCaptureKit does it there is only a frame when something
    /// changes: a dot goes round for part of the time. `isWide` has the colours of a Mac's own screen. The sound comes in as in a recording, with a beep at every click.
    static func write(_ url: URL, width: Int, height: Int, seconds: Double, rate: Int, clicks: [ZoomClick], isWide: Bool = false) async throws {
        let video = url.deletingPathExtension().appendingPathExtension("video.mp4"), first = CMTime(value: 1000, timescale: 1)
        try? FileManager.default.removeItem(at: video)
        let writer = try AVAssetWriter(outputURL: video, fileType: .mp4)
        var settings = ScreenRecorder.videoSettings(width: width, height: height, rate: rate)
        if isWide { settings[AVVideoColorPropertiesKey] = [AVVideoColorPrimariesKey: AVVideoColorPrimaries_P3_D65, AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2, AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2] }
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: settings)
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: ScreenRecorder.pixelFormat, kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height])
        writer.add(input)
        guard writer.startWriting() else { throw writer.error ?? Failure(errorDescription: "no video") }
        writer.startSession(atSourceTime: first)
        guard let grid = drawGrid(width: width, height: height) else { throw Failure(errorDescription: "no grid") }
        for i in 0..<Int(seconds * Double(rate)) {
            let t = Double(i) / Double(rate)
            guard i == 0 || Int(t) % 3 != 2 else { continue } // every third second the screen stands still
            try await Snapshot.wait("the grid") { input.isReadyForMoreMediaData || writer.status != .writing }
            var made: CVPixelBuffer?
            if let pool = adaptor.pixelBufferPool { CVPixelBufferPoolCreatePixelBuffer(nil, pool, &made) }
            guard let made, paint(grid, at: t, clicks: clicks, into: made) else { throw Failure(errorDescription: "no frame") }
            adaptor.append(made, withPresentationTime: first + CMTime(value: CMTimeValue(i), timescale: CMTimeScale(rate)))
        }
        input.markAsFinished()
        writer.endSession(atSourceTime: first + CMTime(seconds: seconds, preferredTimescale: 600))
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? Failure(errorDescription: "the grid is not finished") }

        let sound = AudioTrackWriter(url: url.deletingPathExtension().appendingPathExtension("m4a"))
        for i in 0..<Int(seconds * 100) {
            try await Snapshot.wait("the beeps") { sound.isReady }
            let t = Double(i) / 100, isBeep = clicks.contains { t >= $0.time - 0.001 && t < $0.time + 0.1 }
            sound.append(Snapshot.tone(frames: 480, rate: 48_000, channels: 2, interleaved: true, at: first + CMTime(value: CMTimeValue(i), timescale: 100), hz: 880, amplitude: isBeep ? 0.5 : 0), start: first, muted: false)
        }
        let file: URL? = await withCheckedContinuation { done in sound.finish(at: first + CMTime(seconds: seconds, preferredTimescale: 600)) { done.resume(returning: $0) } }
        try await AudioMerge.merge(video: video, sounds: [file].compactMap { $0 }, into: url)
        for old in [video, file].compactMap({ $0 }) { try? FileManager.default.removeItem(at: old) }
    }

    private static func drawGrid(width w: Int, height h: Int) -> CGImage? {
        guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue) else { return nil }
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        let cols = 12, rows = 8, cw = CGFloat(w) / CGFloat(cols), ch = CGFloat(h) / CGFloat(rows)
        for r in 0..<rows {
            for c in 0..<cols {
                let cell = CGRect(x: CGFloat(c) * cw, y: CGFloat(h) - CGFloat(r + 1) * ch, width: cw, height: ch)
                NSColor(hue: CGFloat(c) / CGFloat(cols), saturation: 0.25, brightness: 1 - 0.05 * CGFloat(r % 2), alpha: 1).setFill()
                cell.fill()
                NSColor(white: 0.25, alpha: 1).setFill()
                CGRect(x: cell.minX.rounded(), y: cell.minY, width: 1, height: ch).fill()
                CGRect(x: cell.minX, y: cell.minY.rounded(), width: cw, height: 1).fill()
                NSAttributedString(string: "\(r + 1)\(Character(UnicodeScalar(65 + c)!))", attributes: [.font: NSFont.systemFont(ofSize: ch * 0.3, weight: .bold), .foregroundColor: NSColor.black]).draw(at: CGPoint(x: cell.minX + cw * 0.1, y: cell.minY + ch * 0.45))
                NSAttributedString(string: "Small words, 12 px", attributes: [.font: NSFont.systemFont(ofSize: 12), .foregroundColor: NSColor.black]).draw(at: CGPoint(x: cell.minX + cw * 0.1, y: cell.minY + ch * 0.2))
            }
        }
        return ctx.makeImage()
    }

    /// The grid, a dot that goes round, the time, and a cross at a click for half a second.
    private static func paint(_ grid: CGImage, at t: Double, clicks: [ZoomClick], into buffer: CVPixelBuffer) -> Bool {
        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
        let w = CVPixelBufferGetWidth(buffer), h = CVPixelBufferGetHeight(buffer), size = CGSize(width: w, height: h)
        guard let ctx = CGContext(data: CVPixelBufferGetBaseAddress(buffer), width: w, height: h, bitsPerComponent: 8, bytesPerRow: CVPixelBufferGetBytesPerRow(buffer), space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue) else { return false }
        ctx.draw(grid, in: CGRect(origin: .zero, size: size))
        let r = size.height / 40, at = CGPoint(x: size.width * (0.5 + 0.4 * cos(t)), y: size.height * (0.5 + 0.4 * sin(t)))
        ctx.setFillColor(CGColor(srgbRed: 0.9, green: 0.2, blue: 0.1, alpha: 1))
        ctx.fillEllipse(in: CGRect(x: at.x - r, y: at.y - r, width: 2 * r, height: 2 * r))
        for c in clicks where t >= c.time - 0.001 && t < c.time + 0.5 {
            let p = CGPoint(x: c.point.x * size.width, y: (1 - c.point.y) * size.height)
            ctx.setStrokeColor(CGColor(srgbRed: 0.36, green: 0.36, blue: 0.94, alpha: 1))
            ctx.setLineWidth(r / 4)
            ctx.strokeEllipse(in: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r))
        }
        return true
    }
}
