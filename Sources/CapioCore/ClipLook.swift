import CoreGraphics
import Foundation

/// What a copied thing is, for how the clipboard list shows it.
public enum ClipLook: Equatable, Sendable {
    case text, code, color(RGBA), link, image
}

/// A part of a piece of code that gets a colour of its own.
public struct CodeSpan: Equatable, Sendable {
    public enum Kind: Sendable { case number, string, comment }
    public let range: Range<String.Index>
    public let kind: Kind
}

extension ClipItem {
    public var look: ClipLook {
        if kind == .image { return .image }
        if isLink { return .link }
        if let color = ClipRules.color(text) { return .color(color) }
        return ClipRules.isCode(text) ? .code : .text
    }

    /// The first line of the list: the text on one line, an address without its "https://", "Image, 1240 × 680".
    public var headline: String {
        guard isLink else { return title }
        return title.replacingOccurrences(of: "^https?://(www\\.)?", with: "", options: [.regularExpression, .caseInsensitive])
            .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
    }

    /// The second line: "Messages, 9:38", and the day once it is not today any more.
    public func place(now: Date = Date(), calendar: Calendar = .current) -> String {
        let day = ShelfPlan.dayTitle(date, now: now, calendar: calendar)
        return [app, day == "Today" ? ShelfPlan.clock(date, calendar: calendar) : day].filter { !$0.isEmpty }.joined(separator: ", ")
    }
}

extension ClipRules {
    /// A text that is one colour and nothing else: "#E4572E", "#fff", "rgb(228, 87, 46)".
    /// Without the "#" it is not taken for one: "123456" is a number far more often.
    public static func color(_ text: String) -> RGBA? {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard t.count <= 32 else { return nil }
        if t.hasPrefix("#") { return RGBA(hexText: t) }
        guard let m = t.wholeMatch(of: #/rgba?\(\s*(\d{1,3})[\s,]+(\d{1,3})[\s,]+(\d{1,3})\s*([,/]\s*[\d.]+%?\s*)?\)/#.ignoresCase()),
              let r = Int(m.1), let g = Int(m.2), let b = Int(m.3), max(r, g, b) <= 255 else { return nil }
        return RGBA(r: CGFloat(r) / 255, g: CGFloat(g) / 255, b: CGFloat(b) / 255)
    }

    /// "rgb 228 87 46" and "hsl 14 77 54", next to the hex code.
    public static func codes(of c: RGBA) -> (rgb: String, hsl: String) {
        let part = { (v: CGFloat) in Int((v * 255).rounded()) }
        let high = max(c.r, c.g, c.b), low = min(c.r, c.g, c.b), light = (high + low) / 2
        let s = high == low ? 0 : (high - low) / (1 - abs(2 * light - 1))
        let whole = { (v: CGFloat) in Int(v.rounded()) }
        return ("rgb \(part(c.r)) \(part(c.g)) \(part(c.b))", "hsl \(whole(c.hsb.h * 360) % 360) \(whole(s * 100)) \(whole(light * 100))")
    }

    /// Whether a text reads as code. Judged by its marks: ends of lines, brackets, words of the shell. When in doubt it is text.
    public static func isCode(_ text: String) -> Bool {
        let lines = text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard let first = lines.first else { return false }
        if first.hasPrefix("$ ") || first.hasPrefix("#!") || first.hasPrefix("<?") { return true }
        let marks = [" && ", " || ", "();", "=> ", " == ", " != ", "</", "/>", "::", " := ", ") {", "\": ", " | grep "]
        let words = ["let ", "var ", "const ", "func ", "function ", "def ", "import ", "return ", "class ", "struct ", "SELECT ", "git ", "npm ", "sudo ", "ssh ", "docker "]
        let score = lines.prefix(40).reduce(0) { sum, line in
            let ends = line.hasSuffix("{") || line.hasSuffix("}") || line.hasSuffix(";") || line.hasSuffix("});")
            let isWord = words.contains { line.hasPrefix($0) } && line.contains(where: "=(){}./-:'\"*".contains)
            let hasFlag = line.contains(#/(^|\s)--?[a-z][\w-]*/#) && line.contains(#/^[a-z][\w./-]*\s/#)
            return sum + (ends ? 2 : 0) + (isWord ? 2 : 0) + (hasFlag ? 1 : 0) + (marks.contains(where: line.contains) ? 1 : 0)
        }
        // One line needs two signs; of many lines about a third should have one.
        return score >= max(2, min(lines.count, 40) * 2 / 3)
    }

    /// Comments, strings, and numbers with their unit or a hex colour. Marks inside an earlier one do not count.
    public static func spans(in code: String) -> [CodeSpan] {
        // "//" and "#" only start a comment after a space, or every address would be one.
        let comment = #"/\*[\s\S]*?\*/|(?:^|(?<=\s))(?://|# )[^\n]*"#, string = #""[^"\n]*"|'[^'\n]*'|`[^`\n]*`"#
        let number = #"#[0-9A-Fa-f]{3,8}\b|\b\d+(?:\.\d+)?(?:px|em|rem|pt|ms|s|vh|vw|%)?(?!\w)"#
        guard let marks = try? NSRegularExpression(pattern: "(\(comment))|(\(string))|(\(number))", options: .anchorsMatchLines) else { return [] }
        return marks.matches(in: code, range: NSRange(code.startIndex..., in: code)).compactMap { m in
            guard let range = Range(m.range, in: code) else { return nil }
            return CodeSpan(range: range, kind: m.range(at: 1).length > 0 ? .comment : m.range(at: 2).length > 0 ? .string : .number)
        }
    }

    /// The list in the middle of the screen, a little above it. `visible` in Cocoa coordinates (y up); so is the answer.
    public static func frame(in visible: CGRect) -> CGRect {
        let w = min(780, visible.width - 24), h = min(548, visible.height - 98)
        let top = max(10, (visible.height - h) / 2 - 26)
        return CGRect(x: (visible.midX - w / 2).rounded(), y: (visible.maxY - top - h).rounded(), width: w, height: h)
    }
}
