import CoreGraphics
import Foundation

/// The one accent of the app: what means "press me" or "picked". Red is not in the list, red only records.
public enum AccentChoice: String, CaseIterable, Sendable {
    case indigo, coral, green, blue

    public init(stored: String?) { self = stored.flatMap(AccentChoice.init) ?? .indigo }

    public var title: String { rawValue.prefix(1).uppercased() + rawValue.dropFirst() }

    /// The accent itself, the lighter top and the darker bottom of a button.
    public var base: RGBA { shades.base }
    public var high: RGBA { shades.high }
    public var low: RGBA { shades.low }
    /// Thin lines and small text on dark glass, where the accent itself is too dark to read.
    public var lit: RGBA { shades.lit }
    /// Behind a filling progress bar with white text on it.
    public var track: RGBA { shades.track }

    private var shades: (base: RGBA, high: RGBA, low: RGBA, lit: RGBA, track: RGBA) {
        switch self {
        case .indigo: return (Palette.indigo, RGBA(hex: 0x7374F5), RGBA(hex: 0x4B4CDC), RGBA(hex: 0xA3A4FF), RGBA(hex: 0x3233A6))
        case .coral: return (RGBA(hex: 0xC8432B), RGBA(hex: 0xDB5C44), RGBA(hex: 0xB03620), RGBA(hex: 0xFFAC98), RGBA(hex: 0x842614))
        case .green: return (RGBA(hex: 0x15803D), RGBA(hex: 0x239551), RGBA(hex: 0x0F6B31), RGBA(hex: 0x7BE39D), RGBA(hex: 0x0B4F24))
        case .blue: return (RGBA(hex: 0x1D6FE0), RGBA(hex: 0x3D87EE), RGBA(hex: 0x155BC0), RGBA(hex: 0x9CC6FF), RGBA(hex: 0x0E438F))
        }
    }
}

/// Light, dark or what the system does, for the windows that are looked at (the bar under a selection is always dark glass).
public enum LookChoice: String, CaseIterable, Sendable {
    case light, dark, auto

    public init(stored: String?) { self = stored.flatMap(LookChoice.init) ?? .auto }
    public var title: String { rawValue.prefix(1).uppercased() + rawValue.dropFirst() }
}

/// How dark the screen gets around a selection.
public enum DimChoice: String, CaseIterable, Sendable {
    case light, normal, dark

    public init(stored: String?) { self = stored.flatMap(DimChoice.init) ?? .normal }
    public var title: String { rawValue.prefix(1).uppercased() + rawValue.dropFirst() }
    public var alpha: CGFloat {
        switch self {
        case .light: return 0.28
        case .normal: return 0.45
        case .dark: return 0.64
        }
    }
}

// MARK: colours as text and as hue, saturation, brightness

extension RGBA {
    /// "#5B5CF0", "5b5cf0" or the short "#fff"; nil for anything else.
    public init?(hexText: String) {
        var s = hexText.trimmingCharacters(in: .whitespacesAndNewlines)
        if s.hasPrefix("#") { s.removeFirst() }
        if s.count == 3 { s = s.map { "\($0)\($0)" }.joined() }
        guard s.count == 6, s.allSatisfy(\.isHexDigit), let v = UInt32(s, radix: 16) else { return nil }
        self.init(hex: v)
    }

    public var hexText: String {
        let part = { (v: CGFloat) in Int((min(max(v, 0), 1) * 255).rounded()) }
        return String(format: "#%02X%02X%02X", part(r), part(g), part(b))
    }

    /// Hue, saturation and brightness, each 0 to 1. A grey has hue 0.
    public var hsb: (h: CGFloat, s: CGFloat, b: CGFloat) {
        let high = max(r, g, b), span = high - min(r, g, b)
        guard span > 0 else { return (0, 0, high) }
        let sector: CGFloat = high == r ? (g - b) / span : high == g ? 2 + (b - r) / span : 4 + (r - g) / span
        return ((sector / 6 + 1).truncatingRemainder(dividingBy: 1), span / high, high)
    }

    public init(h: CGFloat, s: CGFloat, b: CGFloat) {
        let part = { (n: CGFloat) -> CGFloat in
            let k = (n + h * 6).truncatingRemainder(dividingBy: 6)
            return b - b * s * max(0, min(k, 4 - k, 1))
        }
        self.init(r: part(5), g: part(3), b: part(1))
    }
}

/// The colour of every drawing tool: each tool keeps its own, plus the last colours the user mixed.
/// A value type; `Prefs.inks` stores it.
public struct ToolInks: Equatable, Sendable {
    /// The tools that have a colour. Blur has none.
    public static let tools: [Tool] = [.arrow, .rectangle, .pen, .text, .highlight, .number]
    public static let maxOwn = 3

    private let map: [Tool: RGBA]
    /// Colours the user mixed, newest first, never one of Capio's own five.
    public let own: [RGBA]

    /// `legacy`: the one colour every tool had before 1.0; what a tool without a choice of its own uses.
    public init(stored: [String: String] = [:], own: [String] = [], legacy: RGBA = Palette.indigo) {
        var map: [Tool: RGBA] = [:]
        for t in Self.tools {
            // The marker was yellow by itself while the drawing colour was indigo; that stays its start.
            map[t] = stored[t.rawValue].flatMap(RGBA.init(hexText:)) ?? (t == .highlight && legacy == Palette.indigo ? Palette.yellow : legacy)
        }
        self.init(map: map, own: own.compactMap(RGBA.init(hexText:)))
    }

    private init(map: [Tool: RGBA], own: [RGBA]) {
        self.map = map
        self.own = Array(own.filter { !Self.isBuiltIn($0) }.prefix(Self.maxOwn))
    }

    public static func isBuiltIn(_ c: RGBA) -> Bool { Palette.all.contains { $0.color.hexText == c.hexText } }

    public subscript(tool: Tool) -> RGBA { map[tool] ?? Palette.indigo }

    public var stored: [String: String] { Dictionary(uniqueKeysWithValues: map.map { ($0.key.rawValue, $0.value.hexText) }) }
    public var storedOwn: [String] { own.map(\.hexText) }

    public func setting(_ color: RGBA, for tool: Tool) -> ToolInks {
        guard Self.tools.contains(tool) else { return self }
        return ToolInks(map: map.merging([tool: color]) { $1 }, own: own)
    }

    public func settingAll(_ color: RGBA) -> ToolInks {
        ToolInks(map: Dictionary(uniqueKeysWithValues: Self.tools.map { ($0, color) }), own: own)
    }

    /// Remembers a mixed colour once it is chosen (not while the user drags through the field).
    /// `mixed` is the one it was a moment ago, while the user is still looking: that one makes room.
    public func remembering(_ color: RGBA, instead mixed: RGBA? = nil) -> ToolInks {
        guard !Self.isBuiltIn(color), !own.contains(where: { $0.hexText == color.hexText }) else { return self }
        return ToolInks(map: map, own: [color] + own.filter { $0.hexText != mixed?.hexText })
    }
}
