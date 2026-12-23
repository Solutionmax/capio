import AppKit
import CapioCore
import SwiftUI

struct TextCardView: View {
    @ObservedObject var model: TextCard
    @State private var hover = false

    static let inset = NSEdgeInsets(top: 15, left: 17, bottom: 46, right: 17), codeSide: CGFloat = 54
    private static let least: CGFloat = 112, most: CGFloat = 190
    static let ink = NSColor(srgbRed: 0x14 / 255.0, green: 0x18 / 255.0, blue: 0x1D / 255.0, alpha: 1)

    /// The words as they are on the card. Every line is as high, so the ones that fly in know where they go.
    static let line: CGFloat = 22
    static let attributes: [NSAttributedString.Key: Any] = {
        let p = NSMutableParagraphStyle()
        p.minimumLineHeight = line
        p.maximumLineHeight = line
        return [.font: NSFont.systemFont(ofSize: 15, weight: .medium), .foregroundColor: ink, .paragraphStyle: p, .baselineOffset: 2]
    }()

    static func wide(_ grabbed: GrabbedText) -> CGFloat { CardView.width - inset.left - inset.right - (grabbed.code != nil && !grabbed.lines.isEmpty ? codeSide + 6 : 0) }

    @MainActor static func textHeight(of model: TextCard) -> CGFloat {
        let text = NSAttributedString(string: model.text.isEmpty ? " " : model.text, attributes: attributes)
        let box = text.boundingRect(with: CGSize(width: wide(model.grabbed), height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin, .usesFontLeading])
        return min(ceil(box.height / line) * line, most)
    }

    @MainActor static func height(of model: TextCard) -> CGFloat {
        model.grabbed.isLink ? 72 + inset.top + inset.bottom : max(textHeight(of: model) + inset.top + inset.bottom, least)
    }

    var body: some View {
        VStack(spacing: 11) {
            card
            buttons
        }
        .frame(width: CardView.width)
        .overlay(alignment: .topLeading) { CloseButton(isShown: hover) { model.hide() } }
        .scaleEffect(model.isShown || Theme.isCalm ? 1 : 0.72, anchor: UnitPoint(x: 0.6, y: -0.08))
        .opacity(model.isShown ? 1 : 0)
        .contentShape(Rectangle().inset(by: -10))
        .onHover { hover = $0; model.isOver = $0 }
        .padding(ToastView.inset)
        .environment(\.colorScheme, .dark)
    }

    // MARK: card

    private var card: some View {
        let shape = RoundedRectangle(cornerRadius: CardView.radius, style: .continuous), h = Self.height(of: model)
        return ZStack(alignment: .topLeading) {
            shape.fill(.white)
            Group { if model.grabbed.isLink { link } else { words } }
                .padding(EdgeInsets(top: Self.inset.top, leading: Self.inset.left, bottom: 0, trailing: Self.inset.right))
        }
        .frame(width: CardView.width, height: h, alignment: .topLeading)
        .clipShape(shape)
        .overlay(alignment: .bottomLeading) { CopiedTag().padding(9).opacity(model.isTyping ? 0 : 1) }
        .overlay(alignment: .bottomTrailing) { CardNote(text: count).padding(9) }
        .background { CardShadow() }
        .animation(Theme.spring(0.34, damping: 0.8), value: h)
    }

    private var count: String { model.grabbed.lines.isEmpty && model.grabbed.code != nil ? (model.grabbed.code?.isSquare == true ? "QR code" : "Barcode") : ReadText.count(model.text) }

    private var words: some View {
        HStack(alignment: .top, spacing: 6) {
            WordsField(text: model.text, begin: model.beginTyping, typed: model.typed, end: model.endTyping)
                .frame(width: Self.wide(model.grabbed) + 12, height: Self.textHeight(of: model) + 8)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color(red: 0xEE / 255.0, green: 0xEE / 255.0, blue: 0xFD / 255.0)).opacity(model.isTyping ? 1 : 0))
                .animation(.easeOut(duration: 0.12), value: model.isTyping)
                .padding(.horizontal, -6).padding(.vertical, -4)
                .mask(alignment: .top) { Rectangle().frame(height: (Self.textHeight(of: model) + 8) * model.arrived).padding(.horizontal, -8).padding(.top, -6) }
                .tip("Click to change the words. They are copied again when you are done")
            if model.grabbed.code != nil, !model.grabbed.lines.isEmpty { code(Self.codeSide) }
        }
    }

    private var link: some View {
        HStack(alignment: .top, spacing: 13) {
            code(72)
            VStack(alignment: .leading, spacing: 4) {
                Text(model.grabbed.code?.shown ?? "").font(.system(size: 15, weight: .semibold)).foregroundStyle(Color(nsColor: Self.ink)).lineLimit(3)
                    .truncationMode(.tail)
                Text(model.grabbed.code?.isSquare == true ? "Link in the QR code" : "Link in the barcode").font(.system(size: 12.5)).foregroundStyle(Color(red: 0x5B / 255.0, green: 0x64 / 255.0, blue: 0x6A / 255.0))
            }
            .padding(.top, 2).tip(model.grabbed.code?.text ?? "")
            Spacer(minLength: 0)
        }
    }

    @ViewBuilder private func code(_ side: CGFloat) -> some View {
        if let picture = model.grabbed.picture {
            Image(decorative: picture, scale: 1).resizable().interpolation(.high).aspectRatio(contentMode: .fit).frame(width: side, height: side)
                .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                .opacity(model.arrived >= 1 ? 1 : 0)
        }
    }

    // MARK: buttons

    private var buttons: some View {
        HStack(spacing: 7) {
            if model.grabbed.code?.link != nil {
                GoButton(title: "Open link", symbol: "globe", height: CardView.bar, isWide: true) { model.open() }.tip(model.grabbed.code?.text ?? "")
            }
            if !model.grabbed.lines.isEmpty { shape(isSmall: model.grabbed.code?.link != nil) }
            if model.grabbed.lines.isEmpty, model.grabbed.code?.link == nil { Spacer(minLength: 0) }
            GlassButton(symbol: "trash", tip: "Delete, also from the clipboard", size: CardView.bar) { model.delete() }.hudGlass(radius: CardView.bar / 2)
        }
    }

    /// With its lines, or as one.
    private func shape(isSmall: Bool) -> some View {
        PickRow(ids: [true, false], picked: model.keepsLines, patch: AnyShapeStyle(.white.opacity(0.24))) { lines in
            Button { model.keep(lines: lines) } label: {
                HStack(spacing: 7) {
                    Image(systemName: lines ? "text.alignleft" : "minus").font(.system(size: 14, weight: .medium))
                    if !isSmall { Text(lines ? "Lines" : "One line").font(.system(size: 14, weight: .semibold)).lineLimit(1).fixedSize() }
                }
                .padding(.horizontal, isSmall ? 0 : 11).frame(minWidth: HUD.button, maxWidth: isSmall ? nil : .infinity).frame(height: HUD.button)
            }
            .buttonStyle(GlassStyle(isOn: lines == model.keepsLines))
            .tip(lines ? "Keep the lines" : "Everything as one line").accessibilityLabel(lines ? "Lines" : "One line")
            .accessibilityAddTraits(lines == model.keepsLines ? .isSelected : [])
        }
        .padding(.horizontal, 3).frame(maxWidth: isSmall ? nil : .infinity).frame(height: CardView.bar).hudGlass(radius: CardView.bar / 2)
    }
}

/// The words themselves. A text view of AppKit: it knows when it gets and loses the keyboard, and every line has the same height.
private struct WordsField: NSViewRepresentable {
    let text: String
    let begin: () -> Void
    let typed: (String) -> Void
    let end: () -> Void

    func makeNSView(context: Context) -> NSScrollView {
        let v = WordsTextView(), scroll = NSScrollView()
        v.isRichText = false
        v.allowsUndo = true
        v.drawsBackground = false
        v.appearance = NSAppearance(named: .aqua)
        v.insertionPointColor = Theme.accent
        v.textContainerInset = NSSize(width: 6, height: 4)
        v.textContainer?.lineFragmentPadding = 0
        v.isVerticallyResizable = true
        v.autoresizingMask = .width
        v.typingAttributes = TextCardView.attributes
        // What was on the screen, not what macOS makes of it.
        v.isAutomaticQuoteSubstitutionEnabled = false
        v.isAutomaticDashSubstitutionEnabled = false
        v.isAutomaticSpellingCorrectionEnabled = false
        v.isAutomaticTextReplacementEnabled = false
        v.isContinuousSpellCheckingEnabled = false
        v.setAccessibilityLabel("Copied text")
        v.delegate = context.coordinator
        scroll.documentView = v
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.scrollerStyle = .overlay
        scroll.appearance = NSAppearance(named: .aqua)
        updateNSView(scroll, context: context)
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.typed = typed
        guard let v = scroll.documentView as? WordsTextView else { return }
        v.begin = begin
        v.end = end
        if v.string != text { v.textStorage?.setAttributedString(NSAttributedString(string: text, attributes: TextCardView.attributes)) }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    final class Coordinator: NSObject, NSTextViewDelegate {
        var typed: (String) -> Void = { _ in }
        func textDidChange(_ n: Notification) { if let v = n.object as? NSTextView { typed(v.string) } }
    }
}

final class WordsTextView: NSTextView {
    var begin: () -> Void = {}
    var end: () -> Void = {}

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        begin()
        super.mouseDown(with: event)
    }

    override func cancelOperation(_ sender: Any?) { end() }

    override func keyDown(with event: NSEvent) {
        // ⌘Return, like everywhere else.
        if event.keyCode == 36, event.modifierFlags.contains(.command) { end() } else { super.keyDown(with: event) }
    }
}
