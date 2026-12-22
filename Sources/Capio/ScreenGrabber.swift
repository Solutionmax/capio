import AppKit
import ScreenCaptureKit

/// One display, frozen at the moment the shortcut was pressed.
struct FrozenScreen {
    let screen: NSScreen
    let image: CGImage
    let scale: CGFloat
    /// Normal windows on this display, front to back, in view points (top left origin).
    let windows: [CGRect]
    /// The app of each of those windows.
    var names: [String] = []
}

/// The app a capture was taken of, for the overview.
struct SourceApp {
    let name: String
    let id: String?
    var pid: pid_t = 0
}

enum ScreenGrabber {
    static var hasPermission: Bool { CGPreflightScreenCaptureAccess() }

    @discardableResult
    static func requestPermission() -> Bool { CGRequestScreenCaptureAccess() }

    @MainActor
    static func grabAll() async throws -> [FrozenScreen] {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        let me = content.applications.filter { $0.processID == getpid() }
        let windows = windowList()
        var out: [FrozenScreen] = []
        for screen in NSScreen.screens {
            guard let id = screen.displayID, let display = content.displays.first(where: { $0.displayID == id }) else { continue }
            let filter = Scenes.isPlaying
                ? SCContentFilter(display: display, including: content.applications.filter { Scenes.belongs($0) && $0.processID != getpid() }, exceptingWindows: [])
                : SCContentFilter(display: display, excludingApplications: me, exceptingWindows: [])
            let scale = screen.backingScaleFactor
            let cfg = SCStreamConfiguration()
            cfg.width = Int(screen.frame.width * scale)
            cfg.height = Int(screen.frame.height * scale)
            cfg.showsCursor = false
            cfg.captureResolution = .best
            let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: cfg)
            let bounds = CGDisplayBounds(id)
            let local = windows.filter { $0.frame.intersects(bounds) }
            out.append(FrozenScreen(screen: screen, image: image, scale: scale, windows: local.map { $0.frame.offsetBy(dx: -bounds.minX, dy: -bounds.minY) },
                                    names: local.map(\.app)))
        }
        return out
    }

    /// The frontmost normal window under `point` (CG global space), captured on its own with see through corners and
    /// without its shadow (`WindowShadow` adds one). Nil when no normal window is there.
    @MainActor
    static func grabWindow(at point: CGPoint) async throws -> (image: CGImage, scale: CGFloat, frame: CGRect)? {
        guard let id = windowList().first(where: { $0.frame.contains(point) })?.id else { return nil }
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let window = content.windows.first(where: { $0.windowID == id }) else { return nil }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let scale = CGFloat(filter.pointPixelScale)
        let cfg = SCStreamConfiguration()
        cfg.width = Int((filter.contentRect.width * scale).rounded())
        cfg.height = Int((filter.contentRect.height * scale).rounded())
        cfg.ignoreShadowsSingleWindow = true
        cfg.shouldBeOpaque = false
        cfg.showsCursor = false
        cfg.captureResolution = .best
        let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: cfg)
        return (image, scale, window.frame)
    }

    /// The app a picture of `rect` (Cocoa screen coordinates) was taken of: the one whose window is on top in the middle of it,
    /// else the one in front. Capio itself never is, it only happens to be active while choosing.
    @MainActor
    static func app(under rect: CGRect?) -> SourceApp? {
        let list = windowList()
        let top = NSScreen.screens.first?.frame.maxY ?? 0
        let middle = rect.map { CGPoint(x: $0.midX, y: top - $0.midY) }
        guard let hit = middle.flatMap({ m in list.first { $0.frame.contains(m) } }) ?? list.first else { return nil }
        let app = NSRunningApplication(processIdentifier: hit.pid)
        return SourceApp(name: app?.localizedName ?? hit.app, id: app?.bundleIdentifier, pid: hit.pid)
    }

    /// Normal windows of other apps, front to back: frames in CG global space (top left of the main display), with their window number and the app's name.
    private static func windowList() -> [(id: CGWindowID, frame: CGRect, app: String, pid: pid_t)] {
        guard let info = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]]
        else { return [] }
        let pid = Int(getpid())
        return info.compactMap { w in
            guard (w[kCGWindowLayer as String] as? Int) == 0,
                  let owner = w[kCGWindowOwnerPID as String] as? Int, owner != pid,
                  (w[kCGWindowAlpha as String] as? Double ?? 1) > 0,
                  let number = w[kCGWindowNumber as String] as? Int,
                  let d = w[kCGWindowBounds as String] as? NSDictionary,
                  let r = CGRect(dictionaryRepresentation: d),
                  r.width > 40, r.height > 40 else { return nil }
            return (CGWindowID(number), r, w[kCGWindowOwnerName as String] as? String ?? "", pid_t(owner))
        }
    }
}
