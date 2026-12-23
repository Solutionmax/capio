import CoreGraphics
import Foundation

/// A word that was read in a picture and where it is. The unit of the box is up to whoever read it (0 to 1, or points),
/// with a top left origin.
public struct TextWord: Equatable, Sendable {
    public let text: String
    public let box: CGRect

    public init(_ text: String, _ box: CGRect) { self.text = text; self.box = box }
}

/// Words that belong together on one line, left to right.
public struct TextLine: Equatable, Sendable {
    public let words: [TextWord]

    public init(_ words: [TextWord]) { self.words = words }

    public var text: String { words.map(\.text).joined(separator: " ") }
    public var box: CGRect { words.reduce(CGRect.null) { $0.union($1.box) } }

    /// Where a part of `text` is, counted in characters. Half a word is half its box: letters are about as wide as each other.
    public func box(of range: Range<Int>) -> CGRect {
        var at = 0, out = CGRect.null
        for w in words {
            let n = w.text.count, from = max(range.lowerBound, at), to = min(range.upperBound, at + n)
            if from < to, n > 0 {
                let unit = w.box.width / CGFloat(n)
                out = out.union(CGRect(x: w.box.minX + CGFloat(from - at) * unit, y: w.box.minY, width: CGFloat(to - from) * unit, height: w.box.height))
            }
            at += n + 1
        }
        return out
    }

    /// The same line in another unit: `scaled` first, then moved.
    public func mapped(scale: CGSize, offset: CGPoint = .zero) -> TextLine {
        TextLine(words.map { w in
            TextWord(w.text, CGRect(x: w.box.minX * scale.width + offset.x, y: w.box.minY * scale.height + offset.y,
                                    width: w.box.width * scale.width, height: w.box.height * scale.height))
        })
    }

    /// Only the words with their middle in `area`; nil when none is.
    public func inside(_ area: CGRect) -> TextLine? {
        let kept = words.filter { area.contains(CGPoint(x: $0.box.midX, y: $0.box.midY)) }
        return kept.isEmpty ? nil : TextLine(kept)
    }
}

public enum ReadText {
    /// What goes on the clipboard: line by line, or as one line.
    public static func joined(_ lines: [TextLine], keepLines: Bool) -> String { lines.map(\.text).joined(separator: keepLines ? "\n" : " ") }

    /// Text with lines as one line.
    public static func oneLine(_ text: String) -> String {
        text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }.joined(separator: " ")
    }

    /// "1 word", "22 words".
    public static func count(_ text: String) -> String {
        let n = text.split(whereSeparator: \.isWhitespace).count
        return n == 1 ? "1 word" : "\(n) words"
    }
}
