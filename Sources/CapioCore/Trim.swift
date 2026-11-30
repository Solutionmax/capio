import Foundation

/// The part of a video that stays, in seconds from the start.
public struct TrimRange: Equatable, Sendable {
    public let start: Double
    public let end: Double

    public init(start: Double, end: Double) {
        self.start = start
        self.end = end
    }

    public var length: Double { end - start }

    public static func whole(_ duration: Double) -> TrimRange { TrimRange(start: 0, end: max(duration, 0)) }
}

/// The sums behind the Trim Video window: where the handles may go and what the result weighs.
public enum TrimMath {
    /// A trimmed video keeps at least this much, so a slip of the mouse cannot leave an empty file.
    public static let minLength: Double = 1
    /// Closer than this to the edges counts as the whole video (a frame at 60 a second is 0.017 s).
    static let wholeSlack: Double = 0.05

    /// The shortest range there may be: one second, or the whole video when it is shorter than that.
    public static func minimum(duration: Double) -> Double { min(minLength, max(duration, 0)) }

    /// Both ends inside the video and at least `minimum` apart; the start gives way first.
    public static func clamp(_ r: TrimRange, duration: Double) -> TrimRange {
        let d = max(duration, 0)
        let gap = minimum(duration: d)
        let end = min(max(r.end, gap), d)
        let start = min(max(r.start, 0), end - gap)
        return TrimRange(start: start, end: end)
    }

    /// The yellow start handle moved to `t`: the end stays where it is.
    public static func moveStart(_ r: TrimRange, to t: Double, duration: Double) -> TrimRange {
        let end = clamp(r, duration: duration).end
        return TrimRange(start: min(max(t, 0), end - minimum(duration: duration)), end: end)
    }

    /// The yellow end handle moved to `t`: the start stays where it is.
    public static func moveEnd(_ r: TrimRange, to t: Double, duration: Double) -> TrimRange {
        let start = clamp(r, duration: duration).start
        return TrimRange(start: start, end: max(min(t, max(duration, 0)), start + minimum(duration: duration)))
    }

    /// Nothing cut off: Save then keeps the file as it is.
    public static func isWhole(_ r: TrimRange, duration: Double) -> Bool {
        r.start <= wholeSlack && r.end >= duration - wholeSlack
    }

    /// The new size, in proportion to the part that stays. A screen recording has a fairly even bit rate.
    public static func estimatedBytes(_ bytes: Int64, range r: TrimRange, duration: Double) -> Int64 {
        guard duration > 0, bytes > 0 else { return bytes }
        let share = min(max(r.length / duration, 0), 1)
        return Int64((Double(bytes) * share).rounded())
    }

    /// The time under a point of the filmstrip, `x` from its left edge in a strip `width` wide.
    public static func time(atX x: Double, width: Double, duration: Double) -> Double {
        guard width > 0, duration > 0 else { return 0 }
        return min(max(x / width, 0), 1) * duration
    }

    /// Where a time sits in the filmstrip, from its left edge.
    public static func x(of t: Double, width: Double, duration: Double) -> Double {
        guard duration > 0 else { return 0 }
        return min(max(t / duration, 0), 1) * width
    }

    /// Playing goes from the start handle when the playhead is outside the part that stays, or at its end.
    public static func playFrom(_ playhead: Double, range r: TrimRange) -> Double {
        playhead < r.start || playhead >= r.end - 0.05 ? r.start : playhead
    }

    /// The notice after Save. A video with a link says the link still shows the old, uncut video (it may have been
    /// trimmed to cut something out) and offers to delete the link; the link itself is left alone.
    public static func notice(_ r: CaptureRecord) -> (title: String, detail: String, offersDeleteLink: Bool) {
        let title = "\(r.kind.title) trimmed"
        guard r.link != nil else { return (title, CaptureNaming.savedDetail(r), false) }
        return (title, "The link still shows the old video.", true)
    }

    /// "Length 12:27 · 196 MB (was 201 MB)", as parts so the window can set the numbers in bold.
    public static func lengthParts(_ r: TrimRange, bytes: Int64, duration: Double) -> (length: String, size: String, was: String) {
        (CaptureNaming.duration(r.length), CaptureNaming.size(estimatedBytes(bytes, range: r, duration: duration)), CaptureNaming.size(bytes))
    }
}
