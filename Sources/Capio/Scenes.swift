import AppKit
import CapioCore
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers

/// `Capio --scenes <dir> [--screen <name>] [--only <scene>,<scene>]` with CAPIO_DATA_DIR set: plays the real app over
/// whatever is on the screen and photographs it, real glass and all. For the pictures in the README. Unlike the snapshot
/// run it needs Screen Recording. Settings and captures live in a place of their own, the user's stay untouched.
@MainActor
enum Scenes {
    struct Failure: LocalizedError { let errorDescription: String? }

    static func runIfAsked() -> Bool {
        guard let path = argument("--scenes") else { return false }
        guard Prefs.dataDir != nil else { log.error("--scenes needs CAPIO_DATA_DIR"); exit(2) }
        let dir = URL(fileURLWithPath: path, isDirectory: true)
        Snapshot.stayAwake()
        Task {
            do {
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                guard CGPreflightScreenCaptureAccess() else { throw Failure(errorDescription: "no Screen Recording permission for this build") }
                let name = argument("--screen")
                guard let screen = name.map({ n in NSScreen.screens.first { $0.localizedName == n } }) ?? NSScreen.main else {
                    throw Failure(errorDescription: "no screen \(name ?? ""), there are: \(NSScreen.screens.map(\.localizedName))")
                }
                let stage = SceneStage(screen: screen, dir: dir, only: argument("--only").map { Set($0.split(separator: ",").map(String.init)) })
                try await BarScenes.play(stage)
                try await CaptureScenes.play(stage)
                try await RecordingScenes.play(stage)
                try await PaneScenes.play(stage)
                try await SettingsScenes.play(stage)
                try await GuideScenes.play(stage)
                try await MoreScenes.play(stage)
                try "ok\n".write(to: dir.appendingPathComponent("DONE.txt"), atomically: true, encoding: .utf8)
                exit(0)
            } catch {
                log.error("scenes failed: \(error.localizedDescription)")
                try? "\(error.localizedDescription)\n".write(to: dir.appendingPathComponent("FAILED.txt"), atomically: true, encoding: .utf8)
                exit(1)
            }
        }
        return true
    }

    static let isPlaying = CommandLine.arguments.contains("--scenes")

    /// Only Capio and the stage tool are in the pictures, never what else happens to be open on that Mac.
    static func belongs(_ app: SCRunningApplication) -> Bool { app.processID == getpid() || app.applicationName == "stage" }

    /// The same for a window of another app from `CGWindowListCopyWindowInfo`. The wallpaper of the stage is a window too, but nothing to click in.
    static func belongs(_ window: [String: Any]) -> Bool {
        window[kCGWindowOwnerName as String] as? String == "stage" && window[kCGWindowName as String] as? String != "wall.png"
    }

    private static func argument(_ name: String) -> String? {
        let args = CommandLine.arguments
        return args.firstIndex(of: name).flatMap { $0 + 1 < args.count ? args[$0 + 1] : nil }
    }
}

/// The screen the scenes play on.
@MainActor
final class SceneStage {
    let screen: NSScreen
    private let dir: URL
    private let only: Set<String>?

    init(screen: NSScreen, dir: URL, only: Set<String>?) {
        self.screen = screen; self.dir = dir; self.only = only
    }

    /// Whether this scene was asked for (all of them without `--only`).
    func wants(_ scene: String) -> Bool { only?.contains(scene) ?? true }

    func wait(_ seconds: Double) async { try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000)) }

    /// A point on this screen (top left origin) in Cocoa's coordinates.
    func cocoa(_ p: CGPoint) -> CGPoint { CGPoint(x: screen.frame.minX + p.x, y: screen.frame.maxY - p.y) }

    /// Puts the pointer somewhere on this screen (top left origin).
    func point(at p: CGPoint) {
        guard let id = screen.displayID else { return }
        let b = CGDisplayBounds(id)
        CGWarpMouseCursorPosition(CGPoint(x: b.minX + p.x, y: b.minY + p.y))
    }

    /// Says in `<name>.txt` what a scene saw.
    func note(_ text: String, _ name: String) throws {
        try (text + "\n").write(to: dir.appendingPathComponent(name + ".txt"), atomically: true, encoding: .utf8)
    }

    /// A file a scene made, next to the pictures.
    func keep(_ data: Data, _ file: String) throws { try data.write(to: dir.appendingPathComponent(file)) }

    /// The whole screen with Capio's own windows in it, saved as `<name>.png`.
    func shoot(_ name: String, cursor: Bool = false) async throws {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let display = content.displays.first(where: { $0.displayID == screen.displayID }) else { throw Scenes.Failure(errorDescription: "no display") }
        let cfg = SCStreamConfiguration()
        cfg.width = Int(screen.frame.width * screen.backingScaleFactor)
        cfg.height = Int(screen.frame.height * screen.backingScaleFactor)
        cfg.showsCursor = cursor
        cfg.captureResolution = .best
        // Naming who may be in it would be shorter, and so would naming windows, but then macOS leaves the blur out of the glass.
        let others = content.applications.filter { !Scenes.belongs($0) }
        // Leaving out another Capio that is open leaves this one out too, macOS goes by the bundle id; its windows then have to be named.
        let hasTwin = others.contains { $0.bundleIdentifier == Bundle.main.bundleIdentifier }
        let own = hasTwin ? content.windows.filter { $0.owningApplication?.processID == getpid() } : []
        let filter = SCContentFilter(display: display, excludingApplications: others, exceptingWindows: own)
        filter.includeMenuBar = false
        let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: cfg)
        let url = dir.appendingPathComponent(name + ".png")
        guard let out = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else { throw Scenes.Failure(errorDescription: "can not write \(name)") }
        CGImageDestinationAddImage(out, image, nil)
        guard CGImageDestinationFinalize(out) else { throw Scenes.Failure(errorDescription: "can not write \(name)") }
    }
}
