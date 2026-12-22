import AppKit
import CapioCore
import ScreenCaptureKit

/// Scrolls the page under a point, as if the user did. macOS only lets an app do that with Accessibility.
@MainActor
enum PageScroll {
    static var isAllowed: Bool { AXIsProcessTrusted() || CGPreflightPostEventAccess() }

    /// Asks macOS, which shows its own window with the way to the switch.
    static func ask() {
        _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") { NSWorkspace.shared.open(url) }
    }

    /// One turn of the wheel is never larger than this: some apps throw away what does not look like a hand.
    private static let turn: CGFloat = 120

    /// `points` down the page, up when negative. `at` in CG global space: the event goes to the window there. It takes the pointer
    /// along, so that goes back to where the user has it, over the buttons for instance.
    static func scroll(by points: CGFloat, at: CGPoint) async {
        var left = points.rounded()
        let pointer = CGEvent(source: nil)?.location
        while left != 0 {
            let part = min(max(left, -turn), turn)
            guard let e = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: Int32(-part), wheel2: 0, wheel3: 0) else { return }
            e.location = at
            e.flags = [] // a key the user holds must not turn it into a zoom or a sideways scroll
            e.post(tap: .cghidEventTap)
            left -= part
            try? await Task.sleep(for: .milliseconds(6))
        }
        if let pointer { CGWarpMouseCursorPosition(pointer) }
    }
}

extension PageScroll {
    /// Where the page at `point` ends, in CG global space: well below the screen when it is a long one. Nil when the app does not tell.
    nonisolated static func pageEnd(at point: CGPoint, of pid: pid_t) async -> CGFloat? {
        guard pid > 0, AXIsProcessTrusted() else { return nil }
        // Another app answers, and it may be slow: not on the main thread, and not for long.
        return await Task.detached(priority: .userInitiated) { () -> CGFloat? in
            let app = AXUIElementCreateApplication(pid)
            AXUIElementSetMessagingTimeout(app, 0.4)
            if let end = lookForEnd(in: app, at: point) { return end }
            // A web view only makes its list of what is in it once somebody asks.
            try? await Task.sleep(for: .milliseconds(250))
            return lookForEnd(in: app, at: point)
        }.value
    }

    /// From the window down to what holds the page. A window has more in it than is worth asking for.
    nonisolated private static func lookForEnd(in app: AXUIElement, at point: CGPoint) -> CGFloat? {
        var next = value(app, kAXWindowsAttribute) as? [AXUIElement] ?? [], asked = 0
        while !next.isEmpty, asked < 150 {
            let at = next.removeFirst(), role = value(at, kAXRoleAttribute) as? String
            asked += 1
            guard let box = frame(of: at), box.contains(point) else { continue }
            if role == "AXWebArea" { return box.maxY }
            let inside = value(at, kAXChildrenAttribute) as? [AXUIElement] ?? []
            if role == kAXScrollAreaRole, !inside.contains(where: { value($0, kAXRoleAttribute) as? String == "AXWebArea" }) {
                return (value(at, kAXContentsAttribute) as? [AXUIElement])?.first.flatMap(frame)?.maxY
            }
            next = inside + next
        }
        return nil
    }

    nonisolated private static func value(_ e: AXUIElement, _ name: String) -> CFTypeRef? {
        var v: CFTypeRef?
        return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil
    }

    nonisolated private static func frame(of e: AXUIElement) -> CGRect? {
        var origin = CGPoint.zero, size = CGSize.zero
        guard let p = value(e, kAXPositionAttribute), let s = value(e, kAXSizeAttribute), CFGetTypeID(p) == AXValueGetTypeID(), CFGetTypeID(s) == AXValueGetTypeID(),
              AXValueGetValue(p as! AXValue, .cgPoint, &origin), AXValueGetValue(s as! AXValue, .cgSize, &size), size.height > 0 else { return nil }
        return CGRect(origin: origin, size: size)
    }
}

/// How far the user scrolls over the area. An empty part of a page has nothing to measure with, but the trackpad says how far it went.
/// Looking along with the wheel needs no permission.
@MainActor
final class PageWheel {
    private var monitor: Any?
    /// Points down the page since the last part that is in the picture.
    var sum: CGFloat = 0

    /// `area` in Cocoa screen coordinates.
    init(over area: CGRect) {
        monitor = NSEvent.addGlobalMonitorForEvents(matching: .scrollWheel) { [weak self] e in
            MainActor.assumeIsolated {
                // A wheel with notches counts lines: that says nothing about points.
                guard let self, e.hasPreciseScrollingDeltas, area.contains(e.locationInWindow) else { return } // of another app's window: on the screen
                self.sum -= e.scrollingDeltaY
            }
        }
    }

    func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}

/// Pictures of the area without anything of Capio in them.
@MainActor
final class PageGrabber {
    private let filter: SCContentFilter
    private let config = SCStreamConfiguration()

    init(screen: NSScreen, area: CGRect, scale: CGFloat, hiding windows: [NSWindow]) async throws {
        let content = try await RecordingSession.content(listing: windows)
        guard let display = content.displays.first(where: { $0.displayID == screen.displayID }) else {
            throw ScreenRecorder.Failure(errorDescription: "The screen is gone.")
        }
        filter = RecordingSession.pictureFilter(display: display, content: content, showing: [])
        config.sourceRect = area
        config.width = Int((area.width * scale).rounded())
        config.height = Int((area.height * scale).rounded())
        config.showsCursor = false
        config.captureResolution = .best
    }

    func grab() async throws -> CGImage { try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config) }

    /// The first picture in which nothing moves any more. After scrolling, `after` is what was there before: as long as it still
    /// is, the page may have to start moving. A video in the page never stands still, so there is an end to the waiting.
    func quiet(after: CGImage?, late: TimeInterval = 0.3) async throws -> CGImage {
        let start = Date()
        var last = try await grab()
        while true {
            try await Task.sleep(for: .milliseconds(35))
            let next = try await grab(), was = last, waited = Date().timeIntervalSince(start)
            let (isQuiet, isSame) = await Task.detached(priority: .userInitiated) {
                let quiet = PageStitcher.isQuiet(was, next)
                return (quiet, quiet && (after.map { PageStitcher.isQuiet($0, next) } ?? false))
            }.value
            if isQuiet, !isSame || waited > late { return next }
            if waited > 1.6 { return next }
            last = next
        }
    }
}
