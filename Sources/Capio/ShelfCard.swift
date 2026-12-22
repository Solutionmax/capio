import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// One capture in the overview: the picture, and under it where it came from; under the pointer that turns into what you can do with it.
struct ShelfCard: View, Equatable {
    let card: ShelfPlan.Card
    let isPicked: Bool
    let isAway: Bool
    let query: String
    let isUploading: Bool
    let isTrimming: Bool
    let showsSize: Bool
    /// Falls into place after this long; nil when it is simply there.
    let fallDelay: Double?
    let model: ShelfModel

    @State private var hover = false
    @State private var pointer = CGPoint.zero
    @State private var hasFallen = false

    private var record: CaptureRecord { card.record }

    /// The row moves with every step of a scroll; a card is only drawn again when something about itself changes.
    static func == (a: ShelfCard, b: ShelfCard) -> Bool {
        a.card.record == b.card.record && a.card.width == b.card.width && a.isPicked == b.isPicked && a.isAway == b.isAway && a.query == b.query
            && a.isUploading == b.isUploading && a.isTrimming == b.isTrimming && a.showsSize == b.showsSize
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            CardFace(record: record, url: model.library.url(for: record), width: card.width, query: query, isHovered: hover, showsSize: showsSize, pointer: pointer)
                .overlay { if isPicked { PickedRing() } }
                .opacity(isAway ? 0 : 1)
                .rotation3DEffect(.degrees(tilt.y), axis: (1, 0, 0), perspective: 0.4)
                .rotation3DEffect(.degrees(tilt.x), axis: (0, 1, 0), perspective: 0.4)
                .offset(y: hover ? -3 : 0)
                .onContinuousHover { if case .active(let p) = $0 { pointer = p } }
                .onTapGesture { model.look(record) }
                .onDrag { NSItemProvider(contentsOf: model.library.url(for: record)) ?? NSItemProvider() }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(spoken).accessibilityAddTraits(isPicked ? [.isButton, .isSelected] : .isButton)
                .accessibilityAction { model.look(record) }
            ZStack(alignment: .topLeading) {
                CardCaption(record: record).opacity(hover ? 0 : 1).accessibilityHidden(true)
                CardButtons(record: record, isUploading: isUploading, isTrimming: isTrimming, model: model)
                    .offset(x: -4, y: hover ? 4 : 0).opacity(hover ? 1 : 0).allowsHitTesting(hover)
            }
            .frame(width: card.width, height: 44, alignment: .topLeading)
        }
        .frame(width: card.width)
        .contentShape(Rectangle())
        .onHover { hover = $0 }
        .contextMenu { CardMenu(record: record, isTrimming: isTrimming, model: model) }
        .animation(Theme.spring(0.3, damping: 0.7), value: hover)
        .animation(Theme.spring(0.25, damping: 0.8), value: isPicked)
        .offset(y: hasFallen || Theme.isCalm ? 0 : fallDelay == nil ? 0 : -46).opacity(hasFallen || Theme.isCalm || fallDelay == nil ? 1 : 0)
        .onAppear { withAnimation(Theme.spring(0.46, damping: 0.66)?.delay(fallDelay ?? 0)) { hasFallen = true } }
    }

    private var tilt: CGPoint {
        guard hover, !Theme.isCalm else { return .zero }
        return CGPoint(x: (pointer.x / card.width - 0.5) * 9, y: (0.5 - pointer.y / ShelfPlan.face) * 7)
    }

    private var spoken: String {
        [record.app ?? record.kind.title, ShelfPlan.dayTitle(record.createdAt), ShelfPlan.clock(record.createdAt),
         record.duration.map(CaptureNaming.duration), record.linkTimeLeft(now: Date()).map { "public link, \($0)" }]
            .compactMap { $0 }.joined(separator: ", ")
    }
}

/// Around what the arrow keys are on: ink with the accent around it, readable on every picture.
struct PickedRing: View {
    var radius: CGFloat = 20

    var body: some View {
        RoundedRectangle(cornerRadius: radius + 3, style: .continuous).inset(by: -3).stroke(Theme.accentColor, lineWidth: 3)
            .background(RoundedRectangle(cornerRadius: radius + 1, style: .continuous).inset(by: -1).stroke(Color(nsColor: .windowBackgroundColor), lineWidth: 1.5))
    }
}

/// The picture: cropped from the top, a long one glides past under the pointer, a video or GIF plays there.
private struct CardFace: View {
    let record: CaptureRecord
    let url: URL
    let width: CGFloat
    let query: String
    let isHovered: Bool
    let showsSize: Bool
    let pointer: CGPoint
    @State private var image: NSImage?

    private static let radius: CGFloat = 20
    private var height: CGFloat { ShelfPlan.face }

    /// The whole picture at the size it is drawn in: at least the card, the rest hangs out below or on both sides.
    private var drawn: CGSize {
        guard record.pixelWidth > 1, record.pixelHeight > 1 else { return CGSize(width: width, height: height) }
        let k = max(width / CGFloat(record.pixelWidth), height / CGFloat(record.pixelHeight))
        return CGSize(width: CGFloat(record.pixelWidth) * k, height: CGFloat(record.pixelHeight) * k)
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Self.radius, style: .continuous)
        ZStack(alignment: .top) {
            Color.white
            if let image {
                Image(nsImage: image).resizable().interpolation(.high).frame(width: drawn.width, height: drawn.height)
                    .overlay(alignment: .topLeading) { if !query.isEmpty { FoundMarks(record: record, url: url, query: query, size: drawn, shown: height) } }
                    .offset(y: record.isLong && isHovered ? height - drawn.height : 0)
                    .animation(Theme.spring(min(max(Double(drawn.height) / 500, 1.6), 9), damping: 0.95), value: isHovered)
                    .transition(.opacity)
            }
            if isHovered, record.kind != .screenshot, !Theme.isCalm { MovingFace(url: url, isGIF: record.kind == .gif).frame(width: drawn.width, height: drawn.height) }
        }
        .frame(width: width, height: height, alignment: .top)
        .overlay { shine }
        .clipShape(shape)
        .overlay(alignment: .topTrailing) { if let badge { CardTag { Text(badge) } } }
        .overlay(alignment: .topLeading) { if let left = record.linkTimeLeft(now: Date()) { publicTag(left) } }
        .overlay(alignment: .bottomTrailing) {
            if isHovered || showsSize, record.bytes > 0 { CardTag { Text(CaptureNaming.size(record.bytes)) }.transition(.opacity) }
        }
        .overlay(shape.strokeBorder(Color.black.opacity(0.1), lineWidth: 0.5))
        .contentShape(shape)
        .background(shape.fill(.white).shadow(color: .black.opacity(isHovered ? 0.3 : 0.17), radius: isHovered ? 20 : 8, y: isHovered ? 16 : 5))
        // Again when the size changes: a trimmed video may start on another frame.
        .task(id: "\(url.path) \(record.bytes)") {
            image = Thumbnails.ready(record, url: url, width: width, height: height)
            guard image == nil else { return }
            let made = await Thumbnails.card(record, url: url, width: width, height: height)
            withAnimation(.easeOut(duration: 0.15)) { image = made }
        }
    }

    /// The light that follows the pointer.
    private var shine: some View {
        RadialGradient(colors: [.white.opacity(0.42), .clear], center: UnitPoint(x: pointer.x / width, y: pointer.y / height), startRadius: 0, endRadius: 170)
            .blendMode(.softLight).opacity(isHovered ? 1 : 0).allowsHitTesting(false)
    }

    /// Recordings say how long they are, a full page that it is one.
    private var badge: String? {
        let time = record.duration.map(CaptureNaming.duration)
        switch record.kind {
        case .screenshot: return record.isLong ? "Full page" : nil
        case .gif: return ["GIF", time].compactMap { $0 }.joined(separator: " ")
        case .screencast: return time ?? "Video"
        }
    }

    /// Everyone with the link can see it, and for how long still. A narrow card has room for the time only.
    private func publicTag(_ left: String) -> some View {
        CardTag(fill: AnyShapeStyle(Theme.accentColor)) {
            Image(systemName: "link").font(.system(size: 10, weight: .bold))
            Text(width >= 220 ? "Public, \(left)" : left)
        }
        .tip("The public link ends by itself a week after it was made")
    }
}

/// A small pill on the picture.
private struct CardTag<Content: View>: View {
    var fill = AnyShapeStyle(Color(red: 0.08, green: 0.1, blue: 0.13).opacity(0.78))
    @ViewBuilder let content: () -> Content

    var body: some View {
        HStack(spacing: 5) { content() }
            .font(.rounded(12.5)).foregroundStyle(.white).lineLimit(1).fixedSize()
            .padding(.horizontal, 10).frame(height: 24).background(Capsule().fill(fill)).padding(8)
    }
}

/// A video or GIF that plays under the pointer, without sound.
private struct MovingFace: View {
    let url: URL
    let isGIF: Bool
    @State private var player: AVPlayer?

    var body: some View {
        ZStack {
            if isGIF { GIFView(url: url) } else if let player { PlayerLayerView(player: player) }
        }
        .task {
            guard !isGIF else { return }
            // Not for a pointer that only passes by.
            try? await Task.sleep(for: .seconds(0.15))
            guard !Task.isCancelled else { return }
            let p = AVPlayer(url: url)
            p.isMuted = true
            p.play()
            player = p
            for await _ in NotificationCenter.default.notifications(named: AVPlayerItem.didPlayToEndTimeNotification, object: p.currentItem) {
                await p.seek(to: .zero)
                p.play()
            }
        }
        .onDisappear { player?.pause(); player = nil }
        .allowsHitTesting(false)
    }
}

/// AppKit plays a GIF by itself.
struct GIFView: NSViewRepresentable {
    let url: URL

    final class Surface: NSImageView {
        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }

    func makeNSView(context: Context) -> NSImageView {
        let v = Surface()
        v.imageScaling = .scaleProportionallyUpOrDown
        v.animates = true
        v.image = NSImage(contentsOf: url)
        // Its own size is the GIF's; the card says how large it is.
        for axis in [NSLayoutConstraint.Orientation.horizontal, .vertical] {
            v.setContentHuggingPriority(.defaultLow, for: axis)
            v.setContentCompressionResistancePriority(.defaultLow, for: axis)
        }
        return v
    }

    func updateNSView(_ v: NSImageView, context: Context) {}
}

/// Marks over the words the search found, one after the other.
private struct FoundMarks: View {
    let record: CaptureRecord
    let url: URL
    let query: String
    let size: CGSize
    /// How much of the height shows.
    let shown: CGFloat
    @State private var boxes: [CGRect] = []

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.clear
            ForEach(Array(boxes.enumerated()), id: \.offset) { i, box in FoundMark(box: box, delay: 0.12 + Double(min(i, 12)) * 0.04) }
        }
        .allowsHitTesting(false)
        .task(id: query) {
            boxes = []
            // Only when the picture has the words, and not for every letter that is typed.
            guard record.kind == .screenshot, let text = record.ocrText, !text.isEmpty else { return }
            try? await Task.sleep(for: .seconds(Theme.isCalm ? 0 : 0.2))
            guard !Task.isCancelled else { return }
            let part = min(shown, size.height)
            let words = await WordFinder.shared.words(in: url, width: size.width, height: part)
            guard !Task.isCancelled else { return }
            boxes = FoundWords.matches(words.map(\.text), query: query).map { i in
                let b = words[i].box
                return CGRect(x: b.minX * size.width - 4, y: b.minY * part - 2, width: b.width * size.width + 8, height: b.height * part + 4)
            }
        }
    }
}

private struct FoundMark: View {
    let box: CGRect
    let delay: Double
    @State private var isIn = false

    var body: some View {
        RoundedRectangle(cornerRadius: 5, style: .continuous).fill(Theme.accentColor.opacity(0.3))
            .overlay(RoundedRectangle(cornerRadius: 5, style: .continuous).strokeBorder(Theme.accentColor, lineWidth: 1.5))
            .frame(width: box.width, height: box.height)
            .scaleEffect(x: isIn || Theme.isCalm ? 1 : 0, anchor: .leading)
            .offset(x: box.minX, y: box.minY)
            .onAppear { withAnimation(Theme.spring(0.34, damping: 0.8)?.delay(delay)) { isIn = true } }
    }
}

/// The app it came from and the time; the kind of capture when the app is not known.
private struct CardCaption: View {
    let record: CaptureRecord

    var body: some View {
        HStack(spacing: 7) {
            AppBadge(name: record.app, id: record.appID, symbol: symbol)
            Text(record.app ?? record.kind.title).fontWeight(.semibold).lineLimit(1).truncationMode(.tail)
            Text(ShelfPlan.clock(record.createdAt)).monospacedDigit().foregroundStyle(PaneTint.mute).fixedSize()
            if record.link != nil { Image(systemName: "link").font(.system(size: 11, weight: .semibold)).foregroundStyle(PaneTint.mute) }
        }
        .font(.system(size: 13)).padding(.top, 10).padding(.leading, 3)
    }

    private var symbol: String {
        switch record.kind {
        case .screenshot: return "camera"
        case .screencast: return "video"
        case .gif: return "photo.stack"
        }
    }
}

/// What the pointer turns the caption into.
private struct CardButtons: View {
    let record: CaptureRecord
    let isUploading: Bool
    let isTrimming: Bool
    let model: ShelfModel
    @State private var done: String?

    var body: some View {
        HStack(spacing: 1) {
            button("copy", "square.on.square", "Copy") { model.copy(record) }
            linkButton
            if record.kind == .screenshot { button("pin", "pin", "Pin on screen", ticks: false) { model.pin(record) } }
            if record.kind == .screencast { button("trim", "scissors", "Trim", ticks: false) { model.trim(record) }.disabled(isTrimming) }
            button("trash", "trash", "Delete", ticks: false) { model.delete(record) }
        }
    }

    private var linkButton: some View {
        let hasLink = record.link != nil
        return Button {
            if hasLink { model.copyLink(record); tick("link") } else { model.upload(record) }
        } label: {
            Image(systemName: done == "link" ? "checkmark" : "link").font(.system(size: 14, weight: .semibold)).foregroundStyle(.white)
                .contentTransition(.symbolEffect(.replace))
                .frame(width: 36, height: 36).background(Circle().fill(done == "link" ? AnyShapeStyle(PaneTint.ok) : AnyShapeStyle(Theme.accentColor)))
        }
        .buttonStyle(PressStyle()).disabled(isUploading || (isTrimming && !hasLink)).opacity(isUploading ? 0.5 : 1)
        .tip(hasLink ? "Copy link" : "Create a public link", isLabel: true).accessibilityLabel(hasLink ? "Copy link" : "Create a public link")
    }

    private func button(_ id: String, _ symbol: String, _ name: String, ticks: Bool = true, action: @escaping () -> Void) -> some View {
        Button { action(); if ticks { tick(id) } } label: {
            Image(systemName: done == id ? "checkmark" : symbol).font(.system(size: 14, weight: .medium))
                .foregroundStyle(done == id ? AnyShapeStyle(PaneTint.ok) : AnyShapeStyle(.primary))
                .contentTransition(.symbolEffect(.replace))
                .frame(width: 36, height: 36)
        }
        .buttonStyle(PaneStyle()).tip(name, isLabel: true).accessibilityLabel(name)
    }

    /// A tick for a moment: it is done.
    private func tick(_ id: String) {
        withAnimation(Theme.spring(0.25)) { done = id }
        Task {
            try? await Task.sleep(for: .seconds(1.3))
            if done == id { withAnimation(Theme.spring(0.25)) { done = nil } }
        }
    }
}

/// Everything you can do with a capture, in words. Only Create External Link sends it to Amfora.
struct CardMenu: View {
    let record: CaptureRecord
    let isTrimming: Bool
    let model: ShelfModel

    private var actions: ShelfActions { model.actions }

    var body: some View {
        Button("Open File") { actions.open(record) }
        Button("Show in Finder") { actions.reveal(record) }
        Button("Copy File") { actions.copyFile(record) }
        Divider()
        if record.link != nil {
            Button("Copy Link") { model.copyLink(record) }
            Button("Open Link") { actions.openLink(record) }
            Button("Delete External Link") { actions.deleteUpload(record) }
        } else {
            // Off while the video is being trimmed: the link would get the old video.
            Button("Create External Link") { model.upload(record) }.disabled(isTrimming)
        }
        if record.kind == .screenshot {
            Divider()
            Button("Edit Image") { model.look(record) }
            Button("Pin to Screen") { model.pin(record) }
            Button("Copy Text") { actions.copyText(record) }.disabled((record.ocrText ?? "").isEmpty)
        } else if record.kind == .screencast {
            Divider()
            Button("Trim Video") { model.trim(record) }
        }
        Divider()
        Button("Delete", role: .destructive) { model.delete(record) }
    }
}
