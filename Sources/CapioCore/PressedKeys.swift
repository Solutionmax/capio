import Foundation

/// One press of the keyboard as a video shows it: caps ("⌃", "⌘", "7"), or text that was typed.
public enum PressedKey: Equatable, Sendable {
    case caps([String])
    case text(String)

    /// The bits of `NSEvent.ModifierFlags`.
    private static let shift: UInt = 1 << 17, control: UInt = 1 << 18, option: UInt = 1 << 19, command: UInt = 1 << 20, function: UInt = 1 << 23
    /// Keys that do something instead of typing something. F13 and up have no other use, so all of them count as shortcuts, and so does Esc.
    private static let escape = 53, space = 49
    private static let functionKeys: Set<Int> = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113]

    /// What to show, or nothing when this choice leaves it out.
    /// `typed`: what the key gives in the app. `plain`: what is on the key in the layout of the user, without modifiers.
    public static func read(code: Int, typed: String, plain: String, flags: UInt, choice: KeysChoice) -> PressedKey? {
        guard choice != .off else { return nil }
        let has = { (flag: UInt) in flags & flag != 0 }
        let label = Shortcut.label(keyCode: code, characters: plain)
        let isNamed = Shortcut.label(keyCode: code, characters: "").isEmpty == false && code != space
        // macOS sets the bit of fn for arrows and function keys too: those are what they are without it.
        let hasFn = has(function) && !isNamed
        let isShortcut = has(command) || has(control) || hasFn || functionKeys.contains(code) || code == escape || (isNamed && has(option))
        guard isShortcut || choice == .all else { return nil }
        if !isShortcut, !isNamed {
            let text = typed.unicodeScalars.filter { $0.value >= 0x20 && $0.value != 0x7F && !(0xF700...0xF8FF).contains($0.value) }
            return text.isEmpty ? nil : .text(String(String.UnicodeScalarView(text)))
        }
        guard !label.isEmpty else { return nil }
        let marks = [(hasFn, "fn"), (has(control), "⌃"), (has(option), "⌥"), (has(shift), "⇧"), (has(command), "⌘")]
        return .caps(marks.filter(\.0).map(\.1) + [label])
    }

    /// A letter after a dead key: "´" and then "e" is "é". What does not go together stays apart.
    public static func joined(accent: String, _ letter: String) -> String {
        guard let mark = accents[accent] else { return accent + letter }
        // macOS may have put them together already.
        if letter.decomposedStringWithCanonicalMapping.unicodeScalars.last == mark.unicodeScalars.first { return letter }
        if letter == " " { return accent }
        let both = (letter + mark).precomposedStringWithCanonicalMapping
        return both.unicodeScalars.count == letter.unicodeScalars.count ? both : accent + letter
    }

    private static let accents = ["´": "\u{301}", "'": "\u{301}", "`": "\u{300}", "^": "\u{302}", "ˆ": "\u{302}", "¨": "\u{308}", "\"": "\u{308}", "~": "\u{303}", "˜": "\u{303}", "¸": "\u{327}", "˚": "\u{30A}", "°": "\u{30A}", "ˇ": "\u{30C}"]
}

/// What the pill in the video shows: keys pressed soon after each other stay together, the same ones again are counted, and
/// what is typed grows into words. It is empty again a moment after the last one, and nothing of it is kept.
public struct KeysPill: Equatable, Sendable {
    public struct Item: Equatable, Identifiable, Sendable {
        public let id: Int
        public let press: PressedKey
        public let count: Int
    }

    public private(set) var items: [Item] = []
    private var last = -Double.infinity
    private var next = 0
    /// Seconds after the last press.
    public static let stays = 1.5
    /// The oldest goes when there are more than this, and the start of a text that gets longer.
    static let most = 4, longest = 24

    public init() {}

    public var isEmpty: Bool { items.isEmpty }

    /// `isHeld`: macOS repeats a key that is held down. That keeps the pill there and is no new press.
    public mutating func add(_ press: PressedKey, at time: Double, isHeld: Bool = false) {
        clear(at: time)
        last = time
        guard let old = items.last else { append(press); return }
        switch (old.press, press) {
        case (.text(let before), .text(let more)):
            items[items.count - 1] = Item(id: old.id, press: .text(String((before + more).suffix(Self.longest))), count: 1)
        case (let before, press) where before == press:
            if !isHeld { items[items.count - 1] = Item(id: old.id, press: press, count: old.count + 1) }
        default:
            append(press)
        }
    }

    /// Empty when it is time for that.
    public mutating func clear(at time: Double) {
        if time - last >= Self.stays { items = [] }
    }

    private mutating func append(_ press: PressedKey) {
        items = (items + [Item(id: next, press: press, count: 1)]).suffix(Self.most)
        next += 1
    }

    /// How large the pill is in an area of this size: readable in a video of a whole screen, not in the way in a small one.
    public static func scale(width: Double, height: Double) -> Double { min(max(min(width / 1000, height / 500).squareRoot(), 0.6), 1.5) }
}
