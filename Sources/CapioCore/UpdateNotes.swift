import Foundation

/// One line of the update feed as the update window shows it: a short name with the rest under it, and what it is about.
public struct UpdateNote: Equatable, Sendable {
    /// What a note is about, for the picture next to it.
    public enum Topic: CaseIterable, Sendable {
        case camera, clipboard, page, sound, drawing, look, recording, sharing, keys, updates, other

        /// Words that start like this belong to it.
        var stems: [String] {
            switch self {
            case .camera: return ["camera", "webcam"]
            case .clipboard: return ["clipboard", "copied", "copy", "copies", "paste"]
            case .page: return ["page", "scroll"]
            case .sound: return ["sound", "microphone", "audio", "volume"]
            case .drawing: return ["draw", "arrow", "highlight", "colour", "color"]
            case .look: return ["dark", "light", "appearance", "animation"]
            case .recording: return ["record", "video", "gif", "trim", "screencast"]
            case .sharing: return ["link", "share", "sharing", "upload", "amfora", "server"]
            case .keys: return ["shortcut", "key"]
            case .updates: return ["update"]
            case .other: return []
            }
        }
    }

    /// Longer than this is not a name but a story.
    public static let longestTitle = 60

    /// Nil when the note does not start with something short enough.
    public let title: String?
    public let text: String
    public let topic: Topic

    init(_ note: String, avoiding taken: Set<Topic> = []) {
        var rest = note.trimmingCharacters(in: .whitespacesAndNewlines)
        if rest.lowercased().hasPrefix("new: ") { rest = String(rest.dropFirst(5)) }
        rest = rest.prefix(1).uppercased() + rest.dropFirst()
        topic = Self.topic(of: rest, avoiding: taken)
        let first = rest.range(of: ". ").map { String(rest[..<$0.lowerBound]) } ?? Self.undotted(rest)
        guard first.count <= Self.longestTitle else { title = nil; text = Self.undotted(rest); return }
        title = first
        text = Self.undotted(String(rest.dropFirst(first.count + 1)).trimmingCharacters(in: .whitespaces))
    }

    /// All notes of a release. Neighbours get a different picture when their words allow it.
    public static func all(_ notes: [String]) -> [UpdateNote] {
        notes.reduce(into: []) { list, note in list.append(UpdateNote(note, avoiding: Set(list.map(\.topic)))) }
    }

    /// The first word that says what it is about, passing over the topics that are taken.
    private static func topic(of text: String, avoiding taken: Set<Topic>) -> Topic {
        let words = text.lowercased().split { !$0.isLetter }
        let found = words.compactMap { w in Topic.allCases.first { $0.stems.contains(where: w.hasPrefix) } }
        return found.first { !taken.contains($0) } ?? found.first ?? .other
    }

    /// One sentence goes without its full stop; two or more keep them.
    private static func undotted(_ s: String) -> String { s.hasSuffix(".") && !s.contains(". ") ? String(s.dropLast()) : s }
}

extension UpdateInfo {
    /// "1.0" for 1.0.0; anything else stays as it is.
    public static func short(_ version: String) -> String {
        let parts = version.split(separator: ".", omittingEmptySubsequences: false)
        return parts.count == 3 && parts[2] == "0" ? parts[0...1].joined(separator: ".") : version
    }

    /// "24 MB", and "2.1 MB" under ten.
    public static func megabytes(_ bytes: Int) -> String { "\(megabytes(bytes, like: bytes)) MB" }

    /// Without the unit, with as many digits as `total` has: "11" of "24", "1.3" of "2.1".
    public static func megabytes(_ bytes: Int, like total: Int) -> String {
        String(format: total < 9_950_000 ? "%.1f" : "%.0f", Double(bytes) / 1_000_000)
    }
}
