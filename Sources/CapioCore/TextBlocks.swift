import CoreGraphics
import Foundation

extension ReadText {
    /// Pieces that stand next to each other on one row, put together: a number with wide gaps is often read in parts.
    /// `gap`: how far apart they may be, in heights of the text.
    public static func rows(_ lines: [TextLine], gap: CGFloat = 1.5) -> [TextLine] {
        var out: [TextLine] = []
        for line in lines.sorted(by: { $0.box.minX < $1.box.minX }) {
            if let i = out.lastIndex(where: { isOneRow($0.box, line.box) && line.box.minX - $0.box.maxX <= gap * min($0.box.height, line.box.height) }) {
                out[i] = TextLine(out[i].words + line.words)
            } else { out.append(line) }
        }
        return out.sorted { ($0.box.minY, $0.box.minX) < ($1.box.minY, $1.box.minX) }
    }

    private static func isOneRow(_ a: CGRect, _ b: CGRect) -> Bool {
        min(a.maxY, b.maxY) - max(a.minY, b.minY) > 0.5 * min(a.height, b.height) && max(a.height, b.height) < 1.8 * min(a.height, b.height)
    }

    /// Lines that belong together (a paragraph, a small table), in the order you read them.
    public static func blocks(_ lines: [TextLine]) -> [[TextLine]] {
        var parent = Array(lines.indices)
        func root(_ i: Int) -> Int { parent[i] == i ? i : root(parent[i]) }
        for i in lines.indices {
            for j in lines.indices where j > i && belongs(lines[i], lines[j]) { parent[root(j)] = root(i) }
        }
        return Dictionary(grouping: lines.indices, by: root).values
            // In a table what is next to each other is one line. Columns of long lines are not in one block.
            .map { rows($0.map { lines[$0] }, gap: .greatestFiniteMagnitude) }
            .sorted { (box(of: $0).minY, box(of: $0).minX) < (box(of: $1).minY, box(of: $1).minX) }
    }

    private static func belongs(_ a: TextLine, _ b: TextLine) -> Bool {
        let p = a.box, q = b.box, h = min(p.height, q.height)
        guard max(p.height, q.height) < 1.8 * h else { return false }
        if isOneRow(p, q) {
            // A name and what it is, not two columns of a newspaper.
            let isShort = min(a.text.count, b.text.count) <= 24
            return max(p.minX, q.minX) - min(p.maxX, q.maxX) <= (isShort ? 7 : 1) * h
        }
        return max(p.minY, q.minY) - min(p.maxY, q.maxY) <= 2 * h && min(p.maxX, q.maxX) > max(p.minX, q.minX)
    }

    public static func box(of block: [TextLine]) -> CGRect { block.reduce(CGRect.null) { $0.union($1.box) } }

    /// The words with their middle in `area`, block by block.
    public static func lines(_ lines: [TextLine], in area: CGRect) -> [TextLine] { blocks(lines.compactMap { $0.inside(area) }).flatMap { $0 } }
}

/// What a QR code or barcode says.
public struct ReadCode: Equatable, Sendable {
    public let text: String
    public let box: CGRect
    public let isSquare: Bool

    public init(_ text: String, _ box: CGRect, isSquare: Bool) { self.text = text; self.box = box; self.isSquare = isSquare }

    /// The address to open, only of kinds that do no harm by being opened. The code comes from whoever made it.
    public var link: URL? {
        guard !text.contains(where: { $0.isWhitespace || $0.unicodeScalars.contains { $0.properties.generalCategory == .control || $0.properties.generalCategory == .format } }),
              let url = URL(string: text), let scheme = url.scheme?.lowercased() else { return nil }
        switch scheme {
        // A name before the @ is there to look like another address.
        case "http", "https": return url.host()?.isEmpty == false && url.user() == nil ? url : nil
        case "mailto", "tel": return text.count > scheme.count + 1 ? url : nil
        default: return nil
        }
    }

    /// On the card: without the "https://" everybody knows. Anything else stays, so you see what you open.
    public var shown: String {
        let start = "https://"
        return link != nil && text.lowercased().hasPrefix(start) ? String(text.dropFirst(start.count)) : text
    }
}
