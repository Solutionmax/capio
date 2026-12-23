import CapioCore
import SwiftUI

/// The buttons, and under them the page.
struct StepPaneView: View {
    @ObservedObject var model: StepModel
    let actions: StepActions
    let spot: ScreenSpot

    var body: some View {
        VStack(spacing: 0) {
            StepHead(model: model, actions: actions).frame(height: 52).frame(height: StepPane.head, alignment: .top) // level with the three buttons
            StepScroll(model: model)
                .background(Color.white)
                .clipShape(shape)
                .overlay(shape.strokeBorder(Color.black.opacity(0.12), lineWidth: 0.5).allowsHitTesting(false))
                .background(spot.view)
                .padding(.horizontal, StepPane.side).padding(.bottom, StepPane.side)
        }
        .followsAccent()
    }

    private var shape: RoundedRectangle { RoundedRectangle(cornerRadius: 20, style: .continuous) }
}

/// How many steps, and what to do with them. On top, next to the three buttons of the window.
private struct StepHead: View {
    @ObservedObject var model: StepModel
    let actions: StepActions

    var body: some View {
        HStack(spacing: 6) {
            if model.asks { question } else { buttons }
        }
        .padding(.leading, 96).padding(.trailing, StepPane.side)
    }

    private var count: Int { model.guide.steps.count }
    private var isEmpty: Bool { count == 0 }

    @ViewBuilder private var buttons: some View {
        Text(count == 1 ? "1 step" : "\(count) steps").font(.system(size: 14, weight: .semibold)).monospacedDigit().contentTransition(.numericText())
        if model.canUndo { GlassButton(symbol: "arrow.uturn.backward", tip: "Undo  ⌘Z", size: 36, action: model.undo).transition(.opacity) }
        Spacer(minLength: 8)
        if model.isMaking { ProgressView().controlSize(.small).padding(.trailing, 6) }
        PrivateButton(model: model)
        if tooLong {
            Text("Too long for one picture").font(.system(size: 13, weight: .medium)).foregroundStyle(Clear.mute).padding(.leading, 8)
            GoButton(title: model.done == .pdf ? "Saved" : "Save as PDF", symbol: model.done == .pdf ? "checkmark" : nil, action: actions.pdf).tip("On sheets of A4, in your Capio folder  ⇧⌘S").disabled(isEmpty)
        } else {
            HeadButton(symbol: model.done == .copied ? "checkmark" : "square.on.square", title: model.done == .copied ? "Copied" : "Copy", tip: "As one long picture, to paste in a mail  ⌘C", action: actions.copy).disabled(isEmpty)
            HeadButton(symbol: model.done == .pdf ? "checkmark" : "doc.richtext", title: model.done == .pdf ? "Saved" : "PDF", tip: "Save as PDF on sheets of A4, in your Capio folder  ⇧⌘S", action: actions.pdf).disabled(isEmpty)
            GoButton(title: model.done == .picture ? "Saved" : "Save as picture", height: 38, action: actions.picture).tip("One long picture between your captures, ready for a link  ⌘S").disabled(isEmpty)
                .padding(.leading, 4)
        }
    }

    private var tooLong: Bool { StepPage.scale(height: StepPage.height(model.head, model.guide.steps.indices.map(model.item))) == nil }

    @ViewBuilder private var question: some View {
        Text("Discard this guide?").font(.system(size: 15, weight: .semibold))
        Text("It is not saved yet.").font(.system(size: 14)).foregroundStyle(Clear.mute)
        Spacer()
        HeadButton(symbol: "trash", title: "Discard", tip: "Throw all steps away  ⌘D", action: actions.discard)
        GoButton(title: "Keep it", key: "⏎", height: 38) { withAnimation(Theme.spring(0.3)) { model.asks = false } }.padding(.leading, 4)
    }
}

private struct HeadButton: View {
    let symbol: String
    let title: String
    let tip: String
    var isOn = false
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 7) {
                Image(systemName: symbol).font(.system(size: 14, weight: .medium)).frame(width: 18)
                Text(title).font(.system(size: 14, weight: .semibold)).lineLimit(1).fixedSize()
            }
            .padding(.leading, 11).padding(.trailing, 14).frame(height: 36)
            .background(Capsule().fill(isOn ? AnyShapeStyle(Theme.accentColor.opacity(0.42)) : AnyShapeStyle(Clear.fill))).background(Capsule().fill(Clear.fill).opacity(hover ? 1 : 0)).contentShape(Capsule())
        }
        .buttonStyle(PressStyle()).onHover { hover = $0 }.tip(tip).accessibilityLabel(title)
    }
}

/// How many private details there are, and whether they are covered.
private struct PrivateButton: View {
    @ObservedObject var model: StepModel

    private var title: String {
        if model.isReading, model.hides { return "Looking" }
        if model.hides, model.isUnread { return "Not all covered" }
        if model.hides { return model.coveredCount == 0 ? "Nothing to hide" : "\(model.coveredCount) hidden" }
        return switch model.privateCount { case 0: "Hide private details"; case 1: "Hide 1 private detail"; default: "Hide \(model.privateCount) private details" }
    }

    var body: some View {
        HeadButton(symbol: model.hides ? "eye.slash.fill" : "eye.slash", title: title,
                   tip: model.hides ? "Show them again  H. Click a cover to open only that one. Capio can miss one, so look before you share" : "Covers addresses, phone numbers, keys and accounts in all steps  H", isOn: model.hides) {
            model.hide(!model.hides)
        }
        .accessibilityAddTraits(model.hides ? .isSelected : [])
    }
}

/// The page: the name and the steps under each other. Only what is in view is drawn.
private struct StepScroll: View {
    @ObservedObject var model: StepModel
    @State private var position = ScrollPosition(edge: .top)

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 0) {
                StepCanvas(model: model, step: nil, content: .head(model.head), typing: model.typing?.step == nil ? model.typing?.kind : nil, covers: [])
                    .frame(width: StepPage.width, height: start - StepCanvas.over)
                    .accessibilityElement(children: .contain).accessibilityLabel(model.head.isEmpty ? "Name of the guide" : model.head)
                    .accessibilityAction(named: "Change the name") { model.type(.head, in: nil) }
                ForEach(Array(model.guide.steps.enumerated()), id: \.element.id) { i, step in
                    StepRow(model: model, step: step, item: model.item(i), isLast: i == model.guide.steps.count - 1).transition(.opacity)
                }
                if model.guide.steps.isEmpty {
                    Text("No steps left. ⌘Z brings the last one back.").font(.system(size: 17)).foregroundStyle(Color(nsColor: Theme.ns(StepText.note.color)))
                        .frame(maxWidth: .infinity, alignment: .leading).padding(.leading, StepPage.left)
                }
                Color.clear.frame(height: StepPage.bottom)
            }
            .frame(width: StepPage.width)
        }
        .scrollPosition($position)
        .contentMargins(.vertical, 14, for: .scrollIndicators)
        .onChange(of: model.picked) { _, id in
            guard let id, let i = model.index(id), model.wantsToShow else { return }
            withAnimation(Theme.isCalm ? nil : .easeInOut(duration: 0.25)) { position.scrollTo(y: top(of: i)) }
        }
        .environment(\.colorScheme, .light) // the page is white in the dark too
    }

    /// On the screen there is always room for the name, also when it is not on the page yet.
    private var start: CGFloat { StepPage.start(model.head.isEmpty ? " " : model.head) }

    /// Where the page is scrolled to for a step: its number a little under the edge.
    private func top(of i: Int) -> CGFloat {
        i == 0 ? 0 : start + (0..<i).map { StepPage.block(model.item($0)).height + StepPage.gap }.reduce(0, +) - 28
    }
}

private struct StepRow: View {
    @ObservedObject var model: StepModel
    let step: GuideStep
    let item: StepItem
    let isLast: Bool
    @State private var hover = false

    var body: some View {
        let block = StepPage.block(item), picture = block.picture.offsetBy(dx: 0, dy: StepCanvas.over), isPicked = model.picked == step.id
        StepCanvas(model: model, step: step, content: .step(item, block), typing: model.typing?.step == step.id ? model.typing?.kind : nil, covers: model.covered(step.id))
            .frame(width: StepPage.width, height: block.height + StepCanvas.over + (isLast ? 0 : StepPage.gap - StepCanvas.over))
            .overlay(alignment: .topLeading) {
                if isPicked {
                    Path(StepPage.outline(item, block)).stroke(Theme.accentColor, lineWidth: 3).offset(y: StepCanvas.over).allowsHitTesting(false)
                }
            }
            .overlay(alignment: .topTrailing) {
                if hover || isPicked {
                    StepTools(model: model, step: step, number: item.number).padding(.top, picture.minY + 12).padding(.trailing, StepPage.width - StepPage.left - StepPage.column + 12)
                        .transition(Theme.isCalm ? .identity : .opacity.combined(with: .scale(scale: 0.94, anchor: .topTrailing)))
                }
            }
            .onHover { hover = $0 }
            .animation(Theme.isCalm ? nil : .easeOut(duration: 0.14), value: hover)
            .accessibilityElement(children: .contain).accessibilityLabel("Step \(item.number), \(item.title)\(item.note.isEmpty ? "" : ", \(item.note)")")
            .accessibilityAction(named: "Change the title") { model.type(.title, in: step.id) }
            .accessibilityAction(named: "Write a note") { model.type(.note, in: step.id) }
            .accessibilityAction(named: "Move up") { model.shift(step.id, by: -1) }
            .accessibilityAction(named: "Move down") { model.shift(step.id, by: 1) }
            .accessibilityAction(named: "Delete") { model.delete(step.id) }
    }
}

/// What can be done with one step: on its picture while the pointer is there.
private struct StepTools: View {
    let model: StepModel
    let step: GuideStep
    let number: Int

    var body: some View {
        HStack(spacing: 0) {
            if StepCrop.isLarge(step.shot.size) {
                GlassButton(title: step.isWhole ? "Close up" : "Whole window", tip: step.isWhole ? "Only the part round the click  W" : "All of the window  W", size: 34) { model.toggleWhole(step.id) }
            }
            GlassButton(symbol: "text.badge.plus", tip: "Note under the title  N", size: 34) { model.type(.note, in: step.id) }
            GlassButton(symbol: "arrow.up", tip: "Up  ⌘↑", size: 34) { model.shift(step.id, by: -1) }.disabled(number == 1).opacity(number == 1 ? 0.35 : 1)
            GlassButton(symbol: "arrow.down", tip: "Down  ⌘↓", size: 34) { model.shift(step.id, by: 1) }.disabled(isLast).opacity(isLast ? 0.35 : 1)
            GlassButton(symbol: "trash", tip: "Delete this step  ⌫", size: 34) { model.delete(step.id) }
        }
        .padding(4).hudGlass(radius: 21, blending: .withinWindow)
    }

    private var isLast: Bool { number == model.guide.steps.count }
}
