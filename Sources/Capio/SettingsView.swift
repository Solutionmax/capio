import AppKit
import CapioCore
import SwiftUI

/// The pages of the settings, in the order of the list on the left.
enum SettingsTab: Int, CaseIterable {
    case general, look, screenshots, recording, clipboard, sharing, shortcuts, updates

    var title: String {
        switch self {
        case .general: return "General"
        case .look: return "Appearance"
        case .screenshots: return "Screenshots"
        case .recording: return "Recording"
        case .clipboard: return "Clipboard"
        case .sharing: return "Sharing"
        case .shortcuts: return "Shortcuts"
        case .updates: return "Updates"
        }
    }

    var symbol: String {
        switch self {
        case .general: return "slider.horizontal.3"
        case .look: return "circle.lefthalf.filled"
        case .screenshots: return "camera"
        case .recording: return "video"
        case .clipboard: return "list.clipboard"
        case .sharing: return "square.and.arrow.up"
        case .shortcuts: return "keyboard"
        case .updates: return "arrow.triangle.2.circlepath"
        }
    }
}

/// The settings window. It stays where it was left, on the page it was left on.
@MainActor
enum SettingsWindow {
    static let width: CGFloat = 860
    /// The smallest and the largest it gets; a page that is longer scrolls.
    static let heights: ClosedRange<CGFloat> = 452...590
    private static var current: (window: ClearWindow, model: SettingsModel)?

    /// Opens it, on `tab` when the caller needs that page.
    static func show(_ tab: SettingsTab? = nil) {
        let (window, model) = current ?? make(tab ?? .general)
        current = (window, model)
        if let tab { model.go(tab) }
        window.open()
    }

    /// The window and what it shows, not on the screen yet.
    static func make(_ tab: SettingsTab = .general, tallest: CGFloat? = nil) -> (window: ClearWindow, model: SettingsModel) {
        let model = SettingsModel(tab)
        let window = ClearWindow(title: "Capio Settings", size: CGSize(width: width, height: tallest ?? heights.upperBound), radius: 30, lights: true,
                                 content: SettingsView(model: model))
        model.onHeight = { [weak window] in window?.grow(to: max($0, heights.lowerBound)) }
        window.onSeen = { [weak model] in model?.isSeen = $0 }
        window.contentView?.layoutSubtreeIfNeeded() // so it is born at the height of its page
        return (window, model)
    }
}

@MainActor
final class SettingsModel: ObservableObject {
    @Published private(set) var tab: SettingsTab
    /// The window can be seen: a camera or microphone is only on then.
    @Published var isSeen = false
    /// The next page is further down the list, so it comes from below.
    private(set) var goesDown = true
    var onHeight: ((CGFloat) -> Void)?
    /// A picture for the Recording page instead of a camera, for the scenes.
    var demoCamera: CameraFeed?

    init(_ tab: SettingsTab) { self.tab = tab }

    func go(_ next: SettingsTab) {
        guard next != tab else { return }
        goesDown = next.rawValue > tab.rawValue
        withAnimation(Theme.isCalm ? nil : .easeOut(duration: 0.14)) { tab = next }
        objectWillChange.send() // see BarModel.change
    }
}

struct SettingsView: View {
    @ObservedObject var model: SettingsModel

    var body: some View {
        ZStack(alignment: .topLeading) {
            Text("Capio").font(.system(size: 14, weight: .semibold)).frame(height: 20).padding(.leading, 96).padding(.top, 16)
            PageList(model: model).frame(width: 190).padding(.leading, 12).padding(.top, 56)
            SettingsPage(model: model).padding(EdgeInsets(top: 12, leading: 212, bottom: 12, trailing: 12))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }
}

/// The list on the left. ⌘1 to ⌘8 do it too.
private struct PageList: View {
    @ObservedObject var model: SettingsModel
    private static let height: CGFloat = 42, gap: CGFloat = 2

    var body: some View {
        VStack(spacing: Self.gap) {
            ForEach(SettingsTab.allCases, id: \.self) { tab in
                PageButton(tab: tab, isOn: tab == model.tab) { model.go(tab) }.frame(height: Self.height)
            }
        }
        .background(alignment: .top) {
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(Clear.card.shadow(.drop(color: .black.opacity(0.1), radius: 6, y: 3)))
                .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(Clear.edge, lineWidth: 0.5))
                .frame(height: Self.height)
                .offset(y: CGFloat(model.tab.rawValue) * (Self.height + Self.gap))
                .animation(Theme.spring(0.32, damping: 0.76), value: model.tab)
        }
        .accessibilityElement(children: .contain).accessibilityLabel("Settings")
    }
}

private struct PageButton: View {
    let tab: SettingsTab
    let isOn: Bool
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 11) {
                Image(systemName: tab.symbol).font(.system(size: 15, weight: .medium)).frame(width: 20)
                Text(tab.title).font(.system(size: 14, weight: .semibold))
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 13).frame(maxHeight: .infinity)
            .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Clear.fill).opacity(hover && !isOn ? 0.8 : 0))
            .contentShape(Rectangle())
        }
        .buttonStyle(PressStyle()).onHover { hover = $0 }
        .keyboardShortcut(KeyEquivalent(Character("\(tab.rawValue + 1)")), modifiers: .command).help("\(tab.title) (⌘\(tab.rawValue + 1))")
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

/// The sheet on the right: the name of the page, and its rows. A long page scrolls under its name.
struct SettingsPage: View {
    @ObservedObject var model: SettingsModel
    /// From the top of the window to the rows, and from the last row to its bottom.
    private static let above: CGFloat = 12 + 22 + 30, below: CGFloat = 12

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 24, style: .continuous), move: CGFloat = model.goesDown ? 14 : -14
        VStack(alignment: .leading, spacing: 0) {
            Text(model.tab.title).font(.system(size: 26, weight: .bold)).tracking(-0.6).frame(height: 30).padding(.top, 22).padding(.horizontal, 26)
                .accessibilityAddTraits(.isHeader)
            ScrollView {
                SettingsRows(tab: model.tab, model: model)
                    .padding(EdgeInsets(top: 14, leading: 26, bottom: 26, trailing: 26))
                    .onGeometryChange(for: CGFloat.self, of: \.size.height) { model.onHeight?($0 + Self.above + Self.below) }
            }
            .scrollIndicators(.never)
            .mask { VStack(spacing: 0) { LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: 8); Color.black } }
        }
        .id(model.tab)
        .transition(.asymmetric(insertion: .identity, removal: .opacity.combined(with: .offset(y: -move))))
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(shape.fill(Clear.card))
        .overlay(shape.strokeBorder(Clear.line, lineWidth: 0.5).allowsHitTesting(false))
        .clipShape(shape)
    }
}

/// The rows of one page.
struct SettingsRows: View {
    let tab: SettingsTab
    let model: SettingsModel

    var body: some View {
        switch tab {
        case .general: GeneralPage()
        case .look: LookPage()
        case .screenshots: ScreenshotsPage(settings: model)
        case .recording: RecordingPage(settings: model)
        case .clipboard: ClipboardPage(settings: model)
        case .sharing: SharingPage()
        case .shortcuts: ShortcutsPage()
        case .updates: UpdatesPage()
        }
    }
}
