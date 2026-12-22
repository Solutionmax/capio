import CoreGraphics
import Foundation

/// The overview in one row: where every card and every day goes, worked out before anything is drawn. So only the cards
/// in sight have to exist, however many captures there are.
public struct ShelfPlan: Equatable, Sendable {
    public struct Card: Equatable, Sendable, Identifiable {
        public let record: CaptureRecord
        public let x: CGFloat
        public let width: CGFloat
        public var id: UUID { record.id }
        public var maxX: CGFloat { x + width }
    }

    /// The heading over the cards of one day.
    public struct Day: Equatable, Sendable, Identifiable {
        public let title: String
        public let minX: CGFloat
        public let maxX: CGFloat
        public var id: String { title }

        /// Where the heading is while the row is scrolled by `offset`: over its first card, and in sight as long as one of its cards is.
        public func place(offset: CGFloat, textWidth: CGFloat) -> CGFloat {
            min(max(minX, offset + ShelfPlan.start), max(maxX - textWidth, minX)) + 3
        }
    }

    public enum Order: String, CaseIterable, Sendable { case date = "Date", size = "Size" }

    /// How high a picture is, the room before the first card, between two cards and between two days.
    public static let face: CGFloat = 196
    public static let start: CGFloat = 18
    public static let gap: CGFloat = 14
    public static let dayGap: CGFloat = 18

    public let cards: [Card]
    public let days: [Day]
    public let width: CGFloat

    /// `records` in the order they are shown. By size there are no days, one heading says what comes first.
    public init(_ records: [CaptureRecord], order: Order = .date, now: Date = Date(), calendar: Calendar = .current) {
        let sorted = order == .size ? records.sorted { $0.bytes > $1.bytes } : records
        var cards: [Card] = [], days: [Day] = [], x = Self.start
        cards.reserveCapacity(sorted.count)
        var current: (start: Date, title: String)?
        var first = Self.start
        let close = { (end: CGFloat) in if let current { days.append(Day(title: current.title, minX: first, maxX: end)) } }
        for r in sorted {
            // The title only once a day: a formatter for every capture would be slow with a thousand of them.
            let start = order == .size ? .distantPast : calendar.startOfDay(for: r.createdAt)
            if start != current?.start {
                close(x - Self.gap)
                if current != nil { x += Self.dayGap }
                current = (start, order == .size ? "Largest first" : Self.dayTitle(r.createdAt, now: now, calendar: calendar))
                first = x
            }
            let w = Self.width(of: r)
            cards.append(Card(record: r, x: x, width: w))
            x += w + Self.gap
        }
        close(x - Self.gap)
        self.cards = cards
        self.days = days
        width = cards.isEmpty ? 0 : x + 4
    }

    /// As wide as the picture asks for, within reason; what does not fit is cropped from the top.
    public static func width(of r: CaptureRecord) -> CGFloat {
        guard r.pixelWidth > 1, r.pixelHeight > 1 else { return 262 }
        return min(max((face * CGFloat(r.pixelWidth) / CGFloat(r.pixelHeight)).rounded(), 140), 396)
    }

    /// The cards between `offset` and `offset + span`, and one screen's edge more on both sides.
    public func visible(offset: CGFloat, span: CGFloat, margin: CGFloat = 400) -> Range<Int> {
        let from = cards.firstIndex { $0.maxX > offset - margin } ?? cards.count
        let to = cards[from...].firstIndex { $0.x >= offset + span + margin } ?? cards.count
        return from..<to
    }

    /// The offset at which card `i` is in sight, the same as now when it already is.
    public func offset(showing i: Int, from offset: CGFloat, span: CGFloat) -> CGFloat {
        guard cards.indices.contains(i) else { return offset }
        let c = cards[i], end = max(width - span, 0)
        if c.x - offset < Self.start { return min(max(c.x - 40, 0), end) }
        if c.maxX - offset > span - 50 { return min(max(c.maxX - span + 90, 0), end) }
        return offset
    }

    /// "Today", "Yesterday", "Sunday" for the week before, then "Fri 4 Dec", and with the year once it is another year.
    public static func dayTitle(_ date: Date, now: Date = Date(), calendar: Calendar = .current) -> String {
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: date), to: calendar.startOfDay(for: now)).day ?? 0
        if days == 0 { return "Today" }
        if days == 1 { return "Yesterday" }
        let sameYear = calendar.component(.year, from: date) == calendar.component(.year, from: now)
        return text(date, (2...6).contains(days) ? "EEEE" : sameYear ? "EEE d MMM" : "d MMM yyyy", calendar)
    }

    /// "9:12", under a card and in the clipboard list.
    public static func clock(_ date: Date, calendar: Calendar = .current) -> String { text(date, "H:mm", calendar) }

    /// One formatter for all: making one costs far more than using it.
    private static let formatter: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_GB")
        return f
    }()
    private static let lock = NSLock()

    private static func text(_ date: Date, _ format: String, _ calendar: Calendar) -> String {
        lock.withLock {
            formatter.calendar = calendar
            formatter.timeZone = calendar.timeZone
            formatter.dateFormat = format
            return formatter.string(from: date)
        }
    }
}

/// The large view of a capture: how big, and where on the screen.
public enum LookPlace {
    /// Room under the picture for the buttons.
    public static let foot: CGFloat = 130

    /// `picture` in points, `screen` the size of the screen; top left origin. A long picture keeps its own width and
    /// scrolls, everything else fits as a whole and a small one gets a little larger.
    public static func frame(picture: CGSize, isLong: Bool, in screen: CGSize) -> CGRect {
        guard picture.width > 0, picture.height > 0 else { return CGRect(x: screen.width / 2, y: screen.height / 2, width: 1, height: 1) }
        let wide = max(screen.width - 160, 200)
        let size: CGSize
        if isLong {
            let w = min(picture.width, wide)
            size = CGSize(width: w, height: min(max(screen.height - 200, 200), w * picture.height / picture.width))
        } else {
            let k = min(wide / picture.width, max(screen.height - 250, 200) / picture.height, 1.5)
            size = CGSize(width: picture.width * k, height: picture.height * k)
        }
        let y = max(48, (screen.height - foot - size.height) / 2)
        return CGRect(x: ((screen.width - size.width) / 2).rounded(), y: y.rounded(), width: size.width.rounded(), height: size.height.rounded())
    }
}

/// Which words of a picture the search found.
public enum FoundWords {
    /// The words that hold one of the words of the query, whatever their capitals and accents.
    public static func matches(_ words: [String], query: String) -> [Int] {
        let parts = query.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !parts.isEmpty else { return [] }
        return words.indices.filter { i in parts.contains { words[i].range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil } }
    }
}
