import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// The Trim Video window: a large picture, the strip under it and the numbers.
struct TrimView: View {
    @ObservedObject var model: TrimModel
    /// Its link keeps the old video.
    var hasLink = false
    let close: () -> Void
    let delete: () -> Void
    let save: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            preview.frame(maxWidth: .infinity, maxHeight: .infinity).padding(.top, 22)
            TrimPods(model: model, stripWidth: 520, hasKeys: true, delete: delete, save: save).padding(.top, 20)
            times.padding(.top, 14)
            Text(hasLink ? "This video has a link. The link keeps the old video; make a new one after saving." : " ")
                .font(.system(size: 12)).foregroundStyle(.secondary).padding(.top, 6).padding(.bottom, 16)
        }
        .padding(.horizontal, 32)
        .frame(minWidth: 910, minHeight: 460)
        .background(Color(nsColor: .windowBackgroundColor))
        .background { Button("Keep the whole video", action: close).keyboardShortcut(.cancelAction).opacity(0).accessibilityHidden(true) }
    }

    private var preview: some View {
        ZStack {
            Color.black.opacity(0.06)
            if let still = model.still { Image(nsImage: still).resizable().aspectRatio(contentMode: .fit) }
            if model.showsPlayer { PlayerLayerView(player: model.player) }
        }
        .aspectRatio(model.aspect, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).stroke(Color.black.opacity(0.25), lineWidth: 0.5))
        .shadow(color: .black.opacity(0.22), radius: 18, y: 10)
        .onTapGesture { model.pressPlay() }
    }

    private var times: some View {
        let parts = TrimMath.lengthParts(model.range, bytes: model.bytes, duration: model.duration)
        return HStack(spacing: 22) {
            Text("From ") + value(CaptureNaming.duration(model.range.start)) + Text(" to ") + value(CaptureNaming.duration(model.range.end))
            Text("Length ") + value(parts.length) + Text(" of \(CaptureNaming.duration(model.duration))")
            Text("About ") + value(parts.size) + Text(", was \(parts.was)")
        }
        .font(.rounded(12.5, .medium)).foregroundStyle(.secondary).lineLimit(1)
    }

    private func value(_ s: String) -> Text { Text(s).foregroundStyle(.primary).fontWeight(.semibold) }
}

/// Play, the film strip and the time | the zoom, when there were clicks | delete | Save.
struct TrimPods: View {
    @ObservedObject var model: TrimModel
    var stripWidth: CGFloat = 430
    /// In a window the buttons have their keys themselves; the panel after a recording listens for them.
    var hasKeys = false
    let delete: () -> Void
    let save: () -> Void
    /// What the switch adds to the width.
    static let zoomWidth: CGFloat = 178 + BarPlace.podGap

    var body: some View {
        HStack(spacing: BarPlace.podGap) {
            Pod {
                play
                Filmstrip(model: model).frame(width: stripWidth, height: TrimModel.stripHeight).padding(.leading, 10)
                Text(CaptureNaming.duration(model.range.length)).font(.rounded(17)).contentTransition(.numericText())
                    .frame(minWidth: 44).padding(.leading, 20).padding(.trailing, 8)
                    .accessibilityLabel("Length \(CaptureNaming.duration(model.range.length))")
            }
            if model.zoom != nil { Pod { zoom } }
            Pod { GlassButton(symbol: "trash", tip: "Delete", action: delete) }
            GoButton(title: model.isSaving ? "Saving" : "Save", key: model.isSaving ? nil : "⏎", height: BarPlace.height, action: save)
                .keyboardShortcut(hasKeys ? .defaultAction : nil).tip("Keep what is between the grips (Return)")
        }
        .fixedSize()
        .disabled(model.isSaving)
        .environment(\.colorScheme, .dark)
    }

    private var zoom: some View {
        Toggle(isOn: Binding(get: { model.isZoomed }, set: { model.set(zoom: $0) })) {
            Text("Zoom to clicks").font(.system(size: 14, weight: .semibold)).fixedSize()
        }
        .toggleStyle(HUDSwitch()).padding(.leading, 12).padding(.trailing, 2)
        .tip(model.isZoomed ? "The video goes closer to where you clicked (Z)" : "Go closer to where you clicked (Z)")
    }

    private var play: some View {
        GlassButton(symbol: model.isPlaying ? "pause.fill" : "play.fill", tip: model.isPlaying ? "Pause (Space)" : "Play (Space)") { model.pressPlay() }
            .keyboardShortcut(hasKeys ? KeyboardShortcut(.space, modifiers: []) : nil)
    }
}

/// A switch on dark glass: the words are part of it, and on is the accent.
private struct HUDSwitch: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            HStack(spacing: 11) {
                configuration.label
                Capsule().fill(configuration.isOn ? Theme.accentColor : .white.opacity(0.2)).frame(width: 40, height: 24)
                    .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                        Circle().fill(.white).frame(width: 19, height: 19).padding(2.5).shadow(color: .black.opacity(0.3), radius: 2, y: 1)
                    }
            }
            .frame(minHeight: HUD.button).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .animation(Theme.spring(0.3, damping: 0.7), value: configuration.isOn)
        .accessibilityRepresentation { Toggle(isOn: configuration.$isOn) { configuration.label } }
    }
}

/// The strip of frames with the sound under it: darker outside the part that stays, a grip in the accent at each end of it, a white
/// playhead. Press and drag on a grip to move it, anywhere else to look at that moment.
struct Filmstrip: View {
    @ObservedObject var model: TrimModel
    @State private var grab: TrimModel.Grab?

    /// Width of a grip, and of the edge above and under the part that stays.
    static let grip: CGFloat = 12, edge: CGFloat = 3
    private static let shade = Color(red: 14 / 255, green: 20 / 255, blue: 27 / 255).opacity(0.74)

    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width, h = geo.size.height
            let sx = x(model.range.start, w), ex = x(model.range.end, w)
            ZStack(alignment: .topLeading) {
                ZStack(alignment: .topLeading) {
                    thumbnails(width: w, height: h)
                    sound(width: w).frame(width: w, height: h, alignment: .bottom)
                    Self.shade.frame(width: max(sx, 0), height: h)
                    Self.shade.frame(width: max(w - ex, 0), height: h).offset(x: ex)
                }
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                KeepFrame().fill(Theme.accentColor, style: FillStyle(eoFill: true))
                    .overlay(alignment: .leading) { line.padding(.leading, (Self.grip - 3) / 2) }
                    .overlay(alignment: .trailing) { line.padding(.trailing, (Self.grip - 3) / 2) }
                    .frame(width: ex - sx + 18, height: h + 2 * Self.edge)
                    .offset(x: sx - 9, y: -Self.edge)
                RoundedRectangle(cornerRadius: 1.5).fill(.white)
                    .frame(width: 3, height: h + 8).shadow(color: .black.opacity(0.7), radius: 3)
                    .offset(x: x(model.playhead, w) - 1.5, y: -4)
            }
            // The grips stick out a little at both ends.
            .contentShape(Rectangle().inset(by: -10))
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { g in
                    let held = grab ?? model.grab(atX: g.startLocation.x, width: w)
                    grab = held
                    model.drag(held, toX: g.location.x, width: w)
                }
                .onEnded { _ in grab = nil })
        }
        .accessibilityElement(children: .contain)
        .overlay { HStack { slider("Start", start: true); Spacer(); slider("End", start: false) } }
    }

    /// The grips for VoiceOver.
    private func slider(_ name: String, start: Bool) -> some View {
        Color.clear.frame(width: 1).allowsHitTesting(false)
            .accessibilityElement().accessibilityLabel(name)
            .accessibilityValue(CaptureNaming.duration(start ? model.range.start : model.range.end))
            .accessibilityAdjustableAction { way in
                model.look(at: (start ? model.range.start : model.range.end) + (way == .increment ? 0.5 : -0.5))
                model.cutHere(start: start)
            }
    }

    private var line: some View { RoundedRectangle(cornerRadius: 1.5).fill(.white).frame(width: 3, height: 16) }

    private func x(_ t: Double, _ width: CGFloat) -> CGFloat {
        CGFloat(TrimMath.x(of: t, width: Double(width), duration: model.duration))
    }

    @ViewBuilder private func thumbnails(width w: CGFloat, height h: CGFloat) -> some View {
        let frames = model.frames
        HStack(spacing: 0) {
            ForEach(frames.indices, id: \.self) { i in
                Image(nsImage: frames[i]).resizable().aspectRatio(contentMode: .fill)
                    .frame(width: w / CGFloat(max(frames.count, 1)), height: h).clipped()
            }
        }
        .frame(width: w, height: h, alignment: .leading)
        .background(Color(white: 0.13))
    }

    @ViewBuilder private func sound(width w: CGFloat) -> some View {
        if !model.wave.isEmpty {
            Canvas { ctx, size in
                let step = size.width / CGFloat(model.wave.count)
                for (i, v) in model.wave.enumerated() {
                    let h = 2 * (1.2 + 7 * CGFloat(v)), r = CGRect(x: (CGFloat(i) + 0.5) * step - 1, y: size.height / 2 + 1 - h / 2, width: 2, height: h)
                    ctx.fill(Path(roundedRect: r, cornerRadius: 1), with: .color(.white.opacity(0.92)))
                }
            }
            .frame(width: w, height: 22)
            .background(LinearGradient(colors: [.clear, Color(red: 8 / 255, green: 20 / 255, blue: 28 / 255).opacity(0.72)], startPoint: .top, endPoint: .bottom))
        }
    }
}

/// The frame around the part that stays: thick sides (the grips), thin top and bottom.
struct KeepFrame: Shape {
    func path(in r: CGRect) -> Path {
        var p = Path(roundedRect: r, cornerRadius: 13, style: .continuous)
        p.addRoundedRect(in: CGRect(x: r.minX + Filmstrip.grip, y: r.minY + Filmstrip.edge, width: max(r.width - 2 * Filmstrip.grip, 0),
                                    height: max(r.height - 2 * Filmstrip.edge, 0)), cornerSize: CGSize(width: 4, height: 4))
        return p
    }
}

/// The video itself, as the player shows it.
struct PlayerLayerView: NSViewRepresentable {
    let player: AVPlayer

    /// Lets clicks through to the preview's tap (play and pause).
    final class Surface: NSView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }

    func makeNSView(context: Context) -> NSView {
        let view = Surface()
        let layer = AVPlayerLayer(player: player)
        layer.videoGravity = .resizeAspect
        view.layer = layer
        view.wantsLayer = true
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        (view.layer as? AVPlayerLayer)?.player = player
    }
}
