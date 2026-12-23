import CoreGraphics
import Foundation

/// What Capio does with private details in a screenshot.
public enum PrivateChoice: String, CaseIterable, Sendable {
    case off, offer, hide

    public init(stored: String?) { self = stored.flatMap(PrivateChoice.init) ?? .offer }

    public var title: String {
        switch self {
        case .off: return "Off"
        case .offer: return "Offer"
        case .hide: return "Hide at once"
        }
    }
}

/// What is on the covers: what was there ("Email"), or nothing.
public enum CoverChoice: String, CaseIterable, Sendable {
    case label, plain

    public init(stored: String?) { self = stored.flatMap(CoverChoice.init) ?? .label }
    public var title: String { self == .label ? "Label" : "Plain" }
}

/// Something in a picture that is nobody's business.
public enum PrivateKind: String, CaseIterable, Codable, Sendable {
    // In this order: what is found first keeps its place, so an IBAN is not a phone number too.
    case key, email, bank, card, ip, phone

    /// In the list of what is hidden.
    public var title: String {
        switch self {
        case .key: return "Keys and passwords"
        case .email: return "Email addresses"
        case .bank: return "Bank accounts"
        case .card: return "Card numbers"
        case .ip: return "IP addresses"
        case .phone: return "Phone numbers"
        }
    }

    /// On the cover.
    public var label: String {
        switch self {
        case .key: return "Key"
        case .email: return "Email"
        case .bank: return "IBAN"
        case .card: return "Card"
        case .ip: return "IP"
        case .phone: return "Phone"
        }
    }

    /// The part that is private is the first group, or all of it without one.
    fileprivate var patterns: [String] {
        switch self {
        case .key: return [
            // Known makers of keys, and everybody who writes "live" or "test" in one. A space that was read into it does not end it.
            #"\b(?:sk|pk|rk|whsec|ghp|gho|ghs|glpat|xox[abprs]|github_pat|re|key)[-_][A-Za-z0-9_\-]{12,}(?: (?=[A-Za-z_\-]*\d)(?=[\d_\-]*[A-Za-z])[A-Za-z0-9_\-]{4,})?"#,
            #"\b[A-Za-z]{2,10}[-_ ]{1,2}(?:live|test|prod)[-_ ]{1,2}(?=\S*\d)(?=\S*[A-Za-z])[A-Za-z0-9_\-]{8,}(?: (?=[A-Za-z_\-]*\d)(?=[\d_\-]*[A-Za-z])[A-Za-z0-9_\-]{4,})?"#,
            #"\b(?:AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_\-]{30,}|eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-.]+)"#,
            #"(?i)\b(?:password|passwd|passcode|pwd|secret|token|api[ _-]?key|wachtwoord|contraseña)\s*[:=]\s*(\S{4,})"#,
            #"\b(?=[A-Za-z0-9]*[0-9])(?=[A-Za-z0-9]*[A-Za-z])[A-Za-z0-9]{32,}\b"#, // long and made of both: nobody writes that
            #"(?<![\w/+])(?=\S*[a-z])(?=\S*[A-Z])(?=\S*\d)[A-Za-z0-9+/]{40,}={0,2}"#, // a line of a key file
        ]
        case .email: return [#"[\p{L}\d._%+\-]+@ ?(?:[\p{L}\d\-]+\.)+\p{L}{2,}"#,
                             // Read with a space before the @: only when the word there looks like the start of an address.
                             #"[\p{L}\d._%+\-]*[\d._%+\-][\p{L}\d._%+\-]* ?[@©] ?(?:[\p{L}\d\-]+\.)+\p{L}{2,}"#]
        // Spaces can be read anywhere in it.
        case .bank: return [#"\b[A-Z]{2}\d{2}(?: ?[A-Z0-9]){11,30}\b"#]
        case .card: return [#"\b\d(?:[ \-]?\d){12,18}\b"#]
        case .ip: return [#"(?<!\d)(?<!\d\.)(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\. ?){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)(?!\.?\d)"#,
                          #"(?i)(?<![\w:])(?:[0-9a-f]{1,4}:){3,7}(?::?[0-9a-f]{1,4})(?![\w:])"#,
                          // Zeros left out: 2001:db8::1.
                          #"(?i)(?<![\w:])(?:[0-9a-f]{1,4}:){1,6}(?::[0-9a-f]{1,4}){1,6}(?![\w:])"#]
        case .phone: return [
            #"(?<![\w+])\+ ?\d{1,3}(?:[ .\-]?\(?\d{1,5}\)?){2,6}\b"#,
            #"(?<![\w.,\-])\(?0\d{1,4}\)?(?:[ \-]?\d{2,8}){1,4}(?!\w|,\d)"#,
            #"(?<![\w.,\-])[679]\d{2}(?: \d{3} \d{3}|(?: \d{2}){3})(?!\w|,\d)"#,
            #"(?<![\w.,\-])(?:\(\d{3}\) ?|\d{3}[\-.])\d{3}[\-.]\d{4}(?![\w\-])"#,
            #"(?i)\b(?:tel|phone|mobile|mobiel|telefoon|teléfono|whatsapp)\b[.:]{0,2} ?([+\d(][\d ().\-]{6,}\d)"#,
        ]
        }
    }

    /// What looks like it but is not. `before`: what stands in front of it on the line.
    fileprivate func isReal(_ s: String, before: String) -> Bool {
        let digits = s.compactMap(\.wholeNumberValue)
        switch self {
        case .phone:
            // 0031 612345678 is a number to call, 0012345678 one of an order, and so is what is called one.
            guard (s.hasPrefix("00") ? 11...15 : 9...15).contains(digits.count), !Self.startsWithDate(s) else { return false }
            // Whole words: "Teléfono" ends in "no" too. And "Phone no." is not the number of an order.
            let ends = { (pattern: String) in before.range(of: pattern, options: .regularExpression) != nil }
            return ends(#"(?i)\b(?:tel|phone|mobile|mobiel|telefoon|teléfono)[.:]? (?:no|nr)[.:]{0,2} ?$"#)
                || !ends(#"(?i)(?:\b(?:order|invoice|ticket|pedido|factuur|bestelling|ref|no|nr)|#)[.:]? ?$"#)
        case .card: return Self.passesLuhn(digits)
        // A word in capitals after it (EUR, SEPA) is not taken for more of the number: an IBAN has far more digits than letters.
        case .bank: return Self.banks.contains(String(s.prefix(2))) && s.filter { $0 != " " }.count >= 15 && digits.count >= 8
        case .ip where s.contains("::"): return digits.count >= 3 // "a::b" is code
        case .ip: return !s.contains(" ") || digits.count >= 6 // "1. 2. 3. 4." is a list
        default: return true
        }
    }

    /// The part of a match that is one. Next to a card or phone number stands an expiry date, a code or a day, and that is taken
    /// for more of the number.
    fileprivate func realPart(_ s: Substring, before: String) -> Range<String.Index>? {
        if isReal(String(s), before: before) { return s.startIndex..<s.endIndex }
        let count = { (part: Substring) in part.filter(\.isWholeNumber).count }
        guard self == .card || self == .phone && count(s) > 15 else { return nil }
        let gaps = s.indices.filter { " -".contains(s[$0]) }
        let starts = [s.startIndex] + (self == .card ? gaps.map { s.index(after: $0) } : []), ends = [s.endIndex] + gaps.reversed()
        let parts = starts.flatMap { a in ends.filter { a < $0 }.map { a..<$0 } }
        // Most cards have sixteen; one in ten other parts passes the check by chance.
        let sixteen = self == .card ? parts.filter { count(s[$0]) == 16 } : []
        return (sixteen + parts).first { isReal(String(s[$0]), before: before) }
    }

    /// Countries with an IBAN.
    private static let banks = Set("AD AE AL AT AZ BA BE BG BH BR BY CH CR CY CZ DE DK DO EE EG ES FI FO FR GB GE GI GL GR GT HR HU IE IL IQ IS IT JO KW KZ LB LC LI LT LU LV LY MC MD ME MK MR MT MU NL NO PK PL PS PT QA RO RS SA SC SD SE SI SK SM ST SV TL TN TR UA VA VG XK".split(separator: " ").map(String.init))

    private static func startsWithDate(_ s: String) -> Bool {
        s.range(of: #"^(?:0?[1-9]|[12]\d|3[01])[ \-.](?:0?[1-9]|1[0-2])[ \-.](?:19|20)\d{2}\b"#, options: .regularExpression) != nil
    }

    /// Made of digits, so a letter that looks like one was read wrong.
    fileprivate var isNumber: Bool { self != .key && self != .email }

    /// The check every card number has.
    static func passesLuhn(_ digits: [Int]) -> Bool {
        guard digits.count >= 13, Set(digits).count > 1 else { return false }
        return digits.reversed().enumerated().reduce(0) { $0 + ($1.offset % 2 == 0 ? $1.element : $1.element * 2 > 9 ? $1.element * 2 - 9 : $1.element * 2) } % 10 == 0
    }
}

/// One of them, with its place in the picture (the unit of the words it was read from).
public struct PrivateDetail: Equatable, Sendable, Identifiable {
    public let kind: PrivateKind
    public let text: String
    public let box: CGRect
    public var id: String { "\(kind.rawValue) \(text) \(Int(box.minX)) \(Int(box.minY))" }

    public init(kind: PrivateKind, text: String, box: CGRect) { self.kind = kind; self.text = text; self.box = box }
}

public enum PrivateFinder {
    private static let all: [(kind: PrivateKind, patterns: [NSRegularExpression])] = PrivateKind.allCases.map { kind in
        (kind, kind.patterns.compactMap { try? NSRegularExpression(pattern: $0) })
    }

    /// Whether every pattern is one (for the checks: a slip in one would quietly find nothing).
    public static var isWhole: Bool { all.allSatisfy { $0.patterns.count == $0.kind.patterns.count } }

    /// In a line of text, in characters from its start.
    public static func find(in text: String) -> [(kind: PrivateKind, range: Range<Int>)] {
        var out: [(kind: PrivateKind, range: Range<Int>)] = []
        let digits = withDigits(text)
        for (kind, patterns) in all {
            let text = kind.isNumber ? digits : text
            for p in patterns {
                for m in p.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
                    guard let all = Range(m.range(at: m.numberOfRanges > 1 ? 1 : 0), in: text),
                          let r = kind.realPart(text[all], before: String(text[..<all.lowerBound])) else { continue }
                    let from = text.distance(from: text.startIndex, to: r.lowerBound), range = from..<from + text.distance(from: r.lowerBound, to: r.upperBound)
                    if !out.contains(where: { $0.range.overlaps(range) }) { out.append((kind, range)) }
                }
            }
        }
        return out.sorted { $0.range.lowerBound < $1.range.lowerBound }
    }

    /// A small l read for a 1 and a capital O for a 0, put right in every word that is half digits or more. As long as before.
    static func withDigits(_ text: String) -> String {
        text.split(separator: " ", omittingEmptySubsequences: false).map { word in
            let isNumber = word.filter(\.isWholeNumber).count * 2 >= word.filter({ $0.isLetter || $0.isNumber }).count
            // The start of an IBAN: a country and two digits.
            let isStart = word.range(of: #"^[A-Z]{2}(?:\d[\dlIOo|]|[lIOo|]\d)"#, options: .regularExpression) != nil
            guard isNumber || isStart else { return String(word) }
            return String(word.enumerated().map { i, c in
                guard isStart ? i > 1 && (i < 4 || isNumber) : true else { return c }
                return "lI|".contains(c) ? "1" : "Oo".contains(c) ? "0" : c
            })
        }.joined(separator: " ")
    }

    /// In a picture, from top to bottom.
    public static func find(in lines: [TextLine]) -> [PrivateDetail] {
        ReadText.rows(lines).flatMap { line in
            let text = line.text
            return find(in: text).map { hit in
                PrivateDetail(kind: hit.kind, text: String(text.dropFirst(hit.range.lowerBound).prefix(hit.range.count)), box: line.box(of: hit.range))
            }
        }
        .sorted { ($0.box.minY, $0.box.minX) < ($1.box.minY, $1.box.minX) }
    }
}
