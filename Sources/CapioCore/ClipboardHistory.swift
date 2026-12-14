import CryptoKit
import Foundation

/// One thing that was on the clipboard: a text or a picture. Formatted text keeps its formatting in a file next to it,
/// and a long text keeps all of itself in one too.
public struct ClipItem: Codable, Equatable, Identifiable, Sendable {
    public enum Kind: String, Codable, Sendable { case text, image }

    public let id: UUID
    public let kind: Kind
    /// The text itself, or the start of a long one (see `body`); empty for a picture.
    public let text: String
    /// File name of the whole text in the clipboard folder, when it is longer than `ClipRules.previewLength`.
    public let body: String?
    /// File name of the PNG in the clipboard folder, for a picture.
    public let image: String?
    /// File name and pasteboard type of the formatted version (RTF or HTML) of a text, when the app gave one.
    public let rich: String?
    public let richType: String?
    /// The app the copy came from.
    public let app: String
    public let date: Date
    public let pinned: Bool
    public let pixelWidth: Int
    public let pixelHeight: Int
    public let bytes: Int
    /// SHA 256 of the text or the PNG: the same thing copied again moves up instead of showing twice.
    public let digest: String

    public init(id: UUID = UUID(), kind: Kind, text: String = "", body: String? = nil, image: String? = nil, rich: String? = nil, richType: String? = nil,
                app: String, date: Date, pinned: Bool = false, pixelWidth: Int = 0, pixelHeight: Int = 0, bytes: Int, digest: String) {
        self.id = id; self.kind = kind; self.text = text; self.body = body; self.image = image; self.rich = rich; self.richType = richType
        self.app = app; self.date = date; self.pinned = pinned; self.pixelWidth = pixelWidth; self.pixelHeight = pixelHeight
        self.bytes = bytes; self.digest = digest
    }

    func with(date: Date? = nil, pinned: Bool? = nil) -> ClipItem {
        ClipItem(id: id, kind: kind, text: text, body: body, image: image, rich: rich, richType: richType, app: app,
                 date: date ?? self.date, pinned: pinned ?? self.pinned, pixelWidth: pixelWidth, pixelHeight: pixelHeight,
                 bytes: bytes, digest: digest)
    }

    /// The files this item owns in the clipboard folder.
    var files: [String] { [image, rich, body].compactMap { $0 } }

    /// A text that is one web address and nothing else.
    public var isLink: Bool {
        guard kind == .text else { return false }
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty, t.rangeOfCharacter(from: .whitespacesAndNewlines) == nil, let url = URL(string: t),
              let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else { return false }
        return !(url.host ?? "").isEmpty
    }

    /// What the row shows: the text on one line, or "Image, 1240 × 680".
    public var title: String {
        if kind == .image { return "Image, \(pixelWidth) × \(pixelHeight)" }
        return text.trimmingCharacters(in: .whitespacesAndNewlines)
            .split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }.joined(separator: " ")
    }

    /// One formatter for every row: making one costs far more than using it.
    private static let clock: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_GB")
        f.dateFormat = "HH:mm"
        return f
    }()

    /// "Mail · 21:14", with the size for a picture.
    public func detail(now: Date = Date(), calendar: Calendar = .current) -> String {
        let f = Self.clock
        f.calendar = calendar
        f.timeZone = calendar.timeZone
        let when = calendar.isDate(date, inSameDayAs: now) ? f.string(from: date) : CaptureNaming.when(date, now: now, calendar: calendar)
        return ([app] + (kind == .image ? [CaptureNaming.size(Int64(bytes))] : []) + [when]).filter { !$0.isEmpty }.joined(separator: " · ")
    }
}

/// The tabs above the list.
public enum ClipFilter: String, CaseIterable, Sendable {
    case all, text, links, images, pinned

    public var title: String {
        switch self {
        case .all: return "All"
        case .text: return "Text"
        case .links: return "Links"
        case .images: return "Images"
        case .pinned: return "Pinned"
        }
    }
}

/// The rules of the clipboard history, without the pasteboard or the disk.
public enum ClipRules {
    public static let keepChoices = [20, 50, 100, 200]
    public static let standardKeep = 100
    /// Days an item stays; 0 is for ever.
    public static let dayChoices = [1, 7, 30, 0]
    public static let standardDays = 30
    /// A picture (or the formatting of a text) larger than this is not remembered.
    public static let maxBytes = 10_000_000
    /// A text larger than this is not remembered.
    public static let maxTextBytes = 1_000_000
    /// A text up to this many characters lives in the index; of a longer one only this much, the rest in a file.
    /// So the index stays small however much is copied. Limit: search sees this start of a long text, not all of it.
    public static let previewLength = 300
    /// How long a skipped password is still skipped when it comes back without its mark.
    public static let secretEcho: TimeInterval = 3

    /// Pasteboard types password managers and macOS put on a copy that should not be kept (nspasteboard.org).
    public static let secretTypes: Set<String> = ["org.nspasteboard.ConcealedType", "org.nspasteboard.TransientType", "org.nspasteboard.AutoGeneratedType"]

    public static func isSecret(types: [String]) -> Bool { types.contains(where: secretTypes.contains) }

    public static func keep(stored: Int?) -> Int { stored.flatMap { keepChoices.contains($0) ? $0 : nil } ?? standardKeep }
    public static func days(stored: Int?) -> Int { stored.flatMap { dayChoices.contains($0) ? $0 : nil } ?? standardDays }

    /// True for a copy that is the password skipped a moment ago, written again without its mark (a tool that shares
    /// the clipboard does that). After `secretEcho` seconds the same text counts as an ordinary copy again.
    public static func isSecretEcho(_ digest: String?, of secret: (digest: String, at: Date)?, now: Date) -> Bool {
        guard let digest, let secret else { return false }
        return digest == secret.digest && now.timeIntervalSince(secret.at) < secretEcho
    }

    /// A copied text as an item, with the files that go next to it. Nil for an empty text or one over the limit.
    public static func textItem(id: UUID = UUID(), _ text: String, rich: (name: String, type: String)? = nil, app: String, date: Date)
        -> (item: ClipItem, files: [String: Data])? {
        let data = Data(text.utf8)
        guard data.count <= maxTextBytes, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        let long = text.count > previewLength
        let body = long ? "\(id).txt" : nil
        let shown = long ? String(text.drop(while: \.isWhitespace).prefix(previewLength)) : text
        let item = ClipItem(id: id, kind: .text, text: shown, body: body, rich: rich?.name, richType: rich?.type, app: app, date: date,
                            bytes: data.count, digest: digest(data))
        return (item, body.map { [$0: data] } ?? [:])
    }

    public static func digest(_ data: Data) -> String { SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined() }

    /// Pinned items first, then the newest.
    public static func ordered(_ items: [ClipItem]) -> [ClipItem] {
        items.sorted { $0.pinned != $1.pinned ? $0.pinned : $0.date > $1.date }
    }

    /// `item` added. The same content again moves the old item up and `item` is not used: the old one keeps its pin,
    /// its files and the app it first came from (a tool that shares the clipboard writes every copy a second time).
    public static func adding(_ item: ClipItem, to items: [ClipItem]) -> (items: [ClipItem], reused: Bool) {
        if let old = items.first(where: { $0.digest == item.digest && $0.kind == item.kind }) {
            return (ordered(items.map { $0.id == old.id ? old.with(date: item.date) : $0 }), true)
        }
        return (ordered(items + [item]), false)
    }

    /// What stays: every pinned item, and of the others the newest `keep` that are not older than `days` days.
    public static func trimmed(_ items: [ClipItem], keep: Int, days: Int, now: Date) -> [ClipItem] {
        var left = keep
        return ordered(items).filter { item in
            if item.pinned { return true }
            if days > 0, now.timeIntervalSince(item.date) > Double(days) * 86_400 { return false }
            left -= 1
            return left >= 0
        }
    }

    public static func filter(_ items: [ClipItem], _ filter: ClipFilter, query: String) -> [ClipItem] {
        let q = query.trimmingCharacters(in: .whitespaces)
        return items.filter { item in
            switch filter {
            case .all: break
            case .text: guard item.kind == .text, !item.isLink else { return false }
            case .links: guard item.isLink else { return false }
            case .images: guard item.kind == .image else { return false }
            case .pinned: guard item.pinned else { return false }
            }
            guard !q.isEmpty else { return true }
            return "\(item.title)\n\(item.app)".range(of: q, options: [.caseInsensitive, .diacriticInsensitive]) != nil
        }
    }

    /// "42 items · 30 days" under the list.
    public static func footer(count: Int, days: Int) -> String {
        let items = count == 1 ? "1 item" : "\(count) items"
        return days == 0 ? items : "\(items) · \(days == 1 ? "1 day" : "\(days) days")"
    }

    /// Where the list opens: its top left corner at the mouse, moved so all of it stays on the screen.
    /// Cocoa coordinates (y up); returns the window's origin (bottom left).
    public static func origin(mouse: CGPoint, size: CGSize, visible: CGRect) -> CGPoint {
        let x = min(max(mouse.x, visible.minX), max(visible.maxX - size.width, visible.minX))
        let y = min(max(mouse.y - size.height, visible.minY), max(visible.maxY - size.height, visible.minY))
        return CGPoint(x: x, y: y)
    }
}

struct ClipFile: Codable {
    let version: Int
    let items: [ClipItem]
}

/// The clipboard history on disk: `clipboard.json` and a folder with the pictures and long texts, readable only by
/// the user. It never leaves this Mac.
public final class ClipStore {
    public let indexURL: URL
    public let folder: URL
    public private(set) var items: [ClipItem]

    public init(indexURL: URL) {
        self.indexURL = indexURL
        folder = indexURL.deletingLastPathComponent().appendingPathComponent("clipboard", isDirectory: true)
        let file = (try? Data(contentsOf: indexURL)).flatMap { try? HistoryStore.decoder.decode(ClipFile.self, from: $0) }
        items = ClipRules.ordered(file?.items ?? [])
        sweep(keeping: Set(items.flatMap(\.files)))
    }

    public func url(for name: String) -> URL { folder.appendingPathComponent(name) }

    /// All of an item's text: from its file for a long one.
    public func text(of item: ClipItem) -> String {
        item.body.flatMap { try? String(contentsOf: url(for: $0), encoding: .utf8) } ?? item.text
    }

    /// Adds a copy and trims. `files` are the picture, the long text or the formatting, written only when the content is new.
    public func add(_ item: ClipItem, files: [String: Data] = [:], keep: Int, days: Int, now: Date = Date()) throws {
        let added = ClipRules.adding(item, to: items)
        let fresh = added.reused ? [:] : files
        do {
            if !fresh.isEmpty { try makeFolder() }
            for (name, data) in fresh { try write(data, to: url(for: name)) }
            try commit(ClipRules.trimmed(added.items, keep: keep, days: days, now: now))
        } catch {
            // Without its row in the index a file would stay for good.
            for name in fresh.keys { try? FileManager.default.removeItem(at: url(for: name)) }
            throw error
        }
    }

    public func trim(keep: Int, days: Int, now: Date = Date()) throws {
        let next = ClipRules.trimmed(items, keep: keep, days: days, now: now)
        if next != items { try commit(next) }
    }

    public func setPinned(_ pinned: Bool, id: UUID) throws {
        try commit(ClipRules.ordered(items.map { $0.id == id ? $0.with(pinned: pinned) : $0 }))
    }

    public func remove(id: UUID) throws { try commit(items.filter { $0.id != id }) }

    /// Clear History: everything goes, pinned items too, and whatever else is in the folder.
    public func clear() throws {
        try commit([])
        sweep(keeping: [])
    }

    /// Removes the files in the clipboard folder that no item names: left by a crash between two writes, or by an
    /// index that could not be read.
    private func sweep(keeping kept: Set<String>) {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        for name in names where !kept.contains(name) { try? FileManager.default.removeItem(at: url(for: name)) }
    }

    /// The folder, for the user only: also when it was there already with other rights.
    private func makeFolder() throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
        try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path)
    }

    /// Writes a file that is the user's alone from its first byte (never readable by others, not for a moment), under
    /// another name first so a crash leaves the old file or the new one.
    private func write(_ data: Data, to url: URL) throws {
        let temp = url.deletingLastPathComponent().appendingPathComponent(".\(UUID().uuidString).tmp")
        let fd = open(temp.path, O_WRONLY | O_CREAT | O_EXCL, 0o600)
        guard fd >= 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        do {
            try handle.write(contentsOf: data)
            try handle.synchronize()
            try handle.close()
            guard rename(temp.path, url.path) == 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
        } catch {
            try? FileManager.default.removeItem(at: temp)
            throw error
        }
    }

    /// Writes the index, then removes the files of the items that left.
    private func commit(_ next: [ClipItem]) throws {
        try FileManager.default.createDirectory(at: indexURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try write(HistoryStore.encoder.encode(ClipFile(version: 1, items: next)), to: indexURL)
        let kept = Set(next.flatMap(\.files))
        for name in Set(items.flatMap(\.files)).subtracting(kept) { try? FileManager.default.removeItem(at: url(for: name)) }
        items = next
    }
}
