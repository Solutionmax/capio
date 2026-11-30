import CoreMedia

/// Pauses on the host clock, and where a sample lands on the recording's own timeline. A sample taken during a
/// pause is dropped; later ones move back by every pause before them, so the files have no gap. The times come
/// from the host clock (ScreenCaptureKit stamps every buffer with it), never from the last video frame: a still
/// screen sends no frames, so that frame can be seconds older than the pause.
public struct PauseTimeline: Sendable {
    private var closed: [Span] = []
    private var openStart: CMTime?

    private struct Span: Sendable {
        let start: CMTime
        let end: CMTime
    }

    public init() {}

    public var isPaused: Bool { openStart != nil }

    public mutating func pause(at t: CMTime) {
        guard openStart == nil else { return }
        openStart = t
    }

    public mutating func resume(at t: CMTime) {
        guard let start = openStart else { return }
        openStart = nil
        if t > start { closed.append(Span(start: start, end: t)) }
    }

    /// How far a sample taken at host time `t` moves back; nil when it falls inside a pause.
    public func offset(at t: CMTime) -> CMTime? {
        pauseStart(containing: t) == nil ? pausedBefore(t) : nil
    }

    /// The recording's own time at host time `t`; inside a pause, the moment that pause began.
    public func position(at t: CMTime) -> CMTime {
        let p = pauseStart(containing: t) ?? t
        return p - pausedBefore(p)
    }

    private func pauseStart(containing t: CMTime) -> CMTime? {
        if let s = openStart, t >= s { return s }
        return closed.first { t >= $0.start && t < $0.end }?.start
    }

    /// Time spent in pauses that were over by `t`.
    private func pausedBefore(_ t: CMTime) -> CMTime {
        closed.filter { $0.end <= t }.reduce(CMTime.zero) { $0 + ($1.end - $1.start) }
    }
}

/// The AAC file a sound source is written to: the source's own sample rate and channels where AAC takes them,
/// so a 44.1 kHz stereo USB microphone or a 16 kHz headset needs no conversion in the writer.
public enum SoundFormat {
    /// Sample rates AAC encodes.
    public static let aacRates: [Double] = [8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000]

    /// Rate, channels and bit rate for a source of `sampleRate` Hz with `channels` channels. The bit rate is only
    /// set at 44.1 kHz and up (96 kbps mono, 128 kbps stereo); below that the encoder picks one that fits the rate.
    public static func aac(sampleRate: Double, channels: Int) -> (sampleRate: Double, channels: Int, bitRate: Int?) {
        let rate = aacRates.contains(sampleRate) ? sampleRate : 48_000
        let ch = min(max(channels, 1), 2)
        let bitRate = rate >= 44_100 ? (ch == 1 ? Quality.micBitRate : Quality.mixBitRate) : nil
        return (rate, ch, bitRate)
    }
}
