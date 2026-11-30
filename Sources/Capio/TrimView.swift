import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// The Trim Video window's content: preview, play row, filmstrip with the yellow handles, the numbers, the buttons.
struct TrimView: View {
    @ObservedObject var model: TrimModel
    let keepWhole: () -> Void
    let save: () -> Void

    /// The labels around the numbers; the numbers themselves are in the primary colour.
    static let label = Color.primary.opacity(0.72)

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            preview
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(.top, 24)
            playRow.padding(.top, 18)
            Filmstrip(model: model)
                .frame(height: TrimModel.stripHeight)
                .padding(.top, 12)
            times.padding(.top, 9)
            footer.padding(.top, 12).padding(.bottom, 14).padding(.trailing, -24)
        }
        .padding(.horizontal, 40)
        .frame(minWidth: 640, minHeight: 440)
        .background(Color(nsColor: .windowBackgroundColor))
    }

    private var preview: some View {
        ZStack {
            Color.black.opacity(0.06)
            if let still = model.still {
                Image(nsImage: still).resizable().aspectRatio(contentMode: .fit)
            }
            if model.showsPlayer {
                PlayerLayerView(player: model.player)
            }
        }
        .aspectRatio(model.aspect, contentMode: .fit)
        .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 4, style: .continuous).stroke(Color.black.opacity(0.25), lineWidth: 0.5))
        .onTapGesture { model.togglePlay() }
    }

    private var playRow: some View {
        HStack(spacing: 12) {
            Button { model.togglePlay() } label: {
                Image(systemName: model.isPlaying ? "pause.fill" : "play.fill")
                    .font(.system(size: 12, weight: .bold)).foregroundStyle(Color(white: 0.11))
                    .frame(width: 30, height: 30)
                    .background(Color.white, in: Circle())
                    .overlay(Circle().stroke(Color.black.opacity(0.25), lineWidth: 0.5))
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .keyboardShortcut(.space, modifiers: [])
            .help(model.isPlaying ? "Pause (Space)" : "Play (Space)")
            .accessibilityLabel(model.isPlaying ? "Pause" : "Play")
            (Text(CaptureNaming.duration(model.playhead)).foregroundStyle(.primary)
                + Text(" of \(CaptureNaming.duration(model.duration))").foregroundStyle(.secondary))
                .font(.system(size: 13, weight: .semibold, design: .monospaced))
        }
    }

    private var times: some View {
        let parts = TrimMath.lengthParts(model.range, bytes: model.bytes, duration: model.duration)
        return HStack(spacing: 8) {
            Text("Start ") + value(CaptureNaming.duration(model.range.start))
            Spacer(minLength: 8)
            Text("Length ") + value(parts.length) + Text(" · ") + value(parts.size) + Text(" (was \(parts.was))")
            Spacer(minLength: 8)
            Text("End ") + value(CaptureNaming.duration(model.range.end))
        }
        .font(.system(size: 12.5, weight: .semibold, design: .monospaced))
        .foregroundStyle(Self.label)
        .lineLimit(1)
    }

    private func value(_ s: String) -> Text { Text(s).foregroundStyle(.primary) }

    private var footer: some View {
        HStack(spacing: 10) {
            if model.record.link != nil {
                Label("This video has a link. The link keeps the old video; create a new link after saving.", systemImage: "link")
                    .font(.system(size: 12)).foregroundStyle(.secondary).lineLimit(2)
            }
            Spacer(minLength: 10)
            if model.isSaving { ProgressView().controlSize(.small) }
            Button("Keep Whole Video", action: keepWhole)
                .buttonStyle(WindowButtonStyle())
                .keyboardShortcut(.cancelAction)
                .help("Keep everything (Esc)")
            Button("Save", action: save)
                .buttonStyle(WindowButtonStyle(primary: true))
                .keyboardShortcut(.defaultAction)
                .help("Save the trimmed video (Return)")
        }
        .disabled(model.isSaving)
    }
}

/// The strip of frames: grey outside the part that stays, yellow handles at its ends, a white playhead.
/// Press and drag on a handle to move it, anywhere else to look at that moment.
struct Filmstrip: View {
    @ObservedObject var model: TrimModel
    @State private var grab: TrimModel.Grab?

    static let yellow = Color(red: 1, green: 0xC9 / 255, blue: 0x3C / 255)
    static let shade = Color(red: 30 / 255, green: 30 / 255, blue: 36 / 255).opacity(0.55)
    /// Width of the yellow handle on either side, and of the top and bottom edge.
    static let handle: CGFloat = 14
    static let edge: CGFloat = 3

    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width, h = geo.size.height
            let sx = x(model.range.start, w), ex = x(model.range.end, w)
            // A very short part still gets room for both handles.
            let frameWidth = max(ex - sx, 2 * Self.handle)
            let frameX = min(max((sx + ex) / 2 - frameWidth / 2, 0), max(w - frameWidth, 0))
            ZStack(alignment: .topLeading) {
                ZStack(alignment: .topLeading) {
                    thumbnails(width: w, height: h)
                    Self.shade.frame(width: max(sx, 0), height: h)
                    Self.shade.frame(width: max(w - ex, 0), height: h).offset(x: ex)
                }
                .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                KeepFrame()
                    .fill(Self.yellow, style: FillStyle(eoFill: true))
                    .overlay(alignment: .leading) { grip.padding(.leading, (Self.handle - 3) / 2) }
                    .overlay(alignment: .trailing) { grip.padding(.trailing, (Self.handle - 3) / 2) }
                    .frame(width: frameWidth, height: h)
                    .offset(x: frameX)
                RoundedRectangle(cornerRadius: 1.5)
                    .fill(Color.white)
                    .frame(width: 3, height: h + 8)
                    .shadow(color: .black.opacity(0.45), radius: 0.5)
                    .offset(x: x(model.playhead, w) - 1.5, y: -4)
            }
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0)
                .onChanged { g in
                    let held = grab ?? model.grab(atX: g.startLocation.x, width: w)
                    grab = held
                    model.drag(held, toX: g.location.x, width: w)
                }
                .onEnded { _ in grab = nil })
            .accessibilityElement()
            .accessibilityLabel("Filmstrip")
            .accessibilityValue("Start \(CaptureNaming.duration(model.range.start)), end \(CaptureNaming.duration(model.range.end))")
        }
    }

    private var grip: some View {
        RoundedRectangle(cornerRadius: 1.5).fill(Color(red: 0x6B / 255, green: 0x4E / 255, blue: 0)).frame(width: 3, height: 16)
    }

    private func x(_ t: Double, _ width: CGFloat) -> CGFloat {
        CGFloat(TrimMath.x(of: t, width: Double(width), duration: model.duration))
    }

    @ViewBuilder private func thumbnails(width w: CGFloat, height h: CGFloat) -> some View {
        let frames = model.frames
        HStack(spacing: 0) {
            ForEach(frames.indices, id: \.self) { i in
                Image(nsImage: frames[i]).resizable().aspectRatio(contentMode: .fill)
                    .frame(width: w / CGFloat(max(frames.count, 1)), height: h).clipped()
                    .overlay(alignment: .trailing) { Color.black.opacity(0.12).frame(width: 1) }
            }
        }
        .frame(width: w, height: h, alignment: .leading)
        .background(Color(red: 0xC9 / 255, green: 0xCE / 255, blue: 0xD8 / 255))
    }
}

/// The yellow frame around the part that stays: thick sides (the handles), thin top and bottom.
struct KeepFrame: Shape {
    func path(in r: CGRect) -> Path {
        var p = Path(roundedRect: r, cornerRadius: 7, style: .continuous)
        p.addRect(CGRect(x: r.minX + Filmstrip.handle, y: r.minY + Filmstrip.edge,
                         width: max(r.width - 2 * Filmstrip.handle, 0), height: max(r.height - 2 * Filmstrip.edge, 0)))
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
