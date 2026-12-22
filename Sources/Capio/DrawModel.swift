import AppKit
import CapioCore

/// Which tool is picked and which colour every tool has: behind the drawing buttons under a selection and those of the
/// large view of a capture. The canvas listens; the colours are the same everywhere and stay after a restart.
@MainActor
final class DrawModel: ObservableObject {
    @Published private(set) var tool: Tool?
    @Published private(set) var inks: ToolInks = Prefs.inks
    @Published var canUndo = false
    /// The colour panel is open.
    @Published var showsColours = false { didSet { if showsColours, !oldValue { start() } } }
    /// Hue, saturation and brightness in the colour panel.
    @Published private(set) var mix = Palette.indigo.hsb
    /// Dragging or typing: the colour is not stored yet.
    private(set) var isMixing = false
    /// The colour of your own that is being mixed now: while you look for it, it is one and the same in the row.
    private var mixed: RGBA?

    var onTool: ((Tool?) -> Void)?
    /// A tool got another colour: the newest mark of that tool takes it at once.
    var onColor: ((Tool, RGBA) -> Void)?
    var onUndo: (() -> Void)?

    /// The tool the colour dot and the digits are about: the picked one, else the last one that has a colour.
    private(set) var inkTool: Tool = .arrow

    var color: RGBA { inks[inkTool] }

    /// A second click on the picked tool puts it away.
    func toggle(_ t: Tool) { pick(t == tool ? nil : t) }

    func pick(_ t: Tool?) {
        if let t, ToolInks.tools.contains(t) { inkTool = t; start() }
        tool = t
        onTool?(t)
    }

    /// The tabs of the colour panel: about another tool, without picking it.
    func show(_ t: Tool) {
        guard ToolInks.tools.contains(t) else { return }
        inkTool = t
        start()
    }

    /// `done` is false while the user drags through the colour field: only then is a mixed colour not remembered yet.
    func set(_ color: RGBA, done: Bool = true) {
        if color.hexText != RGBA(h: mix.h, s: mix.s, b: mix.b).hexText { mix = color.hsb }
        let next = inks.setting(color, for: inkTool)
        inks = done ? next.remembering(color, instead: mixed) : next
        if done, inks.own.first == color { mixed = color }
        isMixing = !done
        onColor?(inkTool, color)
        if done { Prefs.inks = inks }
    }

    /// The colour field and the hue strip. The hue stays where it was in grey and black, which have none of their own.
    func mix(h: CGFloat? = nil, s: CGFloat? = nil, b: CGFloat? = nil, done: Bool) {
        let unit = { (v: CGFloat) in min(max(v, 0), 1) }
        // The end of the strip is the same red as its start.
        mix = (min(unit(h ?? mix.h), 0.999), unit(s ?? mix.s), unit(b ?? mix.b))
        set(RGBA(h: mix.h, s: mix.s, b: mix.b), done: done)
    }

    /// The arrow keys in the colour panel: a step through saturation and brightness, or along the hues.
    func nudge(_ d: CGVector, hue: Bool) {
        if hue { mix(h: mix.h + (d.dx - d.dy) * 0.015, done: true) } else { mix(s: mix.s + d.dx * 0.03, b: mix.b - d.dy * 0.03, done: true) }
    }

    /// Another tool or a panel that opens again: from the colour that is there, and what is mixed next is a new one.
    private func start() {
        mix = color.hsb
        mixed = nil
    }

    func useForAll() {
        let c = color
        inks = inks.settingAll(c)
        Prefs.inks = inks
        ToolInks.tools.forEach { onColor?($0, c) }
    }

    func undo() { onUndo?() }
}
