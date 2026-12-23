import AppKit
import CapioCore
import SwiftUI

/// The groups of the bar next to each other. A group that comes splits off from the middle, one that goes melts back into it,
/// and one that shows something else takes its new width while the old buttons fade.
struct BarView: View {
    @ObservedObject var model: BarModel

    var body: some View {
        HStack(spacing: BarPlace.podGap) {
            if model.isShown {
                if let part = model.left { BarPod(model: model, place: .left, part: part) }
                if let part = model.middle { BarPod(model: model, place: .middle, part: part) }
                if let part = model.right { BarPod(model: model, place: .right, part: part) }
            }
        }
        .fixedSize()
        .onGeometryChange(for: CGFloat.self, of: \.size.width) { model.onWidth?($0) }
        .frame(width: Bar.size.width, height: Bar.size.height)
        .coordinateSpace(.named(Self.space))
        .environment(\.colorScheme, .dark)
    }

    static let space = "bar"
}

private struct BarPod: View {
    @ObservedObject var model: BarModel
    let place: BarModel.Place
    let part: BarModel.Part
    @State private var isOpen = false
    /// The middle of this group in the panel.
    @State private var mid = Bar.size.width / 2

    /// The big button is glass of its own colour, the others smoked glass.
    private var isButton: Bool { [.take, .record, .stop].contains(part) }

    var body: some View {
        content
            .frame(height: BarPlace.height)
            .modifier(Split(isOpen: isOpen, toMiddle: Bar.size.width / 2 - mid))
            .onGeometryChange(for: CGRect.self, of: { $0.frame(in: .named(BarView.space)) }) {
                mid = $0.midX
                model.frames[place] = $0
            }
            .onAppear { withAnimation(Theme.spring(0.38, damping: 0.74)) { isOpen = true } }
            .onDisappear { model.frames[place] = nil }
            .transition(Theme.isCalm ? .identity : .asymmetric(insertion: .identity, removal: .modifier(
                active: Split(isOpen: false, toMiddle: Bar.size.width / 2 - mid), identity: Split(isOpen: true, toMiddle: 0))))
    }

    @ViewBuilder private var content: some View {
        let inside = BarPart(model: model, part: part, ready: model.ready, recording: model.recording, isMini: model.isMini)
        if isButton {
            inside
        } else {
            // The glass stays, what is on it changes: the old buttons fade inside it while it takes its new width.
            ZStack {
                inside
                    .id([AnyHashable(part), part == .sources ? model.ready.map(ObjectIdentifier.init) : nil])
                    .transition(.asymmetric(insertion: .identity, removal: Theme.isCalm ? .identity : .opacity.animation(.easeOut(duration: 0.11))))
            }
            .padding(.horizontal, 8)
            .frame(height: BarPlace.height)
            .clipShape(Capsule())
            .foregroundStyle(HUD.ink)
            .background { Color.clear.frame(maxWidth: isOpen ? .infinity : BarPlace.height).hudGlass() }
        }
    }
}

/// A group on its way out of the middle of the bar, or back into it.
private struct Split: ViewModifier {
    let isOpen: Bool
    let toMiddle: CGFloat

    func body(content: Content) -> some View {
        content.scaleEffect(isOpen ? 1 : 0.86).opacity(isOpen ? 1 : 0).offset(x: isOpen ? 0 : toMiddle)
    }
}

/// What is in a group.
private struct BarPart: View {
    let model: BarModel
    let part: BarModel.Part
    // As they were when this group came: one that fades out still shows its own.
    let ready: ReadyModel?
    let recording: RecordingModel?
    let isMini: Bool

    var body: some View {
        switch part {
        case .tools: ToolsRow(model: model.tools)
        case .sources: if let ready { SourcesRow(model: ready) }
        case .kinds: KindsRow(model: model)
        case .take: TakeRow(model: model)
        case .record: GoButton(title: "Record", key: "⏎", look: .record, height: BarPlace.height) { model.onGo?() }
        case .counting:
            HStack(spacing: 3) {
                WordButton(title: "Cancel", key: "Esc", tip: "Back to setting up (Esc)") { model.onBack?() }.melts(0)
                if model.mode.isRecorded {
                    WordButton(title: "Start now", key: "⏎", tip: "Start without waiting (Return)") { model.onGo?() }.melts(1)
                } else {
                    WordButton(title: "Take now", key: "⏎", tip: "Take it without waiting (Return)") { model.onGo?() }.melts(1)
                }
            }
        case .time: if let recording { TimeRow(model: recording, isMini: isMini) }
        case .controls: if let recording { ControlsRow(model: recording) }
        case .stop: GoButton(title: "Stop", look: .record, height: BarPlace.height) { recording?.actions.stop() }.tip("Stop and save")
        case .saving:
            HStack(spacing: 9) {
                ProgressView().controlSize(.small)
                Text("Saving").font(.system(size: 14, weight: .semibold))
            }
            .padding(.horizontal, 10).melts(0)
        }
    }
}

/// Take, with the timer of a screenshot next to it; Copy for Text.
private struct TakeRow: View {
    @ObservedObject var model: BarModel
    @State private var spot = ScreenSpot()

    var body: some View {
        HStack(spacing: BarPlace.podGap) {
            if model.mode == .capture {
                GlassButton(symbol: "timer", tip: "Timer  W", isOn: model.timer > 0, soft: true, size: HUD.button) { model.onTimer?(spot.top) }
                    .padding(8).hudGlass().background(spot.view)
                    .accessibilityLabel("Timer").accessibilityValue(model.timer == 0 ? "Off" : "\(model.timer) seconds")
            }
            GoButton(title: title, key: "⏎", height: BarPlace.height) { model.onGo?() }
        }
    }

    private var title: String { model.mode == .capture && model.timer > 0 ? "Take in \(model.timer)" : model.mode.go }
}

/// Screenshot, Full page, Text, Video, GIF.
private struct KindsRow: View {
    @ObservedObject var model: BarModel

    var body: some View {
        PickRow(ids: CaptureMode.allCases, picked: model.mode, patch: AnyShapeStyle(.white.opacity(0.24))) { mode in
            Button { model.pick(mode) } label: {
                HStack(spacing: 7) {
                    KindIcon(mode: mode)
                    if !model.isNarrow || mode == model.mode {
                        Text(mode.title).font(.system(size: 14, weight: .semibold)).lineLimit(1).fixedSize()
                    }
                }
                .padding(.horizontal, 11).frame(height: HUD.button)
            }
            .buttonStyle(GlassStyle(isOn: mode == model.mode))
            .tip(tip(mode)).accessibilityLabel(mode.title).accessibilityAddTraits(mode == model.mode ? .isSelected : [])
            .melts(CaptureMode.allCases.firstIndex(of: mode) ?? 0)
        }
    }

    private func tip(_ mode: CaptureMode) -> String {
        switch mode {
        case .capture: return "A picture of this area"
        case .fullPage: return "Scrolls the page and takes all of it as one picture"
        case .text: return "Copies the words in this area, or what a QR code says"
        case .screencast: return "Record this area with sound and webcam"
        case .gif: return "Record this area as a short GIF without sound"
        }
    }
}

private struct KindIcon: View {
    let mode: CaptureMode

    var body: some View {
        switch mode {
        case .capture: Image(systemName: "camera").font(.system(size: 14.5, weight: .medium))
        case .fullPage: Image(systemName: "doc.text").font(.system(size: 14.5, weight: .medium))
        case .text: Image(systemName: "text.viewfinder").font(.system(size: 14.5, weight: .medium))
        case .screencast: Image(systemName: "video").font(.system(size: 14.5, weight: .medium))
        case .gif:
            Text("GIF").font(.system(size: 7, weight: .heavy, design: .rounded)).frame(width: 19, height: 14)
                .overlay(RoundedRectangle(cornerRadius: 4, style: .continuous).strokeBorder(lineWidth: 1.5))
        }
    }
}

/// A word on glass with the key that does the same.
struct WordButton: View {
    let title: String
    var key: String?
    let tip: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 7) {
                Text(title).font(.system(size: 14, weight: .semibold))
                if let key { Text(key).font(.system(size: 12, weight: .medium)).opacity(0.6) }
            }
            .lineLimit(1).fixedSize()
            .padding(.horizontal, 14).frame(height: HUD.button)
        }
        .buttonStyle(GlassStyle()).tip(tip).accessibilityLabel(title)
    }
}

/// A button on glass without a look of its own: a light patch under the pointer, and it gives a little when pressed.
struct GlassStyle: ButtonStyle {
    /// Picked: the patch behind it comes from the row it is in.
    var isOn = false

    func makeBody(configuration: Configuration) -> some View { GlassLabel(configuration: configuration, isOn: isOn) }
}

private struct GlassLabel: View {
    let configuration: ButtonStyleConfiguration
    let isOn: Bool
    @State private var hover = false

    var body: some View {
        configuration.label
            .background(Capsule().fill(.white.opacity(hover && !isOn ? 0.12 : 0)))
            .contentShape(Capsule())
            .scaleEffect(configuration.isPressed ? 0.95 : 1)
            .onHover { hover = $0 }
            .animation(Theme.spring(0.2, damping: 0.6), value: configuration.isPressed)
            .animation(.easeOut(duration: 0.12), value: hover)
    }
}

/// Buttons of which one is picked. The patch behind it slides to the next one, its front edge ahead of its back.
struct PickRow<ID: Hashable, Label: View>: View {
    let ids: [ID]
    let picked: ID?
    var spacing: CGFloat = 3
    let patch: AnyShapeStyle
    @ViewBuilder let label: (ID) -> Label
    @State private var frames: [ID: CGRect] = [:]
    @State private var left: CGFloat = 0
    @State private var right: CGFloat = 0
    @State private var isOn = false
    @Namespace private var space

    var body: some View {
        HStack(spacing: spacing) {
            ForEach(ids, id: \.self) { id in
                label(id).onGeometryChange(for: CGRect.self, of: { $0.frame(in: .named(space)) }) { frames[id] = $0 }
            }
        }
        .background(alignment: .leading) {
            Capsule().fill(patch).frame(width: max(right - left, 0)).scaleEffect(isOn ? 1 : 0.6).opacity(isOn ? 1 : 0).offset(x: left)
        }
        .coordinateSpace(.named(space))
        .onChange(of: picked) { _, now in slide(to: now) }
        .onChange(of: frames) { _, all in
            guard let f = picked.flatMap({ all[$0] }) else { return }
            left = f.minX; right = f.maxX; isOn = true
        }
    }

    private func slide(to id: ID?) {
        guard let id, let f = frames[id] else {
            withAnimation(Theme.spring(0.24, damping: 0.8)) { isOn = false }
            return
        }
        guard isOn else { // out of nothing, where it is
            left = f.minX; right = f.maxX
            withAnimation(Theme.spring(0.24, damping: 0.6)) { isOn = true }
            return
        }
        let ahead = Theme.spring(0.22), behind = Theme.spring(0.36), goesRight = f.minX > left
        withAnimation(goesRight ? behind : ahead) { left = f.minX }
        withAnimation(goesRight ? ahead : behind) { right = f.maxX }
    }
}

/// Buttons come into focus one after the other when their group changes.
private struct Melts: ViewModifier {
    let index: Int
    @State private var isThere = false

    func body(content: Content) -> some View {
        content.opacity(isThere ? 1 : 0).blur(radius: isThere ? 0 : 6).offset(y: isThere ? 0 : 8)
            .onAppear { withAnimation(Theme.spring(0.32, damping: 0.8)?.delay(0.04 + 0.022 * Double(index))) { isThere = true } }
    }
}

extension View {
    func melts(_ index: Int) -> some View { modifier(Melts(index: index)) }
}
