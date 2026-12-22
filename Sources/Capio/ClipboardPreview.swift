import AppKit
import CapioCore
import SwiftUI

/// The picked thing, large: text as text, code with its colours, a colour with its codes, a link, a picture. Under it where it came from.
struct ClipPreview: View {
    @ObservedObject var model: ClipPanelModel

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 24, style: .continuous)
        VStack(spacing: 0) {
            if let row = model.picked {
                content(row).frame(maxWidth: .infinity, maxHeight: .infinity).id(row.id)
                    .transition(.asymmetric(insertion: .opacity.combined(with: .offset(y: 8)), removal: .identity))
                Rectangle().fill(PaneTint.line).frame(height: 0.5)
                HStack(spacing: 9) {
                    ClipSign(look: row.look, size: 11).frame(width: 22, height: 22).clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    Text(row.item.app.isEmpty ? "Unknown app" : row.item.app).font(.system(size: 14, weight: .semibold)).lineLimit(1)
                    Spacer(minLength: 8)
                    Text(fact(row)).font(.system(size: 13)).monospacedDigit().foregroundStyle(PaneTint.mute).lineLimit(1).fixedSize()
                }
                .padding(.horizontal, 17).frame(height: 57)
            } else {
                Color.clear
            }
        }
        .background(shape.fill(PaneTint.card)).clipShape(shape)
        .overlay(shape.strokeBorder(PaneTint.line, lineWidth: 0.5))
        .animation(Theme.spring(0.28), value: model.picked?.id)
    }

    @ViewBuilder private func content(_ row: ClipPanelModel.Row) -> some View {
        switch row.look {
        case .image: ClipPicture(item: row.item, small: model.picture(row.item), load: model.preview)
        case .color(let c): ClipColour(color: c)
        case .link: ClipLink(address: row.item.text.trimmingCharacters(in: .whitespacesAndNewlines))
        case .text, .code: ClipText(text: model.text(row.item), isCode: row.look == .code)
        }
    }

    private func fact(_ row: ClipPanelModel.Row) -> String {
        switch row.look {
        case .image: return "\(row.item.pixelWidth) × \(row.item.pixelHeight)"
        case .color(let c): return ClipRules.codes(of: c).rgb
        default:
            let n = model.text(row.item).count
            return n == 1 ? "1 character" : "\(n.formatted(.number.locale(Locale(identifier: "en_GB")))) characters"
        }
    }
}

private struct ClipText: View {
    let text: String
    let isCode: Bool
    /// A preview, not an editor: of a very long text the start is enough.
    private static let most = 6_000

    var body: some View {
        GeometryReader { room in
            ScrollView {
                Group {
                    if isCode {
                        Text(coloured).font(.system(size: 13.5, design: .monospaced)).lineSpacing(6)
                    } else {
                        Text(shown).font(.system(size: 19)).lineSpacing(5)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading).padding(20)
                // A short one in the middle, a long one from the top.
                .frame(minHeight: room.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
    }

    private var shown: String {
        let t = text.trimmingCharacters(in: .newlines)
        return t.count > Self.most ? t.prefix(Self.most) + "…" : t
    }

    private var coloured: AttributedString {
        let code = shown
        var out = AttributedString(code)
        for span in ClipRules.spans(in: code) {
            guard let from = AttributedString.Index(span.range.lowerBound, within: out), let to = AttributedString.Index(span.range.upperBound, within: out) else { continue }
            out[from..<to].foregroundColor = span.kind == .comment ? PaneTint.mute : span.kind == .string ? PaneTint.ok : Self.number
        }
        return out
    }

    private static let number = Color(nsColor: NSColor(name: nil) {
        $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? Theme.ns(RGBA(hex: 0xFFB27A)) : Theme.ns(RGBA(hex: 0xC2410C))
    })
}

private struct ClipColour: View {
    let color: RGBA

    var body: some View {
        let codes = ClipRules.codes(of: color)
        // Dark letters on a light colour.
        let ink = color.r * 0.3 + color.g * 0.59 + color.b * 0.11 > 0.59 ? Color(red: 0.08, green: 0.09, blue: 0.11) : .white
        VStack(alignment: .leading, spacing: 5) {
            Text(color.hexText).font(.rounded(34, .bold))
            Text("\(codes.rgb)\n\(codes.hsl)").font(.rounded(15, .medium)).opacity(0.85).lineSpacing(3)
        }
        .foregroundStyle(ink).padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
        .background(Color(cgColor: color.cgColor))
    }
}

private struct ClipLink: View {
    let address: String

    var body: some View {
        // Nothing is fetched for it: an address you copied stays between you and this Mac.
        VStack(alignment: .leading, spacing: 0) {
            ClipSign(look: .link, size: 54).frame(height: 176)
            VStack(alignment: .leading, spacing: 4) {
                Text(URL(string: address)?.host?.replacingOccurrences(of: "^www\\.", with: "", options: .regularExpression) ?? address)
                    .font(.system(size: 17, weight: .bold)).lineLimit(1)
                Text(address).font(.system(size: 13.5)).foregroundStyle(PaneTint.mute).lineLimit(3).truncationMode(.middle)
            }
            .padding(16)
        }
        .background(Color(nsColor: .textBackgroundColor))
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .shadow(color: .black.opacity(0.16), radius: 14, y: 8)
        .padding(18)
    }
}

private struct ClipPicture: View {
    let item: ClipItem
    let small: NSImage?
    let load: (ClipItem) async -> NSImage?
    @State private var large: NSImage?

    var body: some View {
        Group {
            if let image = large ?? small {
                Image(nsImage: image).resizable().interpolation(.high)
                    .aspectRatio(CGFloat(max(item.pixelWidth, 1)) / CGFloat(max(item.pixelHeight, 1)), contentMode: .fit)
                    .background(.white).clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .shadow(color: .black.opacity(0.24), radius: 18, y: 10)
                    .frame(maxWidth: CGFloat(item.pixelWidth))
            } else {
                Text("The picture is no longer there").font(.system(size: 14)).foregroundStyle(PaneTint.mute)
            }
        }
        .padding(18)
        .task(id: item.id) { large = await load(item) }
    }
}
