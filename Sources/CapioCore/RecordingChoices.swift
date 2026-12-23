import Foundation

/// Which microphone a screencast records, as stored under `micDevice`: "off", "" for the system default,
/// or the unique ID of one device.
public enum MicChoice: Equatable, Sendable {
    case off
    case systemDefault
    case device(String)

    public init(stored: String) {
        switch stored {
        case "off": self = .off
        case "": self = .systemDefault
        default: self = .device(stored)
        }
    }

    public var stored: String {
        switch self {
        case .off: return "off"
        case .systemDefault: return ""
        case .device(let id): return id
        }
    }

    public var isOn: Bool { self != .off }

    /// The stored choice, or for someone coming from 0.7 (no `micDevice` yet) what the old toggle
    /// "Microphone on when a screencast starts" said. That toggle was on unless switched off.
    public static func resolve(stored: String?, legacyMicOn: Bool?) -> MicChoice {
        if let stored { return MicChoice(stored: stored) }
        return legacyMicOn == false ? .off : .systemDefault
    }
}

/// Which camera the webcam bubble shows, as stored under `camDevice`: "" for the system default, or the unique ID
/// of one camera.
public enum CameraChoice {
    /// The camera to open: the stored one while it is connected, else the system default. Nil without any camera.
    public static func resolve(stored: String, connected: [String], systemDefault: String?) -> String? {
        !stored.isEmpty && connected.contains(stored) ? stored : systemDefault ?? connected.first
    }
}

/// Sound from the Mac itself, stored under `systemAudio`.
public enum SystemAudio: String, CaseIterable, Sendable {
    case off, all, app

    public var title: String {
        switch self {
        case .off: return "Off"
        case .all: return "All apps"
        case .app: return "One app"
        }
    }

    /// Nothing stored, or something unknown, is off: a screencast never gets sound nobody asked for.
    public init(stored: String?) {
        self = stored.flatMap(SystemAudio.init(rawValue:)) ?? .off
    }
}

/// Seconds counted down before a screencast or GIF starts.
public enum Countdown {
    public static let choices = [0, 3, 5, 10]
    public static let standard = 3

    /// Nothing stored means the standard 3, and so does a number that is no longer a choice.
    public static func value(stored: Int?) -> Int {
        guard let stored else { return standard }
        return choices.contains(stored) ? stored : standard
    }

    /// The clock chip in the ready bar: Off, 3, 5, 10 and round again.
    public static func next(after seconds: Int) -> Int {
        guard let i = choices.firstIndex(of: seconds) else { return standard }
        return choices[(i + 1) % choices.count]
    }

    /// "Off" or "3 s", for the chip.
    public static func title(_ seconds: Int) -> String { seconds == 0 ? "Off" : "\(seconds) s" }

    /// Where a running countdown of `total` seconds is after `elapsed` seconds: the number on screen,
    /// how far the ring has run through this second (0 to 1), and whether it is over.
    public static func state(total: Int, elapsed: Double) -> (number: Int, progress: Double, done: Bool) {
        guard elapsed < Double(total) else { return (0, 1, true) }
        let gone = max(elapsed, 0)
        let whole = gone.rounded(.down)
        return (total - Int(whole), gone - whole, false)
    }
}

/// The size of a file as the recording bar shows it: decimal units like Finder, short.
public enum RecordingSize {
    public static func text(bytes: Int64) -> String {
        let mb = Double(max(bytes, 0)) / 1_000_000
        if mb < 10 { return String(format: "%.1f MB", mb) }
        if mb < 999.5 { return "\(Int(mb.rounded())) MB" }
        let gb = mb / 1000
        return gb < 10 ? String(format: "%.1f GB", gb) : "\(Int(gb.rounded())) GB"
    }
}

/// Whether an app plays sound, from the bundle IDs of the processes that run audio output right now.
/// Apps often play through a helper ("com.google.Chrome.helper" for Chrome), so a helper counts for its app.
public enum SoundMatch {
    public static func isPlaying(_ bundleID: String, playing: Set<String>) -> Bool {
        guard !bundleID.isEmpty else { return false }
        return playing.contains(bundleID) || playing.contains { $0.hasPrefix(bundleID + ".") }
    }
}

/// Which keys are shown in a video. What is typed stays out of it unless the user asks for it.
public enum KeysChoice: String, CaseIterable, Sendable {
    case off, shortcuts, all

    public init(stored: String?) { self = stored.flatMap(KeysChoice.init) ?? .off }

    public var title: String {
        switch self {
        case .off: return "Off"
        case .shortcuts: return "Shortcuts"
        case .all: return "All keys"
        }
    }
}
