import AppKit
import CapioCore
import SwiftUI

/// The sheet with the list, on its way from the middle of the screen and back.
struct ClipPane: View {
    @ObservedObject var model: ClipPanelModel
    let from: CGRect
    let to: CGRect

    static let closing = GrowingPane<ClipSheet>.closing

    var body: some View {
        GrowingPane(from: from, to: to, isOpen: model.isOpen) { ClipSheet(model: model) }
    }
}

/// Search on top, what was copied on the left, the picked one large on the right.
struct ClipSheet: View {
    @ObservedObject var model: ClipPanelModel

    var body: some View {
        VStack(spacing: 0) {
            PaneField(prompt: "Search what you copied", text: $model.query, size: 18, height: 50).padding(EdgeInsets(top: 16, leading: 16, bottom: 12, trailing: 16))
            HStack(alignment: .top, spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    PaneTabs(ids: ClipFilter.allCases, picked: model.filter, height: 34, pick: { model.filter = $0 }) { f in
                        Text(f.title).font(.system(size: 13.5, weight: .semibold)).fixedSize()
                    }
                    .padding(.leading, 6)
                    ClipList(model: model)
                }
                .frame(width: 362)
                ClipPreview(model: model).padding(.bottom, 16)
            }
            .padding(.leading, 10).padding(.trailing, 16)
            ClipFooter(model: model).padding(EdgeInsets(top: 0, leading: 18, bottom: 12, trailing: 16))
        }
    }
}

private struct ClipList: View {
    @ObservedObject var model: ClipPanelModel
    static let pitch: CGFloat = 58, high: CGFloat = 56

    var body: some View {
        if model.shown.isEmpty {
            Text(model.emptyText).font(.system(size: 14)).foregroundStyle(PaneTint.mute).multilineTextAlignment(.center)
                .frame(maxWidth: .infinity, maxHeight: .infinity).padding(.horizontal, 20)
        } else {
            ScrollViewReader { reader in
                ScrollView(showsIndicators: false) {
                    ZStack(alignment: .topLeading) {
                        RoundedRectangle(cornerRadius: 18, style: .continuous).fill(PaneTint.card)
                            .shadow(color: .black.opacity(0.12), radius: 8, y: 4)
                            .frame(height: Self.high).offset(y: CGFloat(model.selection) * Self.pitch)
                            .animation(Theme.spring(0.26), value: model.selection)
                        LazyVStack(spacing: Self.pitch - Self.high) {
                            ForEach(Array(model.shown.enumerated()), id: \.element.id) { i, row in
                                ClipRow(row: row, index: i, isPicked: i == model.selection, model: model).frame(height: Self.high).id(row.id)
                            }
                        }
                    }
                    .padding(.horizontal, 6).padding(.vertical, 6)
                }
                .mask {
                    VStack(spacing: 0) {
                        LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: 6)
                        Color.black
                        LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: 14)
                    }
                }
                .onChange(of: model.selection) { _, _ in
                    guard let id = model.picked?.id else { return }
                    withAnimation(Theme.spring(0.26, damping: 0.95)) { reader.scrollTo(id) }
                }
            }
        }
    }
}

private struct ClipRow: View {
    let row: ClipPanelModel.Row
    let index: Int
    let isPicked: Bool
    let model: ClipPanelModel
    @State private var isIn = Theme.isCalm

    var body: some View {
        HStack(spacing: 12) {
            ClipTile(row: row, picture: model.picture)
            VStack(alignment: .leading, spacing: 2) {
                Text(row.title).font(row.look == .code ? .system(size: 13.5, weight: .semibold, design: .monospaced) : .system(size: 14.5, weight: .semibold))
                Text(row.place).font(.system(size: 12.5)).foregroundStyle(PaneTint.mute)
            }
            .lineLimit(1).truncationMode(.tail)
            Spacer(minLength: 0)
            if row.item.pinned { Image(systemName: "pin.fill").font(.system(size: 11)).foregroundStyle(PaneTint.mute).accessibilityLabel("Pinned") }
            mark
        }
        .padding(.leading, 10).padding(.trailing, 12).frame(maxHeight: .infinity)
        .contentShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .onContinuousHover { if case .active = $0 { model.point(at: index) } }
        .onTapGesture { model.onPick(row.item, false) }
        .contextMenu {
            Button(model.pastes ? "Paste" : "Copy") { model.onPick(row.item, false) }
            Button(model.pastes ? "Paste as Plain Text" : "Copy as Plain Text") { model.onPick(row.item, true) }.disabled(row.item.kind == .image)
            Divider()
            Button(row.item.pinned ? "Unpin" : "Pin") { model.onPin(row.item) }
            Button("Delete", role: .destructive) { model.onDelete(row.item) }
        }
        .offset(y: isIn ? 0 : 26).opacity(isIn ? 1 : 0)
        .onAppear {
            // Only the first ones come in, the rest is there when you scroll to it.
            withAnimation(index < 9 ? Theme.spring(0.4, damping: 0.74)?.delay(0.09 + Double(index) * 0.026) : nil) { isIn = true }
        }
        .accessibilityElement(children: .combine).accessibilityAddTraits(isPicked ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { model.onPick(row.item, false) }
    }

    /// The key that takes the row.
    @ViewBuilder private var mark: some View {
        let digit = model.digit(index)
        if digit != nil || isPicked {
            Text(digit.map(String.init) ?? "⏎").font(.rounded(13, isPicked ? .bold : .medium))
                .foregroundStyle(isPicked ? AnyShapeStyle(.white) : AnyShapeStyle(PaneTint.mute))
                .frame(width: 24, height: 24)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(isPicked ? Theme.accentColor : .clear))
        }
    }
}

/// What it is at a glance: the colour, the picture, or the sign for its kind. Never the logo of an app: a text from a web
/// page is not about the browser.
private struct ClipTile: View {
    let row: ClipPanelModel.Row
    let picture: (ClipItem) -> NSImage?

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 11, style: .continuous)
        Group {
            switch row.look {
            case .color(let c): shape.fill(Color(cgColor: c.cgColor)).overlay(shape.strokeBorder(.black.opacity(0.1), lineWidth: 0.5))
            case .image:
                if let image = picture(row.item) {
                    Image(nsImage: image).resizable().scaledToFill().frame(width: 38, height: 38).background(.white).clipShape(shape)
                        .overlay(shape.strokeBorder(.black.opacity(0.1), lineWidth: 0.5))
                } else {
                    ClipSign(look: .image).clipShape(shape)
                }
            case .link, .text, .code: ClipSign(look: row.look).clipShape(shape)
            }
        }
        .frame(width: 38, height: 38)
    }
}

/// The sign for a kind of copy: text, code, a link or a picture, each with a colour of its own.
struct ClipSign: View {
    let look: ClipLook
    var size: CGFloat = 17

    var body: some View {
        LinearGradient(colors: colours.map { Color(nsColor: Theme.ns(RGBA(hex: $0))) }, startPoint: .top, endPoint: .bottom)
            .overlay(Image(systemName: symbol).font(.system(size: size, weight: .semibold)).foregroundStyle(.white))
    }

    private var symbol: String {
        switch look {
        case .text: return "text.alignleft"
        case .code: return "chevron.left.forwardslash.chevron.right"
        case .link: return "link"
        case .image: return "photo"
        case .color: return "paintpalette"
        }
    }

    private var colours: [UInt32] {
        switch look {
        case .text: return [0x8896A3, 0x55636F]
        case .code: return [0x46535F, 0x1F2A33]
        case .link: return [0x5FA8B8, 0x1C5F70]
        case .image, .color: return [0xF0876A, 0xCF5239]
        }
    }
}

private struct ClipFooter: View {
    @ObservedObject var model: ClipPanelModel

    var body: some View {
        HStack(spacing: 8) {
            Text(ClipRules.footer(count: model.items.count, days: model.days)).font(.system(size: 13)).foregroundStyle(PaneTint.mute).lineLimit(1)
            Spacer(minLength: 8)
            Group {
                let item = model.picked?.item
                GlassButton(symbol: item?.pinned == true ? "pin.slash" : "pin", tip: item?.pinned == true ? "Unpin  ⌘P" : "Keep, pinned on top  ⌘P") { item.map(model.onPin) }
                GlassButton(symbol: "trash", tip: "Delete  ⌘⌫") { item.map(model.onDelete) }
                Button { if let item { model.onPick(item, true) } } label: {
                    HStack(spacing: 8) {
                        Text(model.pastes ? "Paste as plain text" : "Copy as plain text").font(.system(size: 14, weight: .semibold))
                        Text("⇧⏎").font(.system(size: 13, weight: .medium)).foregroundStyle(PaneTint.mute)
                    }
                    .fixedSize().padding(.horizontal, 12).frame(height: 40)
                }
                .buttonStyle(PaneStyle()).disabled(item?.kind == .image).opacity(item?.kind == .image ? 0.4 : 1)
                .tip("Without fonts and colours")
                GoButton(title: model.pastes ? "Paste" : "Copy", key: "⏎") { if let item { model.onPick(item, false) } }
                    .tip(model.pastes ? "Paste where you were" : "Put it on the clipboard")
            }
            .disabled(model.picked == nil).opacity(model.picked == nil ? 0.4 : 1)
        }
        .frame(height: 40)
    }
}
