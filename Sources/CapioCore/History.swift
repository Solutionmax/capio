import Foundation

public enum CaptureKind: String, Codable, CaseIterable, Sendable {
    case screenshot, screencast, gif

    public var fileExtension: String {
        switch self {
        case .screenshot: return "png"
        case .screencast: return "mp4"
        case .gif: return "gif"
        }
    }

    public var badge: String { fileExtension.uppercased() }

    /// "Screenshot", "Screencast", "GIF": in notices and window titles.
    public var title: String {
        switch self {
        case .screenshot: return "Screenshot"
        case .screencast: return "Screencast"
        case .gif: return "GIF"
        }
    }
}

/// One capture on disk, plus where it went in Amfora.
public struct CaptureRecord: Codable, Equatable, Identifiable, Sendable {
    public let id: UUID
    public let fileName: String
    public let kind: CaptureKind
    public let createdAt: Date
    public let bytes: Int64
    public let pixelWidth: Int
    public let pixelHeight: Int
    public let duration: Double?
    public let link: String?
    public let amforaFileId: String?
    public let amforaShareId: String?
    public let ocrText: String?
    /// When the link was made; nil for links from before 0.5, which count from `createdAt`.
    public let uploadedAt: Date?
    /// 1.0: the app the picture was taken of, by name and bundle identifier. Nil when that is not known.
    public let app: String?
    public let appID: String?

    /// A link lives a week; then the share and the file leave Amfora and the capture stays on this Mac only.
    public static let linkLifetime: TimeInterval = 7 * 86_400

    public init(id: UUID = UUID(), fileName: String, kind: CaptureKind, createdAt: Date, bytes: Int64,
                pixelWidth: Int, pixelHeight: Int, duration: Double? = nil, link: String? = nil,
                amforaFileId: String? = nil, amforaShareId: String? = nil, ocrText: String? = nil, uploadedAt: Date? = nil,
                app: String? = nil, appID: String? = nil) {
        self.id = id; self.fileName = fileName; self.kind = kind; self.createdAt = createdAt; self.bytes = bytes
        self.pixelWidth = pixelWidth; self.pixelHeight = pixelHeight; self.duration = duration; self.link = link
        self.amforaFileId = amforaFileId; self.amforaShareId = amforaShareId; self.ocrText = ocrText
        self.uploadedAt = uploadedAt; self.app = app; self.appID = appID
    }

    /// Taller than any screen: a full page, shown and opened as a long picture.
    public var isLong: Bool { kind == .screenshot && pixelWidth > 0 && Double(pixelHeight) / Double(pixelWidth) > 2.2 }

    public func uploaded(link: String, fileId: String, shareId: String, at date: Date = Date()) -> CaptureRecord {
        CaptureRecord(id: id, fileName: fileName, kind: kind, createdAt: createdAt, bytes: bytes,
                      pixelWidth: pixelWidth, pixelHeight: pixelHeight, duration: duration, link: link,
                      amforaFileId: fileId, amforaShareId: shareId, ocrText: ocrText, uploadedAt: date, app: app, appID: appID)
    }

    /// A link from before 0.5 has no upload time; it gets its own week from `now` instead of vanishing at once.
    public func stampingLegacyLink(_ now: Date) -> CaptureRecord {
        guard link != nil, uploadedAt == nil else { return self }
        return CaptureRecord(id: id, fileName: fileName, kind: kind, createdAt: createdAt, bytes: bytes,
                             pixelWidth: pixelWidth, pixelHeight: pixelHeight, duration: duration, link: link,
                             amforaFileId: amforaFileId, amforaShareId: amforaShareId, ocrText: ocrText, uploadedAt: now, app: app, appID: appID)
    }

    /// Whether the link belongs to the Amfora at `base` (the address in Settings may have changed since).
    public func linkIsOn(_ base: URL) -> Bool {
        guard let link, let host = URL(string: link)?.host else { return false }
        return host == base.host
    }

    /// Whether the link is a week old and should be taken off Amfora.
    public func linkExpired(now: Date) -> Bool {
        guard link != nil else { return false }
        return now.timeIntervalSince(uploadedAt ?? createdAt) >= Self.linkLifetime
    }

    /// "6 days left", "3 hours left" for a capture with a link; nil without one. Rounded up, so a fresh link has 7 days.
    public func linkTimeLeft(now: Date) -> String? {
        guard link != nil else { return nil }
        let left = Self.linkLifetime - now.timeIntervalSince(uploadedAt ?? createdAt)
        guard left > 0 else { return "Ends soon" } // due; the hourly sweep takes it down
        let hours = Int((left / 3_600).rounded(.up))
        if hours < 24 { return hours == 1 ? "1 hour left" : "\(hours) hours left" }
        let days = Int((left / 86_400).rounded(.up))
        return days == 1 ? "1 day left" : "\(days) days left"
    }

    public func withoutUpload() -> CaptureRecord {
        CaptureRecord(id: id, fileName: fileName, kind: kind, createdAt: createdAt, bytes: bytes,
                      pixelWidth: pixelWidth, pixelHeight: pixelHeight, duration: duration, ocrText: ocrText, app: app, appID: appID)
    }

    /// The same capture after Trim Video: new size and length, the link (to the old video) left as it was.
    public func trimmed(bytes newBytes: Int64, duration newDuration: Double) -> CaptureRecord {
        CaptureRecord(id: id, fileName: fileName, kind: kind, createdAt: createdAt, bytes: newBytes,
                      pixelWidth: pixelWidth, pixelHeight: pixelHeight, duration: newDuration, link: link,
                      amforaFileId: amforaFileId, amforaShareId: amforaShareId, ocrText: ocrText, uploadedAt: uploadedAt, app: app, appID: appID)
    }

    public func with(ocrText text: String) -> CaptureRecord {
        CaptureRecord(id: id, fileName: fileName, kind: kind, createdAt: createdAt, bytes: bytes,
                      pixelWidth: pixelWidth, pixelHeight: pixelHeight, duration: duration, link: link,
                      amforaFileId: amforaFileId, amforaShareId: amforaShareId, ocrText: text, uploadedAt: uploadedAt, app: app, appID: appID)
    }
}

/// What runs on captures right now. Some work must not overlap on one capture: a link made while the file is being
/// trimmed would upload the old video and then sit on the trimmed one; a trim during an upload swaps the file under it.
public struct CaptureWork: Equatable, Sendable {
    public private(set) var uploading: Set<UUID> = []
    public private(set) var trimming: Set<UUID> = []

    public init() {}

    public func isUploading(_ id: UUID) -> Bool { uploading.contains(id) }
    public func isTrimming(_ id: UUID) -> Bool { trimming.contains(id) }
    /// Uploading and trimming both need the file to themselves; deleting waits for either.
    public func isBusy(_ id: UUID) -> Bool { isUploading(id) || isTrimming(id) }

    /// Starts an upload; false (nothing changes) while that capture is uploading or being trimmed.
    public mutating func beginUpload(_ id: UUID) -> Bool {
        guard !isBusy(id) else { return false }
        uploading.insert(id)
        return true
    }

    /// Starts a trim; false (nothing changes) while that capture is uploading or being trimmed.
    public mutating func beginTrim(_ id: UUID) -> Bool {
        guard !isBusy(id) else { return false }
        trimming.insert(id)
        return true
    }

    public mutating func endUpload(_ id: UUID) { uploading.remove(id) }
    public mutating func endTrim(_ id: UUID) { trimming.remove(id) }
}

struct HistoryFile: Codable {
    let version: Int
    let records: [CaptureRecord]
}

/// The capture index. Newest first. Writes are atomic; a file it cannot read is set aside, never overwritten.
public final class HistoryStore {
    public let indexURL: URL
    public private(set) var records: [CaptureRecord]
    /// Set when the index could not be read and was moved to this path.
    public private(set) var setAside: URL?

    public init(indexURL: URL) {
        self.indexURL = indexURL
        self.records = []
        guard let data = try? Data(contentsOf: indexURL) else { return }
        if let file = try? Self.decoder.decode(HistoryFile.self, from: data) {
            records = file.records.sorted { $0.createdAt > $1.createdAt }
        } else {
            let aside = indexURL.deletingPathExtension()
                .appendingPathExtension("unreadable-\(Int(Date().timeIntervalSince1970)).json")
            try? FileManager.default.moveItem(at: indexURL, to: aside)
            setAside = aside
        }
    }

    public func record(id: UUID) -> CaptureRecord? { records.first { $0.id == id } }

    public func add(_ r: CaptureRecord) throws {
        try commit([r] + records.filter { $0.id != r.id })
    }

    public func replace(_ r: CaptureRecord) throws {
        guard records.contains(where: { $0.id == r.id }) else { return }
        try commit(records.map { $0.id == r.id ? r : $0 })
    }

    public func remove(id: UUID) throws {
        try commit(records.filter { $0.id != id })
    }

    private func commit(_ next: [CaptureRecord]) throws {
        try FileManager.default.createDirectory(at: indexURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        let data = try Self.encoder.encode(HistoryFile(version: 1, records: next))
        try data.write(to: indexURL, options: .atomic)
        records = next
    }

    /// Captures whose link is a week old, in the order given.
    public static func expiredLinks(_ records: [CaptureRecord], now: Date) -> [CaptureRecord] {
        records.filter { $0.linkExpired(now: now) }
    }

    /// Filter by kind, by having a public link, and a free text query over the name, the app, the link and the recognised text.
    public static func filter(_ records: [CaptureRecord], kind: CaptureKind?, query: String, publicOnly: Bool = false) -> [CaptureRecord] {
        let q = query.trimmingCharacters(in: .whitespaces)
        return records.filter { r in
            guard kind == nil || r.kind == kind else { return false }
            guard !publicOnly || r.link != nil else { return false }
            guard !q.isEmpty else { return true }
            let hay = [r.fileName, r.app ?? "", r.link ?? "", r.ocrText ?? ""].joined(separator: "\n")
            return hay.range(of: q, options: [.caseInsensitive, .diacriticInsensitive]) != nil
        }
    }

    /// What the given captures take on disk together, for the footer of the overview.
    public static func totalBytes(_ records: [CaptureRecord]) -> Int64 {
        records.reduce(0) { $0 + max($1.bytes, 0) }
    }

    static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.dateEncodingStrategy = .iso8601
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        return e
    }()

    static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }()
}

public enum CaptureNaming {
    static let formatter: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd 'at' HH.mm.ss"
        return f
    }()

    /// "Capio 2026-11-21 at 10.42.31.png", with " (2)" and up when the name is taken.
    /// `ext` is for a screenshot saved as something other than PNG.
    public static func fileName(kind: CaptureKind, ext: String? = nil, date: Date, isTaken: (String) -> Bool) -> String {
        let stem = "Capio \(formatter.string(from: date))"
        let ext = ext ?? kind.fileExtension
        let first = "\(stem).\(ext)"
        guard isTaken(first) else { return first }
        let n = (2...).first { !isTaken("\(stem) (\($0)).\(ext)") } ?? 2
        return "\(stem) (\(n)).\(ext)"
    }

    /// "214 KB", "1.2 MB".
    public static func size(_ bytes: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
    }

    /// "Today 10:42", "Yesterday 16:20", "Thu 19 Nov"; with the year once it is another year.
    public static func when(_ date: Date, now: Date = Date(), calendar: Calendar = .current) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_GB")
        f.calendar = calendar
        f.timeZone = calendar.timeZone
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: date), to: calendar.startOfDay(for: now)).day ?? 0
        if days == 0 || days == 1 {
            f.dateFormat = "HH:mm"
            return "\(days == 0 ? "Today" : "Yesterday") \(f.string(from: date))"
        }
        f.dateFormat = calendar.component(.year, from: date) == calendar.component(.year, from: now) ? "EEE d MMM" : "d MMM yyyy"
        return f.string(from: date)
    }

    /// "Screencast 30 Nov 10:42": a capture in a window title.
    public static func title(_ r: CaptureRecord, calendar: Calendar = .current) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_GB")
        f.calendar = calendar
        f.timeZone = calendar.timeZone
        f.dateFormat = "d MMM HH:mm"
        return "\(r.kind.title) \(f.string(from: r.createdAt))"
    }

    /// The second line of the saved notice: "On this Mac · 1.2 MB · copied to the clipboard" for a screenshot,
    /// "On this Mac · 196 MB · 12:27" for a screencast or GIF.
    public static func savedDetail(_ r: CaptureRecord) -> String {
        let parts = ["On this Mac", size(r.bytes)]
        guard r.kind != .screenshot else { return (parts + ["copied to the clipboard"]).joined(separator: " · ") }
        return (parts + (r.duration.map { [duration($0)] } ?? [])).joined(separator: " · ")
    }

    /// "64% of 196 MB" while a link is being made.
    public static func uploadProgress(_ p: Double, bytes: Int64) -> String {
        "\(Int((min(max(p, 0), 1) * 100).rounded()))% of \(size(bytes))"
    }

    /// "0:48", "2:10", "1:02:03".
    public static func duration(_ seconds: Double) -> String {
        let s = Int(seconds.rounded())
        return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
    }
}
