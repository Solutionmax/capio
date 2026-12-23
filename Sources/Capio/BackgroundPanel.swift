import AppKit
import CapioCore
import SwiftUI

/// What lies behind the screenshot in the large view. Nil until one is chosen; the last one that was used comes first.
@MainActor
final class BackgroundModel: ObservableObject {
    @Published private(set) var style: BackgroundChoice?
    @Published private(set) var showsPanel = false
    /// The nine small pictures in the panel. The one from the picture comes when the picture is read.
    @Published private(set) var swatches: [BackgroundFill: CGImage]
    /// Another background, or the panel came or went.
    var onChange: () -> Void = {}
    private var last = Prefs.background
    static let swatch = CGSize(width: 46, height: 32)

    init() {
        swatches = Dictionary(uniqueKeysWithValues: BackgroundFill.allCases.filter { $0 != .own }.compactMap { fill in
            BackgroundPainter.swatch(fill, of: nil, size: CGSize(width: Self.swatch.width * 2, height: Self.swatch.height * 2)).map { (fill, $0) }
        })
    }

    /// G and the button. The first time the last style lies behind it at once.
    func toggle() {
        showsPanel.toggle()
        if showsPanel, style == nil { style = last }
        onChange()
    }

    func close() {
        guard showsPanel else { return }
        showsPanel = false
        onChange()
    }

    func pick(_ fill: BackgroundFill?) {
        style = fill.map { BackgroundChoice(fill: $0, space: last.space, corners: last.corners, hasShadow: last.hasShadow) }
        remember()
    }

    func set(space: Double? = nil, corners: Double? = nil, shadow: Bool? = nil) {
        let s = style ?? last
        style = BackgroundChoice(fill: s.fill, space: space ?? s.space, corners: corners ?? s.corners, hasShadow: shadow ?? s.hasShadow)
        remember()
    }

    private func remember() {
        if let style { last = style; Prefs.background = style }
        onChange()
    }

    /// The picture is read.
    func found(_ image: CGImage) {
        swatches[.own] = BackgroundPainter.swatch(.own, of: image, size: CGSize(width: Self.swatch.width * 2, height: Self.swatch.height * 2))
    }

    /// For the sliders, also when there is none.
    var shown: BackgroundChoice { style ?? last }
}

/// The backgrounds and how the picture lies on them, over the buttons of the large view.
struct BackgroundPanel: View {
    @ObservedObject var model: BackgroundModel
    /// The picture brings its own corners and shadow.
    let isCut: Bool
    static let height: CGFloat = 116

    var body: some View {
        VStack(spacing: 12) {
            HStack(spacing: 8) {
                Swatch(title: "None", image: nil, isOn: model.style == nil) { model.pick(nil) }
                ForEach(BackgroundFill.allCases, id: \.self) { fill in
                    Swatch(title: fill.title, image: model.swatches[fill], isOn: model.style?.fill == fill) { model.pick(fill) }
                }
            }
            HStack(spacing: 18) {
                Slide(title: "Space", value: model.shown.space, range: BackgroundChoice.spaces) { model.set(space: $0) }
                if isCut {
                    Text("It keeps its own corners and shadow").font(.system(size: 13, weight: .medium)).foregroundStyle(HUD.mute).lineLimit(1).fixedSize()
                } else {
                    Slide(title: "Corners", value: model.shown.corners, range: BackgroundChoice.allCorners) { model.set(corners: $0) }
                    Toggle("Shadow", isOn: Binding { model.shown.hasShadow } set: { model.set(shadow: $0) }).toggleStyle(Check())
                }
            }
            .frame(height: 30)
        }
        .padding(.horizontal, 18).frame(height: Self.height)
        .hudGlass(radius: 28)
        .accessibilityElement(children: .contain).accessibilityLabel("Background")
    }
}

private struct Swatch: View {
    let title: String
    let image: CGImage?
    let isOn: Bool
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        Button(action: action) {
            ZStack {
                if let image { Image(decorative: image, scale: 2).resizable() } else { Color.white.opacity(0.1); Image(systemName: "nosign").font(.system(size: 14, weight: .medium)).foregroundStyle(HUD.mute) }
            }
            .frame(width: BackgroundModel.swatch.width, height: BackgroundModel.swatch.height)
            .clipShape(shape).overlay(shape.strokeBorder(.white.opacity(0.22), lineWidth: 1))
            .overlay { if isOn { RoundedRectangle(cornerRadius: 13, style: .continuous).inset(by: -4).strokeBorder(.white, lineWidth: 2) } }
            .scaleEffect(hover ? 1.06 : 1)
            .contentShape(shape)
        }
        .buttonStyle(PressStyle()).onHover { hover = $0 }
        .animation(Theme.spring(0.22, damping: 0.6), value: hover).animation(Theme.spring(0.26, damping: 0.8), value: isOn)
        .tip(title, isLabel: true).accessibilityLabel(title).accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

private struct Slide: View {
    let title: String
    let value: Double
    let range: ClosedRange<Double>
    let set: (Double) -> Void
    private static let width: CGFloat = 116

    private var share: Double { (value - range.lowerBound) / (range.upperBound - range.lowerBound) }
    private func move(to share: Double) { set(range.lowerBound + min(max(share, 0), 1) * (range.upperBound - range.lowerBound)) }

    var body: some View {
        HStack(spacing: 12) {
            Text(title).font(.system(size: 13, weight: .semibold)).fixedSize()
            Capsule().fill(HUD.fill).frame(width: Self.width, height: 6)
                .overlay(alignment: .leading) { Capsule().fill(Theme.accentLit).frame(width: max(Self.width * share, 6)) }
                .overlay(alignment: .leading) { Circle().fill(.white).frame(width: 18, height: 18).shadow(color: .black.opacity(0.35), radius: 2, y: 1).offset(x: Self.width * share - 9) }
                .frame(height: 30).contentShape(Rectangle().inset(by: -6))
                .gesture(DragGesture(minimumDistance: 0).onChanged { move(to: $0.location.x / Self.width) })
        }
        .accessibilityElement().accessibilityLabel(title).accessibilityValue("\(Int((share * 100).rounded())) percent")
        .accessibilityAdjustableAction { move(to: share + ($0 == .increment ? 0.1 : -0.1)) }
    }
}

/// On or off in a row on smoked glass.
private struct Check: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            HStack(spacing: 8) {
                RoundedRectangle(cornerRadius: 6, style: .continuous).fill(configuration.isOn ? AnyShapeStyle(Theme.accentColor) : AnyShapeStyle(HUD.fill)).frame(width: 20, height: 20)
                    .overlay { Image(systemName: "checkmark").font(.system(size: 11, weight: .bold)).foregroundStyle(.white).opacity(configuration.isOn ? 1 : 0) }
                configuration.label.font(.system(size: 13, weight: .semibold)).fixedSize()
            }
            .frame(height: 30).contentShape(Rectangle())
        }
        .buttonStyle(PressStyle())
        .accessibilityRepresentation { Toggle(isOn: configuration.$isOn) { configuration.label } }
    }
}

// MARK: in the large view

extension Look {
    /// Follows the background: another place for the picture, and something behind it.
    func backgroundChanged() {
        model.hasBackground = model.background.style != nil
        model.isCopied = false
        guard let picture else { return }
        defer { placePill(glides: true) }
        let style = model.background.style, screen = screenSize
        // The panel takes room under the picture, never a part of it.
        let room = CGSize(width: screen.width, height: screen.height - (model.background.showsPanel ? BackgroundPanel.height + LookPods.gap : 0))
        let plain = LookPlace.frame(picture: picture.size, isLong: model.record.isLong, in: room)
        guard let style else { root.move(to: plain, background: nil); return }
        // Of a long picture there is only a part to see; that part gets the edge.
        let seen = CGSize(width: picture.size.width, height: min(picture.size.height, picture.size.width * plain.height / plain.width))
        let layout = BackgroundLayout(picture: seen, whole: picture.size, style: style, isCut: model.isCut)
        let k = 480 / max(layout.size.width, layout.size.height)
        guard let fill = BackgroundPainter.swatch(style.fill, of: small, size: CGSize(width: layout.size.width * k, height: layout.size.height * k)) else { return }
        root.move(to: LookPlace.frame(picture: layout.size, isLong: false, in: room), background: (layout, fill))
    }

    /// The picture is there: what is behind it can be made of it.
    func pictureIsRead(_ full: CGImage) {
        model.isCut = BackgroundPainter.isCut(full)
        let small = Exporter.small(full, width: 200)
        self.small = small
        model.background.found(small)
        if model.background.style != nil { backgroundChanged() }
    }

    /// With its marks, and on its background when it has one. Off the main thread: a large picture takes a moment.
    func exported() async -> CGImage? {
        guard let picture, let out = picture.export() else { return nil }
        guard let style = model.background.style else { return out }
        let scale = picture.scale
        return await Task.detached(priority: .userInitiated) { BackgroundPainter.render(out, scale: scale, style: style) }.value
    }
}
