import AppKit
import AVFoundation
import CapioCore
import ScreenCaptureKit

/// `Capio --record-check <dir>`: a real recording of a small corner of the screen, to see that the picture leaves
/// Capio's own windows out and keeps the ones that belong in it. Needs Screen Recording, unlike the snapshot run.
/// Three squares show for a few seconds: a magenta one that stands for the control bar (must not be in the video),
/// a green one that stands for the webcam bubble (must be in it) and a blue one that stands for the overlay with
/// the ready bar, which closes just before the recording starts (must not be in the first frame). The video is thrown away; `record-check.txt`
/// says what was seen.
@MainActor
enum RecordCheck {
    struct Failure: LocalizedError { let errorDescription: String? }

    static func runIfAsked() -> Bool {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: "--record-check"), i + 1 < args.count else { return false }
        let dir = URL(fileURLWithPath: args[i + 1], isDirectory: true)
        Snapshot.stayAwake()
        Task {
            do {
                try await run(into: dir)
                try "ok\n".write(to: dir.appendingPathComponent("DONE.txt"), atomically: true, encoding: .utf8)
                exit(0)
            } catch {
                log.error("record check failed: \(error.localizedDescription)")
                try? "\(error.localizedDescription)\n".write(to: dir.appendingPathComponent("FAILED.txt"), atomically: true, encoding: .utf8)
                exit(1)
            }
        }
        return true
    }

    nonisolated static let side: CGFloat = 80

    static func run(into dir: URL) async throws {
        guard let screen = NSScreen.main else { throw Failure(errorDescription: "no screen") }
        guard CGPreflightScreenCaptureAccess() else { throw Failure(errorDescription: "no Screen Recording permission for this build") }
        // Display points, top left origin: three squares side by side under the menu bar.
        let rect = CGRect(x: 40, y: 60, width: 3 * side, height: side)
        let hidden = square(.magenta, screen: screen, x: rect.minX, y: rect.minY)
        let shown = square(.green, screen: screen, x: rect.minX + side, y: rect.minY)
        // Stands for the overlay with the ready bar and the countdown: on screen until just before the recording starts.
        let closing = square(.blue, screen: screen, x: rect.minX + 2 * side, y: rect.minY)
        // A grey card under the three, in the picture: where a square stays out the video shows grey, whatever the
        // desktop picture behind it is (a blue wallpaper there read as the overlay).
        let card = square(.gray, screen: screen, x: rect.minX, y: rect.minY, width: rect.width)
        card.level = .floating
        defer { [hidden, shown, closing, card].forEach { $0.orderOut(nil) } }
        card.orderFrontRegardless()
        hidden.orderFrontRegardless()
        shown.orderFrontRegardless()
        guard let id = screen.displayID else { throw Failure(errorDescription: "no display") }

        var lines = ["macOS \(ProcessInfo.processInfo.operatingSystemVersionString)"]

        closing.orderFrontRegardless()
        try await Task.sleep(nanoseconds: 400_000_000)
        closing.orderOut(nil)
        let content = try await RecordingSession.content(listing: [hidden, shown, card])
        guard let display = content.displays.first(where: { $0.displayID == id }) else { throw Failure(errorDescription: "no display") }
        let filter = RecordingSession.pictureFilter(display: display, content: content, showing: [shown, card])
        let after = try await record(rect: rect, screen: screen, filter: filter, blink: shown, to: dir.appendingPathComponent("record-check.mp4"))
        lines.append("Capio among the apps on screen: \(content.applications.contains { $0.processID == getpid() })")
        lines.append(describe(after))
        try (lines.joined(separator: "\n") + "\n").write(to: dir.appendingPathComponent("record-check.txt"), atomically: true, encoding: .utf8)

        let wrong = after.filter { $0.barInPicture || !$0.bubbleInPicture || $0.overlayInPicture }
        guard wrong.isEmpty, !after.isEmpty else {
            throw Failure(errorDescription: "the picture is wrong in \(wrong.count) of \(after.count) frames: " + describe(after))
        }
        guard Prefs.dataDir != nil else { return }
        lines += try await clicks(into: dir)
        lines += try await flow()
        try (lines.joined(separator: "\n") + "\n").write(to: dir.appendingPathComponent("record-check.txt"), atomically: true, encoding: .utf8)
    }

    struct Look {
        let seconds: Double
        let barInPicture: Bool
        let bubbleInPicture: Bool
        let overlayInPicture: Bool
    }

    private static func describe(_ looks: [Look]) -> String {
        looks.map { "\(String(format: "%.2f", $0.seconds)) s bar \($0.barInPicture ? "IN" : "out") bubble \($0.bubbleInPicture ? "in" : "OUT") overlay \($0.overlayInPicture ? "IN" : "out")" }.joined(separator: ", ")
    }

    /// Records `rect` for a second with `filter`, changes the green square halfway (so there are frames after the
    /// first one), and looks at the first frame, the middle and the end.
    private static func record(rect: CGRect, screen: NSScreen, filter: SCContentFilter, blink: NSWindow, to movie: URL) async throws -> [Look] {
        defer { try? FileManager.default.removeItem(at: movie) }
        let recorder = ScreenRecorder(output: movie)
        do {
            try await recorder.start(rect: rect, scale: screen.backingScaleFactor, filter: filter, micDevice: nil, computer: .none, fps: 30, size: .original)
        } catch {
            await recorder.cancel()
            throw error
        }
        try await Task.sleep(nanoseconds: 500_000_000)
        blink.backgroundColor = NSColor(srgbRed: 0, green: 0.8, blue: 0, alpha: 1)
        try await Task.sleep(nanoseconds: 500_000_000)
        blink.backgroundColor = .green
        let result = try await recorder.stop()

        let generator = AVAssetImageGenerator(asset: AVURLAsset(url: movie))
        generator.requestedTimeToleranceBefore = .zero
        generator.requestedTimeToleranceAfter = .zero
        var looks: [Look] = []
        for seconds in [0, result.seconds / 2, max(0, result.seconds - 0.1)] {
            let image = try await generator.image(at: CMTime(seconds: seconds, preferredTimescale: 600)).image
            let left = hue(of: image, x: 1.0 / 6), middle = hue(of: image, x: 0.5), right = hue(of: image, x: 5.0 / 6)
            looks.append(Look(seconds: seconds, barInPicture: left.strong && abs(left.degrees - 300) < 40,
                              bubbleInPicture: middle.strong && abs(middle.degrees - 120) < 40,
                              overlayInPicture: right.strong && abs(right.degrees - 240) < 40))
        }
        return looks
    }

    private static func square(_ color: NSColor, screen: NSScreen, x: CGFloat, y: CGFloat, width: CGFloat = side) -> NSWindow {
        let frame = NSRect(x: screen.frame.minX + x, y: screen.frame.maxY - y - side, width: width, height: side)
        let w = NSWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
        w.backgroundColor = color
        w.ignoresMouseEvents = true
        w.hasShadow = false
        w.level = .statusBar
        w.isReleasedWhenClosed = false
        w.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        return w
    }

    /// The colour around a point (`x` 0...1 across, halfway down), as a hue; `strong` when it is a real colour
    /// and not grey, dark or washed out.
    static func hue(of image: CGImage, x: CGFloat, y: CGFloat = 0.5) -> (degrees: CGFloat, strong: Bool) {
        var pixel = [UInt8](repeating: 0, count: 4)
        guard let ctx = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return (0, false) }
        // A block of 9 x 9 pixels around the point, averaged into one.
        let w = CGFloat(image.width), h = CGFloat(image.height)
        guard let block = image.cropping(to: CGRect(x: w * x - 4, y: h * y - 4, width: 9, height: 9)) else { return (0, false) }
        ctx.interpolationQuality = .medium
        ctx.draw(block, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        let color = NSColor(srgbRed: CGFloat(pixel[0]) / 255, green: CGFloat(pixel[1]) / 255, blue: CGFloat(pixel[2]) / 255, alpha: 1)
        return (color.hueComponent * 360, color.saturationComponent > 0.4 && color.brightnessComponent > 0.4)
    }
}
