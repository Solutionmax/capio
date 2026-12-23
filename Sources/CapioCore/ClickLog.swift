import CoreGraphics
import CoreMedia

/// Where the mouse was pressed while recording. Only in memory, and only until the recording is saved.
///
/// The times are those of the host clock, as macOS stamps its events and ScreenCaptureKit its frames. What they are on the
/// recording's own clock is known afterwards, when every pause is.
public struct ClickLog: Sendable {
    private struct Press: Sendable {
        let time: Double
        let point: CGPoint
    }

    private let area: CGRect
    private var presses: [Press] = []
    /// Where a button went down, until it comes up.
    private var down: CGPoint?
    /// Let go this many points further on is a drag: where it ends counts too.
    static let drag: CGFloat = 24

    /// `area` in Cocoa screen coordinates.
    public init(area: CGRect) { self.area = area }

    /// `time` in seconds of the host clock, `p` in Cocoa screen coordinates. Outside the area nothing is kept.
    public mutating func press(at time: Double, _ p: CGPoint) {
        down = p // also outside: a drag can end in the area
        add(time, p)
    }

    public mutating func release(at time: Double, _ p: CGPoint) {
        defer { down = nil }
        guard let down, hypot(p.x - down.x, p.y - down.y) >= Self.drag else { return }
        add(time, p)
    }

    private mutating func add(_ time: Double, _ p: CGPoint) {
        guard area.width > 0, area.height > 0, area.contains(p) else { return }
        presses.append(Press(time: time, point: CGPoint(x: (p.x - area.minX) / area.width, y: (area.maxY - p.y) / area.height)))
    }

    /// On the recording's own clock, that started with the frame at `first`. A click during a pause is not in the video.
    public func clicks(on timeline: PauseTimeline, from first: CMTime) -> [ZoomClick] {
        presses.compactMap { press in
            let host = CMTime(seconds: press.time, preferredTimescale: 1_000_000)
            guard timeline.offset(at: host) != nil else { return nil }
            let time = (timeline.position(at: host) - first).seconds
            return time >= 0 ? ZoomClick(time: time, point: press.point) : nil
        }
    }
}
