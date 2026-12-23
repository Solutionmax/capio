import AppKit
import CapioCore
import SwiftUI

/// The card or the notice, with the room its shadow needs.
struct ToastView: View {
    @ObservedObject var model: Toast
    @State private var hover = false

    static let inset = EdgeInsets(top: ToastPlacement.cardInset, leading: HUD.room, bottom: HUD.room, trailing: HUD.room)

    var body: some View {
        Group {
            if model.isCard { CardView(model: model) } else { NoticeView(model: model) }
        }
        .overlay(alignment: .topLeading) { CloseButton(isShown: hover) { model.hide() } }
        // It comes out of the icon in the menu bar and goes back into it.
        .scaleEffect(model.isShown || Theme.isCalm ? 1 : 0.72, anchor: UnitPoint(x: 0.6, y: -0.08))
        .opacity(model.isShown ? 1 : 0)
        .contentShape(Rectangle().inset(by: -10)) // with the close button, without the room for the shadow
        .onHover { hover = $0; model.hovering = $0 }
        .padding(Self.inset)
        .environment(\.colorScheme, .dark)
    }
}

/// Takes a card away. Always in the tree, so the keyboard and VoiceOver can reach it; only shown under the pointer.
struct CloseButton: View {
    let isShown: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "xmark").font(.system(size: 9, weight: .bold)).foregroundStyle(.white)
                .frame(width: 24, height: 24).background(CardNote.fill, in: Circle())
                .overlay(Circle().strokeBorder(.white.opacity(0.3), lineWidth: 0.5))
        }
        .buttonStyle(PressStyle()).tip("Close").accessibilityLabel("Close").offset(x: -9, y: -9).opacity(isShown ? 1 : 0)
    }
}

/// A few words in a corner of a card.
struct CardNote: View {
    let text: String
    static let fill = Color(red: 12 / 255, green: 18 / 255, blue: 25 / 255).opacity(0.84)

    var body: some View {
        Text(text).font(.rounded(12)).foregroundStyle(.white).lineLimit(1)
            .padding(.horizontal, 10).padding(.vertical, 4.5).background(Self.fill, in: Capsule())
    }
}

/// It is on the clipboard.
struct CopiedTag: View {
    var body: some View {
        HStack(spacing: 5) {
            Image(systemName: "checkmark").font(.system(size: 11, weight: .heavy)).foregroundStyle(HUD.ok)
            Text("Copied").font(.rounded(13)).foregroundStyle(.white)
        }
        .padding(.horizontal, 10).padding(.vertical, 4).background(CardNote.fill, in: Capsule())
    }
}

/// The white edge of a card and its shadow.
struct CardShadow: View {
    var body: some View {
        RoundedRectangle(cornerRadius: CardView.radius + 3, style: .continuous).fill(.white).padding(-3)
            .overlay { RoundedRectangle(cornerRadius: CardView.radius + 3, style: .continuous).stroke(.black.opacity(0.25), lineWidth: 0.5).padding(-3) }
            .shadow(color: .black.opacity(0.36), radius: 24, y: 14)
            // Gone at the menu bar: when that hides itself the shadow would end in a line there.
            .mask { VStack(spacing: 0) { LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: 9); Color.black }
                .padding(EdgeInsets(top: -ToastPlacement.cardInset, leading: -HUD.room, bottom: -HUD.room, trailing: -HUD.room)) }
    }
}

/// The picture just taken, and what you can do with it.
struct CardView: View {
    @ObservedObject var model: Toast
    @State private var pan: CGFloat = 0

    static let width: CGFloat = 300, radius: CGFloat = 22, bar: CGFloat = 46

    /// The size on the card of a picture this large.
    static func size(of picture: CGSize) -> CGSize {
        guard picture.width > 0, picture.height > 0 else { return CGSize(width: width, height: 150) }
        return CGSize(width: width, height: min(max((width * picture.height / picture.width).rounded(), 110), 216))
    }

    var body: some View {
        VStack(spacing: 11) {
            picture
            HStack(spacing: 7) {
                LinkButton(model: model).frame(maxWidth: .infinity)
                    .modifier(DropIn(isOpen: model.isShown, x: 40, delay: 0.16))
                others.modifier(DropIn(isOpen: model.isShown, x: -40, delay: 0.21))
            }
            if before != nil {
                PairButton { if let r = model.record { model.actions.pair(r) } }.padding(.top, -4)
                    .modifier(DropIn(isOpen: model.isShown, x: 0, delay: 0.26))
            }
        }
        .frame(width: Self.width)
    }

    // MARK: picture

    private var natural: CGSize { model.thumbnail?.size ?? .zero }

    private var picture: some View {
        let size = Self.size(of: natural)
        let k = natural.width > 0 ? max(size.width / natural.width, size.height / natural.height) : 1
        let shape = RoundedRectangle(cornerRadius: Self.radius, style: .continuous)
        return ZStack(alignment: .top) {
            Color.white
            if let image = model.thumbnail {
                Image(nsImage: image).resizable().interpolation(.high)
                    .frame(width: natural.width * k, height: natural.height * k).offset(y: -pan)
            } else {
                Image(systemName: model.record?.kind == .screenshot ? "photo" : "film").font(.system(size: 34)).foregroundStyle(.gray).frame(maxHeight: .infinity)
            }
        }
        .frame(width: size.width, height: size.height, alignment: .top)
        .clipShape(shape)
        .overlay(alignment: isVideo ? .topTrailing : .bottomTrailing) { CardNote(text: sizeText).padding(9) }
        .overlay(alignment: .bottomLeading) { said.padding(9) }
        .background { CardShadow() }
        .background { if let before { earlier(before.picture, size) } }
        .overlay { CardDrag(model: model) }
        .opacity(model.isLanded ? 1 : 0)
        .task(id: model.record?.id) { await look(down: natural.height * k - size.height) }
        .accessibilityElement(children: .ignore).accessibilityLabel(spoken)
    }

    /// The picture of the same area before this one.
    private var before: Again.Shot? { model.record.flatMap { Again.shot(before: $0.id) } }

    /// It peeks out behind the new one, a little turned.
    private func earlier(_ picture: NSImage, _ size: CGSize) -> some View {
        let isOut = model.isShown && model.isLanded, shape = RoundedRectangle(cornerRadius: Self.radius, style: .continuous)
        return Image(nsImage: picture).resizable().interpolation(.high).aspectRatio(contentMode: .fill)
            .frame(width: size.width, height: size.height, alignment: .top).clipShape(shape)
            .overlay { shape.inset(by: -1.5).stroke(.white, lineWidth: 3) }
            .shadow(color: .black.opacity(0.3), radius: 12, y: 8)
            .rotationEffect(.degrees(isOut ? -3.5 : 0)).offset(x: isOut ? -13 : 0, y: isOut ? 9 : 0).opacity(isOut ? 1 : 0)
            .animation(Theme.spring(0.46, damping: 0.68)?.delay(isOut ? 0.12 : 0), value: isOut)
    }

    private var isVideo: Bool { model.record?.kind != .screenshot }

    /// A picture longer than the card goes past once, down and back up.
    private func look(down far: CGFloat) async {
        pan = 0
        guard model.record?.isLong == true, far > 0, !Theme.isCalm else { return }
        try? await Task.sleep(for: .seconds(1.2))
        for to in [far, 0] {
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 1.7)) { pan = to }
            try? await Task.sleep(for: .seconds(1.7))
        }
    }

    private var sizeText: String {
        guard let r = model.record else { return "" }
        if r.kind != .screenshot { return r.duration.map(CaptureNaming.duration) ?? r.kind.badge }
        let type = (r.fileName as NSString).pathExtension.uppercased()
        return "\(r.isLong ? "Full page  " : "")\(r.pixelWidth) × \(r.pixelHeight) \(type == "JPEG" ? "JPG" : type)"
    }

    @ViewBuilder private var said: some View {
        if case .trimmedLink(_, let detail) = model.phase { CardNote(text: detail) } else { CopiedTag() }
    }

    private var spoken: String {
        switch model.phase {
        case .saved(let title, let detail), .trimmedLink(let title, let detail): return "\(title). \(detail)"
        default: return model.record.map { "\($0.kind.title), \(sizeText)" } ?? ""
        }
    }

    // MARK: buttons

    private var others: some View {
        HStack(spacing: 0) {
            if let r = model.record {
                switch r.kind {
                case .screenshot: button("pencil", "Draw") { model.actions.edit(r) }
                case .screencast: button("scissors", "Trim") { model.actions.edit(r) }
                case .gif: button("folder", "Show in Finder", closes: false) { model.actions.reveal(r) }
                }
                button("pin", "Pin on screen") { model.actions.pin(r, model.pictureRect) }
                button("trash", "Delete") { model.actions.delete(r) }
            }
        }
        .padding(.horizontal, 3).frame(height: Self.bar).hudGlass(radius: Self.bar / 2)
    }

    /// Everything but a look in Finder is the end of the card. The action first: it may still need its place.
    private func button(_ symbol: String, _ tip: String, closes: Bool = true, _ action: @escaping () -> Void) -> some View {
        GlassButton(symbol: symbol, tip: tip) {
            action()
            if closes { model.hide() }
        }
    }
}

/// Copy link; while it uploads the button is the progress, then it says the link is on the clipboard.
private struct LinkButton: View {
    @ObservedObject var model: Toast
    @State private var hover = false

    var body: some View {
        Button(action: press) {
            HStack(spacing: 7) {
                if let symbol { Image(systemName: symbol).font(.system(size: 13, weight: .semibold)) }
                Text(title).font(.rounded(14.5)).lineLimit(1).contentTransition(.numericText())
            }
            .foregroundStyle(isDone ? Color(red: 0x0C / 255.0, green: 0x5A / 255.0, blue: 0x2A / 255.0) : .white)
            .frame(maxWidth: .infinity).frame(height: CardView.bar)
            .background { fill }
            .clipShape(Capsule())
            .overlay(Capsule().strokeBorder(LinearGradient(colors: [.white.opacity(0.6), .white.opacity(0.12)], startPoint: .top, endPoint: .bottom), lineWidth: 0.75))
            .shadow(color: isDone ? Color(red: 0.07, green: 0.45, blue: 0.22).opacity(0.24) : Theme.accentColor.opacity(0.32), radius: 12, y: 7)
            .contentShape(Capsule())
        }
        .buttonStyle(PressStyle())
        .onHover { hover = $0 }
        .tip(help).accessibilityLabel(title)
        .animation(Theme.spring(0.3, damping: 0.8), value: model.phase)
    }

    private var isDone: Bool { if case .link = model.phase { return true } else { return false } }

    @ViewBuilder private var fill: some View {
        switch model.phase {
        case .link:
            LinearGradient(colors: [Color(red: 0xDD / 255.0, green: 0xF6 / 255.0, blue: 0xE5 / 255.0), Color(red: 0xBF / 255.0, green: 0xEA / 255.0, blue: 0xCB / 255.0)],
                           startPoint: .top, endPoint: .bottom)
        case .uploading(_, let p):
            Theme.accentTrack.overlay(alignment: .leading) {
                GeometryReader { g in Rectangle().fill(Theme.goFill).frame(width: g.size.width * p) }
            }
        case .trimmedLink:
            Color(red: 0.2, green: 0.24, blue: 0.29)
        default:
            Rectangle().fill(Theme.goFill).brightness(hover ? 0.04 : 0)
        }
    }

    private var symbol: String? {
        switch model.phase {
        case .uploading: return nil
        case .link: return "checkmark"
        default: return "link"
        }
    }

    private var title: String {
        switch model.phase {
        case .uploading(_, let p): return "Uploading \(Int((p * 100).rounded()))%"
        case .link: return "Link copied"
        case .trimmedLink: return "Delete link"
        default: return "Copy link"
        }
    }

    private var help: String {
        switch model.phase {
        case .uploading(_, let p): return model.record.map { CaptureNaming.uploadProgress(p, bytes: $0.bytes) } ?? ""
        case .link(let link): return "\(link)\nClick to copy it again"
        case .trimmedLink: return "The link shows the old video until you delete it"
        default: return "Upload it and copy a link that works for a week"
        }
    }

    private func press() {
        guard let r = model.record else { return }
        switch model.phase {
        case .uploading: break
        case .link(let link): Clipboard.copyText(link)
        case .trimmedLink: model.actions.deleteLink(r)
        default: model.actions.link(r)
        }
    }
}

/// The whole width of the card: what changed, in one picture.
private struct PairButton: View {
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: "rectangle.grid.1x2").font(.system(size: 14, weight: .medium))
                Text("Before and after").font(.system(size: 14, weight: .semibold))
            }
            .frame(maxWidth: .infinity).frame(height: CardView.bar)
            .background(Capsule().fill(.white.opacity(hover ? 0.12 : 0)))
            .hudGlass(radius: CardView.bar / 2).contentShape(Capsule())
        }
        .buttonStyle(PressStyle()).onHover { hover = $0 }
        .tip("Both pictures of this area in one, as a new screenshot")
    }
}

/// The buttons under the picture drop out from behind it.
private struct DropIn: ViewModifier {
    let isOpen: Bool
    let x: CGFloat
    let delay: Double

    func body(content: Content) -> some View {
        let isOut = isOpen || Theme.isCalm
        content.scaleEffect(isOut ? 1 : 0.7).offset(x: isOut ? 0 : x, y: isOut ? 0 : -22).opacity(isOut ? 1 : 0)
            .animation(Theme.spring(0.42, damping: 0.7)?.delay(isOpen ? delay : 0), value: isOpen)
    }
}

/// Only words: what went wrong, what is going on, or that Capio is new.
private struct NoticeView: View {
    @ObservedObject var model: Toast

    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            HStack(alignment: .top, spacing: 11) {
                mark.frame(width: 30, height: 30)
                VStack(alignment: .leading, spacing: 3) {
                    Text(text.title).font(.system(size: 14, weight: .semibold))
                    Text(text.detail).font(.system(size: 12.5)).foregroundStyle(HUD.mute)
                }
                .fixedSize(horizontal: false, vertical: true).frame(minHeight: 30)
            }
            if case .updated(let version) = model.phase {
                GoButton(title: "What's new", height: 34, isWide: true) {
                    model.hide()
                    if let url = URL(string: "https://github.com/Solutionmax/capio/releases/tag/v\(version)") { NSWorkspace.shared.open(url) }
                }
            }
        }
        .padding(EdgeInsets(top: 13, leading: 14, bottom: 14, trailing: 18))
        .frame(width: 330, alignment: .leading)
        .hudGlass(radius: 22)
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder private var mark: some View {
        switch model.phase {
        case .error: Image(systemName: "exclamationmark.triangle.fill").font(.system(size: 21)).foregroundStyle(HUD.ink)
        case .working: ProgressView().controlSize(.small)
        default: Image(nsImage: Theme.appIcon).resizable()
        }
    }

    private var text: (title: String, detail: String) {
        switch model.phase {
        case .info(let t, let d), .working(let t, let d), .error(let t, let d), .saved(let t, let d), .trimmedLink(let t, let d): return (t, d)
        case .updated(let version): return ("Capio is updated to \(version)", "Your captures and settings are where you left them.")
        case .uploading, .link: return ("", "")
        }
    }
}
