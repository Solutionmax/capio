import AppKit
import CapioCore
import SwiftUI

/// The sheet, on its way from the icon and back.
struct ShelfPane: View {
    @ObservedObject var model: ShelfModel
    let from: CGRect
    let to: CGRect

    static let closing = GrowingPane<ShelfSheet>.closing

    var body: some View {
        GrowingPane(from: from, to: to, isOpen: model.isOpen) { ShelfSheet(model: model) }
    }
}

struct ShelfSheet: View {
    @ObservedObject var model: ShelfModel

    var body: some View {
        ZStack(alignment: .topLeading) {
            ShelfTrack(model: model).padding(.top, 66)
            if model.plan.cards.isEmpty {
                Text(model.emptyText).font(.system(size: 15)).foregroundStyle(PaneTint.mute)
                    .frame(maxWidth: .infinity).padding(.top, 178).transition(.opacity)
            }
            ShelfHeader(model: model).padding(EdgeInsets(top: 13, leading: 16, bottom: 0, trailing: 14))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

private struct ShelfHeader: View {
    @ObservedObject var model: ShelfModel

    var body: some View {
        HStack(spacing: 12) {
            PaneTabs(ids: ShelfModel.kinds, picked: model.kind, pick: { model.show(kind: $0) }) { kind in
                HStack(spacing: 7) {
                    Text(Self.name(kind)).font(.system(size: 14, weight: .semibold))
                    Text("\(model.counts[kind] ?? 0)").font(.rounded(12.5, .medium)).foregroundStyle(PaneTint.mute)
                }
                .fixedSize()
            }
            HStack(spacing: 4) {
                PaneField(prompt: "Search text in captures", text: $model.query)
                ShelfOptions(model: model)
            }
            .frame(minWidth: 190, maxWidth: 306)
            Spacer(minLength: 0)
            if let note = model.note { ShelfNote(note: note, undo: model.undo).id(note.id) }
            UpdateChip(action: model.actions.update)
            GoButton(title: "Screenshot", symbol: "camera") { model.actions.start(.area) }
                .tip(Self.tip("Select an area", .area))
            HStack(spacing: 6) {
                GlassButton(symbol: "arrow.clockwise", tip: Self.tip("Same area again", .again)) { model.actions.start(.again) }
                GlassButton(symbol: "text.viewfinder", tip: Self.tip("Text or QR code", .text)) { model.actions.start(.text) }
                GlassButton(symbol: "doc.text", tip: Self.tip("Full page", .fullPage)) { model.actions.start(.fullPage) }
                GlassButton(symbol: "video", tip: Self.tip("Record video", .screencast)) { model.actions.start(.screencast) }
                GlassButton(symbol: "photo.stack", tip: Self.tip("Record GIF", .gif)) { model.actions.start(.gif) }
                GlassButton(symbol: "list.number", tip: Self.tip("Step guide", .guide)) { model.actions.start(.guide) }
                GlassButton(symbol: "slider.horizontal.3", tip: "Settings") { model.actions.settings() }
            }
        }
        .frame(height: 42)
    }

    static func name(_ kind: CaptureKind?) -> String {
        switch kind {
        case nil: return "All"
        case .screenshot: return "Images"
        case .screencast: return "Videos"
        case .gif: return "GIFs"
        }
    }

    private static func tip(_ text: String, _ action: ShortcutAction) -> String {
        [text, Prefs.shortcuts[action]?.display].compactMap { $0 }.joined(separator: "  ")
    }
}

/// Order, only what is public, and the folder with what it holds.
private struct ShelfOptions: View {
    @ObservedObject var model: ShelfModel

    private var isOn: Bool { model.publicOnly || model.order != .date }

    var body: some View {
        Menu {
            Picker("Order", selection: Binding(get: { model.order }, set: { model.show(order: $0) })) {
                Text("Newest First").tag(ShelfPlan.Order.date)
                Text("Largest First").tag(ShelfPlan.Order.size)
            }
            .pickerStyle(.inline).labelsHidden()
            Toggle("Only with a Public Link", isOn: Binding(get: { model.publicOnly }, set: { model.show(publicOnly: $0) }))
            Divider()
            Button("Open Capio Folder (\(CaptureNaming.size(model.totalBytes)))") { model.actions.openFolder() }
        } label: {
            Image(systemName: "line.3.horizontal.decrease").font(.system(size: 14, weight: .medium))
                .foregroundStyle(isOn ? Theme.accentColor : Color.primary)
        }
        .menuStyle(.button).buttonStyle(.plain).menuIndicator(.hidden)
        .frame(width: 38, height: 38).contentShape(Circle())
        .tip("Order and links").accessibilityLabel("Order and links")
    }
}

/// What just happened, next to the search; with Undo after a delete.
private struct ShelfNote: View {
    let note: ShelfModel.Note
    let undo: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Text(note.text).font(.system(size: 14, weight: .medium)).lineLimit(1)
            if note.canUndo {
                Button("Undo", action: undo).buttonStyle(.plain).font(.system(size: 14, weight: .semibold)).underline()
                    .contentShape(Rectangle()).accessibilityLabel("Undo delete")
            }
        }
        .padding(.trailing, 4)
        .transition(.asymmetric(insertion: .offset(y: 8).combined(with: .opacity), removal: .opacity))
    }
}

/// A new version waits.
private struct UpdateChip: View {
    @ObservedObject private var updates = UpdateController.shared
    let action: () -> Void
    @State private var hover = false

    private var version: String? {
        switch updates.phase {
        case .available(let i), .ready(let i), .downloading(let i, _): return i.version
        default: return nil
        }
    }

    var body: some View {
        if let version {
            Button(action: action) {
                HStack(spacing: 8) {
                    Circle().fill(Theme.accentColor).frame(width: 8, height: 8)
                    Text("Update \(version)").font(.system(size: 14, weight: .semibold)).lineLimit(1).fixedSize()
                }
                .padding(.horizontal, 11).frame(height: 36)
                .background(Capsule().fill(PaneTint.fill)).overlay(Capsule().fill(hover ? PaneTint.fill : .clear))
                .contentShape(Capsule())
            }
            .buttonStyle(PressStyle()).onHover { hover = $0 }
            .tip("See what is new").accessibilityLabel("Update to \(version)")
        }
    }
}

/// The row: only the cards in sight exist.
private struct ShelfTrack: View {
    @ObservedObject var model: ShelfModel
    /// The first cards fall into place once, when the sheet opens.
    @State private var hasLanded = false

    var body: some View {
        let range = model.plan.visible(offset: model.offset, span: model.span)
        ZStack(alignment: .topLeading) {
            ZStack(alignment: .topLeading) {
                ForEach(Array(model.plan.cards[range].enumerated()), id: \.element.id) { i, card in
                    ShelfCard(card: card, isPicked: card.id == model.picked, isAway: card.id == model.away, query: model.query,
                              isUploading: model.library.work.isUploading(card.id), isTrimming: model.library.isTrimming(card.id),
                              showsSize: model.order == .size, fallDelay: hasLanded ? nil : 0.09 + Double(i) * 0.034, model: model)
                        .equatable()
                        .offset(x: card.x)
                        .transition(card.id == model.dropping ? .offset(y: 26).combined(with: .opacity) : .scale(scale: 0.86).combined(with: .opacity))
                }
            }
            .offset(x: -model.offset, y: 26)
            ForEach(model.plan.days) { day in
                if day.maxX > model.offset - 40, day.minX < model.offset + model.span + 40 {
                    Text(day.title).font(Self.dayFont).foregroundStyle(PaneTint.mute).fixedSize()
                        .offset(x: day.place(offset: model.offset, textWidth: Self.width(day.title)) - model.offset, y: 2)
                        .accessibilityAddTraits(.isHeader).transition(.opacity)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .mask {
            HStack(spacing: 0) {
                LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(width: 20)
                Color.black
                LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: 46)
            }
        }
        .task {
            try? await Task.sleep(for: .seconds(0.8))
            hasLanded = true
        }
    }

    private static let dayFont = Font.system(size: 13, weight: .semibold)

    private static func width(_ s: String) -> CGFloat {
        (s as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: 13, weight: .semibold)]).width.rounded(.up)
    }
}
