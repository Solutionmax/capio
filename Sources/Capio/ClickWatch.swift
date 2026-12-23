import AppKit
import CapioCore

/// Looks along where you click in the area while recording: for the zoom, and for a ring in the picture when that is on. It needs no
/// permission. Clicks in windows of Capio do not come here; `isOurs` tells which places are the bar's, whose window lets some through.
@MainActor
final class ClickWatch {
    /// In the video.
    let rings: ClickLayer?
    /// In memory only.
    private(set) var log: ClickLog
    private let area: NSRect
    private var monitor: Any?

    /// `area` in Cocoa screen coordinates.
    init(area: NSRect, hasRings: Bool, isOurs: @escaping (NSPoint) -> Bool) {
        self.area = area
        rings = hasRings ? ClickLayer(frame: area) : nil
        log = ClickLog(area: area)
        rings?.orderFrontRegardless()
        monitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .leftMouseUp]) { [weak self] e in
            let p = NSEvent.mouseLocation
            MainActor.assumeIsolated {
                if e.type == .leftMouseUp { self?.log.release(at: e.timestamp, p) } else if !isOurs(p) { self?.press(at: e.timestamp, p) }
            }
        }
    }

    /// `time` as in an event: seconds since the Mac started.
    func press(at time: TimeInterval, _ p: NSPoint) {
        log.press(at: time, p)
        if area.contains(p) { rings?.ring(at: NSPoint(x: p.x - area.minX, y: p.y - area.minY)) }
    }

    func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        rings?.orderOut(nil)
    }
}
