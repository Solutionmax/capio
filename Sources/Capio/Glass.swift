import AppKit
import CapioCore
import SwiftUI

// Two glasses. HUD: smoked, on top of the screen, for doing (the bar, the card, recording). Pane: clear, light or dark,
// for looking things up (overview, clipboard, settings, update). One accent that means "press me" or "picked"; red only records.

extension Theme {
    static var choice: AccentChoice { Prefs.accentChoice }
    static var accentHigh: Color { Color(nsColor: ns(choice.high)) }
    static var accentLow: Color { Color(nsColor: ns(choice.low)) }
    /// Thin lines and small text on dark glass.
    static var accentLit: Color { Color(nsColor: ns(choice.lit)) }
    /// Behind a filling progress bar.
    static var accentTrack: Color { Color(nsColor: ns(choice.track)) }
    static let record = NSColor(srgbRed: 0xF0 / 255.0, green: 0x37 / 255.0, blue: 0x2F / 255.0, alpha: 1)

    /// Top to bottom fill of the one big button.
    static var goFill: LinearGradient {
        LinearGradient(stops: [.init(color: accentHigh, location: 0), .init(color: accentColor, location: 0.5), .init(color: accentLow, location: 1)],
                       startPoint: .top, endPoint: .bottom)
    }
    static let recordFill = LinearGradient(stops: [.init(color: Color(red: 1, green: 0x62 / 255.0, blue: 0x57 / 255.0), location: 0),
                                                   .init(color: Color(nsColor: record), location: 0.5),
                                                   .init(color: Color(red: 0xDD / 255.0, green: 0x23 / 255.0, blue: 0x1C / 255.0), location: 1)],
                                           startPoint: .top, endPoint: .bottom)

    /// The appearance for panes and windows; nil follows the system.
    static var paneAppearance: NSAppearance? {
        switch Prefs.look {
        case .light: return NSAppearance(named: .aqua)
        case .dark: return NSAppearance(named: .darkAqua)
        case .auto: return nil
        }
    }

    /// The spring of everything that appears, moves or changes size. No movement when the user asked macOS for less.
    static func spring(_ response: Double = 0.34, damping: Double = 0.78) -> Animation? {
        isCalm ? nil : .spring(response: response, dampingFraction: damping)
    }
}

/// Text and lines on the smoked glass.
enum HUD {
    static let ink = Color(red: 0xF5 / 255.0, green: 0xF8 / 255.0, blue: 0xFA / 255.0)
    static let mute = Color(red: 0xB4 / 255.0, green: 0xBE / 255.0, blue: 0xC7 / 255.0)
    static let line = Color.white.opacity(0.13)
    static let fill = Color.white.opacity(0.12)
    static let ok = Color(red: 0x7B / 255.0, green: 0xE3 / 255.0, blue: 0x9D / 255.0)
    /// Height of a group of buttons in the bar, and of one button in it.
    static let pod: CGFloat = 56
    static let button: CGFloat = 40
    /// What a window has to leave free around its glass, or the shadow ends in a straight line.
    static let room: CGFloat = 60, paneRoom: CGFloat = 96
}

/// Numbers that change in place: rounded, all digits as wide.
extension Font {
    static func rounded(_ size: CGFloat, _ weight: Font.Weight = .semibold) -> Font {
        .system(size: size, weight: weight, design: .rounded).monospacedDigit()
    }
}

/// The blur behind a glass. Off screen (snapshot run) there is nothing to blur, so it is a flat colour there.
struct Backdrop: NSViewRepresentable {
    enum Kind { case hud, pane }
    let kind: Kind
    var blending: NSVisualEffectView.BlendingMode = .behindWindow

    static let isFlat = Prefs.dataDir != nil && !CommandLine.arguments.contains("--scenes")

    func makeNSView(context: Context) -> NSVisualEffectView {
        let v = NSVisualEffectView()
        v.state = .active
        v.blendingMode = blending
        if kind == .hud {
            v.material = .hudWindow
            v.appearance = NSAppearance(named: .darkAqua)
        } else {
            v.material = .popover
        }
        return v
    }

    func updateNSView(_ v: NSVisualEffectView, context: Context) { v.blendingMode = blending }
}

/// Glass in the shape of `radius`, with the light on its top edge and two shadows. Leave `HUD.room` (`HUD.paneRoom` around a pane) free around it.
private struct Glass: ViewModifier {
    let kind: Backdrop.Kind
    let radius: CGFloat
    let blending: NSVisualEffectView.BlendingMode
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius, style: .continuous)
        let dark = kind == .hud || scheme == .dark
        content
            .background {
                ZStack {
                    if Backdrop.isFlat {
                        shape.fill(dark ? Color(red: 0.13, green: 0.17, blue: 0.21) : Color(red: 0.94, green: 0.96, blue: 0.97))
                    } else {
                        Backdrop(kind: kind, blending: blending).clipShape(shape)
                    }
                    if kind == .hud {
                        shape.fill(LinearGradient(colors: [Color(red: 58 / 255.0, green: 68 / 255.0, blue: 79 / 255.0).opacity(0.46),
                                                           Color(red: 15 / 255.0, green: 21 / 255.0, blue: 28 / 255.0).opacity(0.62)],
                                                  startPoint: .top, endPoint: .bottom))
                    } else {
                        shape.fill(dark ? Color(red: 17 / 255.0, green: 23 / 255.0, blue: 30 / 255.0).opacity(0.55)
                                        : Color(red: 240 / 255.0, green: 245 / 255.0, blue: 248 / 255.0).opacity(0.42))
                    }
                }
            }
            .overlay {
                shape.strokeBorder(LinearGradient(colors: [.white.opacity(kind == .hud ? 0.5 : dark ? 0.3 : 0.9), .white.opacity(kind == .hud ? 0.14 : dark ? 0.14 : 0.45)],
                                                  startPoint: .top, endPoint: .bottom), lineWidth: 0.75)
                    .allowsHitTesting(false)
            }
            .overlay { shape.stroke(Color.black.opacity(kind == .hud ? 0.45 : 0.25), lineWidth: 0.5).allowsHitTesting(false) }
            .compositingGroup()
            .shadow(color: .black.opacity(0.18), radius: 8, y: 5)
            .shadow(color: .black.opacity(kind == .hud ? 0.28 : 0.3), radius: kind == .hud ? 24 : 40, y: kind == .hud ? 14 : 22)
    }
}

extension View {
    /// Smoked glass, always dark: the bar, the card's buttons, the webcam's buttons.
    func hudGlass(radius: CGFloat = HUD.pod / 2, blending: NSVisualEffectView.BlendingMode = .behindWindow) -> some View {
        foregroundStyle(HUD.ink).modifier(Glass(kind: .hud, radius: radius, blending: blending)).environment(\.colorScheme, .dark)
    }

    /// Clear glass, light or dark with Settings, Appearance.
    func paneGlass(radius: CGFloat = 28, blending: NSVisualEffectView.BlendingMode = .behindWindow) -> some View {
        modifier(Glass(kind: .pane, radius: radius, blending: blending))
    }
}

/// One group of buttons in the bar: a capsule of smoked glass.
struct Pod<Content: View>: View {
    var height: CGFloat = HUD.pod
    @ViewBuilder let content: () -> Content

    var body: some View {
        HStack(spacing: 2) { content() }
            .padding(.horizontal, (height - min(HUD.button, height - 10)) / 2)
            .frame(height: height)
            .hudGlass(radius: height / 2)
    }
}

/// A round button on glass: a symbol, a word, or both. Picked is the accent; `soft` picked is a light patch.
struct GlassButton: View {
    var symbol: String?
    var title: String?
    var tip: String
    var isOn = false
    var soft = false
    var size: CGFloat = HUD.button
    let action: () -> Void
    @State private var hover = false
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Button(action: action) {
            HStack(spacing: 7) {
                if let symbol { Image(systemName: symbol).font(.system(size: size * 0.4, weight: .medium)).scaleEffect(hover ? 1.08 : 1) }
                if let title { Text(title).font(.system(size: 14, weight: .semibold)).lineLimit(1).fixedSize() }
            }
            .foregroundStyle(isOn && !soft ? Color.white : Color.primary)
            .padding(.horizontal, title == nil ? 0 : 12)
            .frame(minWidth: size, minHeight: size)
            .background(Capsule().fill(fill))
            .contentShape(Capsule())
        }
        .buttonStyle(PressStyle())
        .onHover { hover = $0 }
        .animation(Theme.spring(0.22, damping: 0.6), value: hover)
        .tip(tip, isLabel: true).accessibilityLabel(tip).accessibilityAddTraits(isOn ? .isSelected : [])
    }

    private var fill: Color {
        let ink: Color = scheme == .dark ? .white : .black
        if isOn { return soft ? ink.opacity(scheme == .dark ? 0.24 : 0.12) : Theme.accentColor }
        return ink.opacity(hover ? (scheme == .dark ? 0.12 : 0.07) : 0)
    }
}

/// The one big button: the accent, or red when it records. `key` is the key that does the same, shown lighter.
struct GoButton: View {
    enum Look { case accent, record }
    let title: String
    var symbol: String?
    var key: String?
    var look: Look = .accent
    var height: CGFloat = HUD.button
    var isWide = false
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                if let symbol { Image(systemName: symbol).font(.system(size: 14, weight: .semibold)) }
                Text(title).font(.system(size: height >= HUD.pod ? 15.5 : 14, weight: .semibold)).lineLimit(1).fixedSize()
                if let key { Text(key).font(.system(size: 13, weight: .medium)).opacity(0.75) }
            }
            .foregroundStyle(.white)
            .padding(.horizontal, height >= HUD.pod ? 24 : 18)
            .frame(maxWidth: isWide ? .infinity : nil).frame(height: height)
            .background(Capsule().fill(look == .accent ? Theme.goFill : Theme.recordFill).brightness(hover ? 0.04 : 0))
            .overlay(Capsule().strokeBorder(LinearGradient(colors: [.white.opacity(0.6), .white.opacity(0.12)], startPoint: .top, endPoint: .bottom), lineWidth: 0.75))
            .shadow(color: (look == .accent ? Theme.accentColor : Color(nsColor: Theme.record)).opacity(0.32), radius: height >= HUD.pod ? 14 : 6, y: height >= HUD.pod ? 8 : 3)
            .contentShape(Capsule())
        }
        .buttonStyle(PressStyle())
        .onHover { hover = $0 }
        .accessibilityLabel(title)
    }
}

/// Gives a little when pressed.
struct PressStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.scaleEffect(configuration.isPressed ? 0.95 : 1).animation(Theme.spring(0.2, damping: 0.6), value: configuration.isPressed)
    }
}

/// A borderless panel for glass: floats, never takes the focus from the app in front unless it `takesKeys`.
final class GlassPanel: NSPanel {
    /// Can be switched while it is open: a panel with one field only has the keyboard while something is typed there.
    var takesKeys: Bool

    init(level: NSWindow.Level, takesKeys: Bool = false) {
        self.takesKeys = takesKeys
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isFloatingPanel = true
        self.level = level // after isFloatingPanel, which sets a level of its own
        hidesOnDeactivate = false
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false // the glass draws its own, a window shadow would follow the empty edge
        isReleasedWhenClosed = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
    }

    override var canBecomeKey: Bool { takesKeys }
}
