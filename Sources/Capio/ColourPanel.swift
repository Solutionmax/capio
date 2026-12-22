import AppKit
import CapioCore
import SwiftUI

/// The colour of every tool, in a sheet of glass at the colour dot: Capio's five, the last three of your own, a field and a
/// strip to mix one, and its code. Opens and closes with `DrawModel.showsColours`, wherever the dot is.
@MainActor
final class ColourPanel {
    private static var open: ColourPanel?

    private let model: DrawModel
    private let panel: GlassPanel
    private let state = PanelState()
    /// Who had the keyboard, for when the code has been typed.
    private weak var before: NSWindow?
    private var clicks: Any?
    static let width: CGFloat = 296
    private static let room = HUD.room
    private static let gap: CGFloat = 12

    static func show(_ model: DrawModel, at dot: NSRect, over window: NSWindow?) {
        open?.close()
        open = ColourPanel(model, dot: dot, window: window)
    }

    static func hide(_ model: DrawModel) {
        guard open?.model === model else { return }
        open?.close()
        open = nil
    }

    /// The window, for the scenes and the snapshot run.
    static var window: NSPanel? { open?.panel }

    private init(_ model: DrawModel, dot: NSRect, window: NSWindow?) {
        self.model = model
        before = window?.isKeyWindow == true ? window : NSApp.keyWindow
        panel = GlassPanel(level: NSWindow.Level(rawValue: (window?.level.rawValue ?? NSWindow.Level.floating.rawValue) + 1))
        panel.allowsToolTipsWhenApplicationIsInactive = true
        panel.setAccessibilityLabel("Colours")
        let host = NSHostingView(rootView: ColourView(model: model, state: state).padding(Self.room))
        panel.contentView = host
        let size = host.fittingSize, w = size.width - 2 * Self.room, h = size.height - 2 * Self.room
        let screen = (window?.screen ?? NSScreen.main)?.frame ?? .zero
        // Off screen (the snapshot run) there is no edge to stay away from.
        let isThere = screen.contains(NSPoint(x: dot.midX, y: dot.midY))
        let x = isThere ? min(max(dot.midX - w / 2, screen.minX + 10), screen.maxX - w - 10) : dot.midX - w / 2
        let isAbove = isThere && dot.minY - Self.gap - h < screen.minY + 10
        let y = isAbove ? dot.maxY + Self.gap : dot.minY - Self.gap - h
        panel.setFrame(NSRect(x: x - Self.room, y: y - Self.room, width: size.width, height: size.height), display: false)
        state.anchor = UnitPoint(x: (dot.midX - x) / w, y: isAbove ? 1 + Self.gap / h : -Self.gap / h)
        panel.orderFrontRegardless()
        state.onTyping = { [weak self] in self?.keys($0) }
        // A click anywhere but here and in the row of the dot puts it away.
        clicks = NSEvent.addLocalMonitorForEvents(matching: .leftMouseDown) { [weak self] e in
            MainActor.assumeIsolated {
                guard let self, e.window !== self.panel, !dot.insetBy(dx: -2000, dy: -10).contains(NSEvent.mouseLocation) else { return }
                self.model.showsColours = false
            }
            return e
        }
    }

    /// The panel has the keyboard only while a code is typed: the arrow keys, Esc and the digits stay with the window it came from.
    private func keys(_ on: Bool) {
        guard panel.takesKeys != on else { return }
        panel.takesKeys = on
        if on { panel.makeKey() } else { before?.makeKey() }
    }

    private func close() {
        if let clicks { NSEvent.removeMonitor(clicks) }
        clicks = nil
        keys(false)
        state.isOpen = false
        panel.ignoresMouseEvents = true
        let panel = panel
        DispatchQueue.main.asyncAfter(deadline: .now() + (Theme.isCalm ? 0 : 0.18)) { panel.orderOut(nil) }
    }
}

@MainActor
private final class PanelState: ObservableObject {
    @Published var isOpen = false
    /// Where it grows from: the dot.
    var anchor = UnitPoint.bottom
    var onTyping: ((Bool) -> Void)?
}

private struct ColourView: View {
    @ObservedObject var model: DrawModel
    @ObservedObject var state: PanelState

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Tabs(model: model)
            HStack {
                Text(model.inkTool.title).font(.system(size: 16, weight: .semibold)).id(model.inkTool).melts(0)
                Spacer()
                Code(model: model, onTyping: { state.onTyping?($0) })
            }
            .padding(EdgeInsets(top: 13, leading: 6, bottom: 13, trailing: 4))
            Swatches(model: model).padding(.horizontal, 5).padding(.bottom, 14)
            Field(model: model).frame(height: 138)
            HueStrip(model: model).frame(height: 16).padding(.top, 13)
            Button { model.useForAll() } label: {
                Text("Use for all tools").font(.system(size: 14, weight: .semibold)).frame(maxWidth: .infinity).frame(height: 38)
            }
            .buttonStyle(GlassStyle()).background(Capsule().fill(HUD.fill)).padding(.top, 14)
            .tip("Gives every tool this colour")
        }
        .padding(12).frame(width: ColourPanel.width)
        .hudGlass(radius: 26)
        .scaleEffect(state.isOpen ? 1 : 0.6, anchor: state.anchor).opacity(state.isOpen ? 1 : 0)
        .animation(state.isOpen ? Theme.spring(0.32, damping: 0.74) : Theme.isCalm ? nil : .easeOut(duration: 0.14), value: state.isOpen)
        .onAppear { state.isOpen = true }
        .environment(\.colorScheme, .dark)
    }
}

/// Which tool the panel is about. It does not pick the tool.
private struct Tabs: View {
    @ObservedObject var model: DrawModel

    var body: some View {
        PickRow(ids: ToolInks.tools, picked: model.inkTool, spacing: 0, patch: AnyShapeStyle(.white.opacity(0.24))) { tool in
            Button { model.show(tool) } label: {
                ToolIcon(tool: tool).offset(y: -3).frame(maxWidth: .infinity).frame(height: 42)
                    .overlay(alignment: .bottom) { Dash(color: model.inks[tool]).padding(.bottom, 5) }
            }
            .buttonStyle(GlassStyle(isOn: tool == model.inkTool)).tip(tool.title, isLabel: true).accessibilityLabel(tool.title)
            .accessibilityAddTraits(tool == model.inkTool ? .isSelected : [])
        }
        .padding(2).background(Capsule().fill(HUD.fill))
    }
}

/// The colour as text; press it to type or paste another. It works from the sixth digit on.
private struct Code: View {
    @ObservedObject var model: DrawModel
    let onTyping: (Bool) -> Void
    @State private var text = ""
    @State private var isTyping = false
    @FocusState private var hasFocus: Bool

    var body: some View {
        HStack(spacing: 8) {
            Circle().fill(Color(cgColor: model.color.cgColor)).frame(width: 18, height: 18).overlay(Circle().stroke(.white, lineWidth: 2))
            if isTyping {
                TextField("", text: $text).textFieldStyle(.plain).focused($hasFocus).focusEffectDisabled()
                    .onAppear { hasFocus = true }
                    // The short form only counts after Return: three digits can be the start of six.
                    .onChange(of: text) { _, t in if t.filter(\.isHexDigit).count == 6, let c = RGBA(hexText: t) { model.set(c, done: false) } }
                    .onSubmit(done)
                    .onExitCommand(perform: done)
                    .onChange(of: hasFocus) { _, on in if !on { done() } }
                    .accessibilityLabel("Colour code")
            } else {
                Text(model.color.hexText)
                Spacer(minLength: 0)
            }
        }
        .font(.system(size: 13.5, weight: .medium).monospacedDigit())
        .padding(.horizontal, 9).frame(width: 124, height: 34)
        .background(Capsule().fill(HUD.fill)).overlay(Capsule().strokeBorder(Theme.accentLit, lineWidth: 1.5).opacity(isTyping ? 1 : 0))
        .contentShape(Capsule())
        .onTapGesture { start() }
        .tip("Type a colour code")
        .accessibilityElement(children: isTyping ? .contain : .combine).accessibilityLabel("Colour code \(model.color.hexText)").accessibilityAddTraits(.isButton)
        .accessibilityAction { start() }
    }

    private func start() {
        guard !isTyping else { return }
        text = model.color.hexText
        onTyping(true)
        isTyping = true
    }

    private func done() {
        guard isTyping else { return }
        isTyping = false
        if let c = RGBA(hexText: text), c.hexText != model.color.hexText || model.isMixing { model.set(c) }
        onTyping(false)
    }
}

private struct Swatches: View {
    @ObservedObject var model: DrawModel

    var body: some View {
        HStack(spacing: 10) {
            ForEach(Palette.all.indices, id: \.self) { i in swatch(Palette.all[i].color, "\(Palette.all[i].name)  \(i + 1)") }
            ForEach(model.inks.own, id: \.hexText) { c in swatch(c, "My colour \(c.hexText)").transition(.scale(scale: 0.4).combined(with: .opacity)) }
        }
        .animation(Theme.spring(0.3, damping: 0.7), value: model.inks.own)
    }

    private func swatch(_ c: RGBA, _ name: String) -> some View {
        let isOn = c.hexText == model.color.hexText
        return Button { model.set(c) } label: {
            Circle().fill(Color(cgColor: c.cgColor)).frame(width: 24, height: 24).scaleEffect(isOn ? 0.8 : 1)
                .overlay(Circle().inset(by: -2.75).stroke(.white, lineWidth: 2.5).opacity(isOn ? 1 : 0))
                .animation(Theme.spring(0.24, damping: 0.6), value: isOn)
                .contentShape(Circle().inset(by: -5))
        }
        .buttonStyle(PressStyle()).tip(name, isLabel: true).accessibilityLabel(name).accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

/// Left to right stronger, up lighter.
private struct Field: View {
    @ObservedObject var model: DrawModel

    var body: some View {
        GeometryReader { g in
            let shape = RoundedRectangle(cornerRadius: 16, style: .continuous), c = model.mix
            ZStack {
                shape.fill(Color(cgColor: RGBA(h: c.h, s: 1, b: 1).cgColor))
                shape.fill(LinearGradient(colors: [.white, .white.opacity(0)], startPoint: .leading, endPoint: .trailing))
                shape.fill(LinearGradient(colors: [.black.opacity(0), .black], startPoint: .top, endPoint: .bottom))
                shape.strokeBorder(.white.opacity(0.2), lineWidth: 0.75)
            }
            .overlay { Knob(color: model.color).position(x: c.s * g.size.width, y: (1 - c.b) * g.size.height) }
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { put($0.location, g.size, done: false) }.onEnded { put($0.location, g.size, done: true) })
        }
        .accessibilityElement().accessibilityLabel("Strong and light")
        .accessibilityValue("\(Int(model.mix.s * 100)) percent strong, \(Int(model.mix.b * 100)) percent light")
        .accessibilityAdjustableAction { model.nudge(CGVector(dx: $0 == .increment ? 1 : -1, dy: 0), hue: false) }
        .tip("Drag to mix a colour. The arrow keys do it too")
    }

    private func put(_ p: CGPoint, _ size: CGSize, done: Bool) { model.mix(s: p.x / size.width, b: 1 - p.y / size.height, done: done) }
}

private struct HueStrip: View {
    @ObservedObject var model: DrawModel
    private static let all = (0...6).map { Color(cgColor: RGBA(h: CGFloat($0) / 6, s: 1, b: 1).cgColor) }

    var body: some View {
        GeometryReader { g in
            Capsule().fill(LinearGradient(colors: Self.all, startPoint: .leading, endPoint: .trailing))
                .overlay { Knob(color: RGBA(h: model.mix.h, s: 1, b: 1)).position(x: model.mix.h * g.size.width, y: g.size.height / 2) }
                .contentShape(Rectangle().inset(by: -6))
                .gesture(DragGesture(minimumDistance: 0).onChanged { model.mix(h: $0.location.x / g.size.width, done: false) }
                    .onEnded { model.mix(h: $0.location.x / g.size.width, done: true) })
        }
        .accessibilityElement().accessibilityLabel("Hue").accessibilityValue("\(Int(model.mix.h * 360)) degrees")
        .accessibilityAdjustableAction { model.nudge(CGVector(dx: $0 == .increment ? 1 : -1, dy: 0), hue: true) }
        .tip("Hue. Shift and the arrow keys do it too")
    }
}

private struct Knob: View {
    let color: RGBA

    var body: some View {
        Circle().fill(Color(cgColor: color.cgColor)).frame(width: 24, height: 24)
            .overlay(Circle().stroke(.white, lineWidth: 3)).shadow(color: .black.opacity(0.35), radius: 3, y: 1).allowsHitTesting(false)
    }
}
