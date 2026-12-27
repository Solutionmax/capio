import AppKit
import AVFoundation
import CapioCore

/// The last part of `--record-check`: clicks and keys in a real recording. Nothing is clicked or typed on this Mac; both go into the
/// functions the monitors call, with the clock of that moment.
extension RecordCheck {
    /// A square changes colour at the very moment of a click, with a pause in between. The recording has to show it when the log says so.
    /// Both videos stay in `dir`.
    static func clicks(into dir: URL) async throws -> [String] {
        guard let screen = NSScreen.main, let id = screen.displayID else { throw Failure(errorDescription: "no screen") }
        let rect = CGRect(x: 80, y: 90, width: 640, height: 400), area = NSRect(x: screen.frame.minX + rect.minX, y: screen.frame.maxY - rect.maxY, width: rect.width, height: rect.height)
        let page = window(area, .init(white: 0.86, alpha: 1), level: .floating)
        let places = [CGPoint(x: 0.25, y: 0.3), CGPoint(x: 0.75, y: 0.75)]
        let targets = places.map { p in window(NSRect(x: area.minX + p.x * area.width - 30, y: area.maxY - p.y * area.height - 30, width: 60, height: 60), .init(srgbRed: 0, green: 0.5, blue: 0, alpha: 1), level: .init(NSWindow.Level.floating.rawValue + 1)) }
        let watch = ClickWatch(area: area, hasRings: true) { _ in false }, keys = KeysOverlay(area: area, choice: .shortcuts)
        defer { ([page] + targets).forEach { $0.orderOut(nil) }; watch.stop(); keys.stop() }
        let shown = [page] + targets + [watch.rings, keys.panel].compactMap { $0 }
        try await Task.sleep(for: .milliseconds(300))
        let content = try await RecordingSession.content(listing: shown)
        guard let display = content.displays.first(where: { $0.displayID == id }) else { throw Failure(errorDescription: "no display") }
        let whole = dir.appendingPathComponent("clicks.mp4"), zoomed = dir.appendingPathComponent("clicks-zoom.mp4"), recorder = ScreenRecorder(output: whole)
        try await recorder.start(rect: rect, scale: screen.backingScaleFactor, filter: RecordingSession.pictureFilter(display: display, content: content, showing: shown),
                                 micDevice: nil, computer: .none, fps: 60, size: .original)
        func click(_ i: Int) {
            targets[i].backgroundColor = .magenta
            targets[i].displayIfNeeded()
            watch.press(at: ProcessInfo.processInfo.systemUptime, NSPoint(x: area.minX + places[i].x * area.width, y: area.maxY - places[i].y * area.height))
        }
        try await Task.sleep(for: .milliseconds(1500))
        click(0)
        try await Task.sleep(for: .milliseconds(700))
        recorder.setPaused(true)
        try await Task.sleep(for: .milliseconds(600))
        watch.press(at: ProcessInfo.processInfo.systemUptime, NSPoint(x: area.midX, y: area.midY)) // not in the video
        try await Task.sleep(for: .milliseconds(600))
        recorder.setPaused(false)
        // The key caps are on screen before the click: drawn for the first time in the same turn, they hold up the colour of the square.
        try await Task.sleep(for: .milliseconds(600))
        keys.show(.caps(["⌘", "S"]))
        try await Task.sleep(for: .milliseconds(300))
        click(1)
        try await Task.sleep(for: .milliseconds(3200))
        let result = try await recorder.stop()

        let clicks = watch.log.clicks(on: result.timeline, from: result.first)
        guard clicks.count == 2 else { throw Failure(errorDescription: "\(clicks.count) clicks in the log instead of 2") }
        var lines: [String] = []
        for (i, c) in clicks.enumerated() {
            let seen = try await turned(whole, at: places[i], seconds: result.seconds)
            lines.append(String(format: "click %d: in the log at %.3f s, in the video at %.3f s", i + 1, c.time, seen))
            guard abs(seen - c.time) < 0.07 else { throw Failure(errorDescription: "the log and the video do not agree: \(lines)") }
        }
        try? FileManager.default.removeItem(at: zoomed)
        try FileManager.default.copyItem(at: whole, to: zoomed)
        let made = try await VideoTrimmer.trim(zoomed, to: nil, zoom: VideoZoom(path: ZoomPath(clicks: clicks, duration: result.seconds), rate: 60, isOn: true))
        lines.append(String(format: "recorded %.3f s, zoomed %.3f s", result.seconds, made.duration))
        guard abs(made.duration - result.seconds) < 0.05 else { throw Failure(errorDescription: "\(lines)") }
        return lines
    }

    /// The time of the first frame in which the place is magenta. After a pause the frames are not on whole sixtieths, so the frame says it.
    private static func turned(_ url: URL, at p: CGPoint, seconds: Double) async throws -> Double {
        let gen = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        gen.requestedTimeToleranceBefore = .zero
        gen.requestedTimeToleranceAfter = .zero
        for i in 0..<Int(seconds * 60) {
            let frame = try await gen.image(at: CMTime(value: CMTimeValue(i), timescale: 60))
            let look = hue(of: frame.image, x: p.x, y: p.y)
            if look.strong, abs(look.degrees - 300) < 40 { return frame.actualTime.seconds }
        }
        throw Failure(errorDescription: "the click at \(p) is not in the video")
    }

    private static func window(_ frame: NSRect, _ color: NSColor, level: NSWindow.Level) -> NSWindow {
        let w = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
        w.backgroundColor = color
        w.ignoresMouseEvents = true
        w.hasShadow = false
        w.level = level
        w.isReleasedWhenClosed = false
        w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        w.orderFrontRegardless()
        return w
    }

    /// From the red button to the saved file with a zoom in it: a video that loses its first second, and a GIF.
    static func zooms(_ controller: CaptureController, _ library: Library) async throws -> [String] {
        var lines: [String] = []
        defer { Prefs.defaults.removeObject(forKey: Prefs.Key.autoZoom) }
        for kind in [CaptureMode.screencast, .gif] {
            let count = library.records.count, (w, bar) = try await choose(controller, kind)
            w.canvas.keyDown(with: try key(w, "\r", 36))
            w.canvas.keyDown(with: try key(w, "\r", 36))
            try await wait("the recording to start") { controller.isRecording && bar.model.recording.map { $0.elapsed > 1.5 } ?? false }
            guard let watch = controller.session?.clicks else { throw Failure(errorDescription: "nobody looks along for clicks") }
            watch.press(at: ProcessInfo.processInfo.systemUptime, w.cocoa(CGRect(x: area.midX, y: area.midY, width: 0, height: 0)).origin)
            try await wait("the zoom") { bar.model.recording.map { $0.elapsed > 3 } ?? false }
            // By now the bar is small, unless the pointer happens to be near. Going there brings the button back.
            bar.onPointer?(NSPoint(x: bar.panel.frame.midX, y: bar.panel.frame.midY))
            try await wait("the stop button") { bar.model.right == .stop && bar.model.frames[.right] != nil }
            try press(bar, .right)
            try await wait("the film strip of the \(kind)") { TrimStrip.current.map { $0.model.range.end > 2 && NSApp.keyWindow != nil } ?? false }
            guard let strip = TrimStrip.current, strip.model.zoom != nil else { throw Failure(errorDescription: "a \(kind) with a click has no zoom to choose") }
            guard strip.model.isZoomed == (kind == .gif) else { throw Failure(errorDescription: "the switch is not off the first time, or not remembered") }
            strip.model.set(zoom: true)
            let whole = strip.model.duration
            if kind == .screencast { await strip.model.demo(range: TrimRange(start: 1, end: whole), playhead: 1.1) }
            strip.save()
            try await wait("the \(kind) to be saved") { library.records.count == count + 1 && !controller.isBusy }
            guard let r = library.records.first, r.kind == kind.kind, let seconds = r.duration, abs(seconds - (kind == .screencast ? whole - 1 : whole)) < 0.1 else { throw Failure(errorDescription: "the zoomed \(kind) takes \(library.records.first?.duration ?? 0) s of \(whole)") }
            if kind == .screencast {
                let frames = try await ZoomCheck.count(.video, in: library.url(for: r)), wanted = seconds * Double(Prefs.videoRate)
                guard abs(Double(frames) - wanted) < 2 else { throw Failure(errorDescription: "the zoom has \(frames) frames of \(wanted): it is not made again") }
            }
            lines.append("zoomed \(r.kind.title) \(r.pixelWidth) x \(r.pixelHeight), \(String(format: "%.1f", seconds)) s, \(r.bytes) bytes")
        }
        return lines
    }
}
