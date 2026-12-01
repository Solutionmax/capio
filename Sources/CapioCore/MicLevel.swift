import Foundation

/// How much louder a quiet microphone goes into the video. A call app turns your voice up before it sends it, so
/// the people in the call sound loud in a recording and you sound soft: the microphone itself comes in as it is.
/// Fed with every sample of the microphone file after Stop; never turns a voice down.
public struct MicLevel {
    /// The level speech is brought to (RMS), about -20 dBFS.
    public static let target: Float = 0.1
    /// Loud moments stay under this after the gain, about -1 dBFS.
    public static let ceiling: Float = 0.89
    /// Never more than this (+18 dB): beyond it the room noise is what you hear.
    public static let maxGain: Float = 8
    /// A stretch quieter than this is the room, not a voice (about -50 dBFS).
    public static let gate: Float = 0.003
    /// Seconds of sound that are judged together.
    public static let stretch = 0.05

    private let window: Int
    private var fill = 0
    private var sum: Float = 0
    private var top: Float = 0
    private var activeSum: Double = 0
    private var peaks: [Float] = []

    /// `samplesPerSecond` counts every channel: 96 000 for 48 kHz stereo.
    public init(samplesPerSecond: Int) {
        window = max(1, Int(Double(samplesPerSecond) * Self.stretch))
    }

    public mutating func add(_ samples: UnsafeBufferPointer<Float>) {
        for v in samples {
            sum += v * v
            top = max(top, abs(v))
            fill += 1
            if fill == window { close() }
        }
    }

    public mutating func add(_ samples: [Float]) {
        samples.withUnsafeBufferPointer { add($0) }
    }

    private mutating func close() {
        let rms = (sum / Float(fill)).squareRoot()
        if rms >= Self.gate {
            activeSum += Double(rms * rms)
            peaks.append(top)
        }
        fill = 0
        sum = 0
        top = 0
    }

    /// RMS of the stretches with a voice in them; zero when there was none.
    public var speech: Float {
        peaks.isEmpty ? 0 : Float((activeSum / Double(peaks.count)).squareRoot())
    }

    /// The loud moments: the peak that all but the loudest half percent of the stretches stay under.
    /// Limit: a bang louder than that clips for an instant; a limiter would be the next step.
    public var loud: Float {
        guard !peaks.isEmpty else { return 0 }
        let sorted = peaks.sorted()
        return sorted[min(sorted.count - 1, Int(Double(sorted.count) * 0.995))]
    }

    public var gain: Float { Self.gain(speech: speech, loud: loud) }

    public static func gain(speech: Float, loud: Float) -> Float {
        guard speech > 0, loud > 0 else { return 1 }
        return max(1, min(target / speech, maxGain, ceiling / loud))
    }
}
