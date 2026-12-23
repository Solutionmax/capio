import AppKit
import CapioCore
import SwiftUI

extension Theme {
    /// Light, dark or what the system does: at once for everything that is open.
    static func applyLook() {
        for w in NSApp.windows where w is ClearWindow || w is GlassPanel { w.appearance = paneAppearance }
    }
}

struct LookPage: View {
    @AppStorage(Prefs.Key.look) private var look = LookChoice.auto
    @AppStorage(Prefs.Key.accent) private var accent = AccentChoice.indigo
    @AppStorage(Prefs.Key.dim) private var dim = DimChoice.normal

    var body: some View {
        VStack(spacing: 12) {
            HStack(spacing: 13) {
                ForEach(LookChoice.allCases, id: \.self) { l in LookTile(look: l, isOn: l == look, accent: accent) { look = l } }
            }
            .melts(0)
            SettingRows(hasTop: true) {
                SettingRow(title: "Colour", note: "For the button you press most and for what is chosen") {
                    HStack(spacing: 9) {
                        ForEach(AccentChoice.allCases, id: \.self) { a in AccentDot(choice: a, isOn: a == accent) { accent = a } }
                    }
                    .accessibilityElement(children: .contain).accessibilityLabel("Colour")
                }
                SettingRow(title: "Dim the screen", note: "While you choose what to capture") {
                    SettingChoices("Dim the screen", DimChoice.allCases, selection: $dim) { $0.title }
                }
            }
        }
        .onChange(of: look) { _, _ in Theme.applyLook() }
    }
}

/// A small window in a landscape, light, dark or half of each.
private struct LookTile: View {
    let look: LookChoice
    let isOn: Bool
    let accent: AccentChoice
    let action: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 18, style: .continuous), color = Color(nsColor: Theme.ns(accent.base))
        Button(action: action) {
            VStack(spacing: 9) {
                picture(color).frame(height: 104).clipShape(shape)
                    .overlay(shape.strokeBorder(Color.black.opacity(0.22), lineWidth: 0.5))
                    .overlay(shape.inset(by: -4).stroke(color, lineWidth: 2.5).opacity(isOn ? 1 : 0).scaleEffect(isOn ? 1 : 0.97))
                    .animation(Theme.spring(0.24, damping: 0.7), value: isOn)
                Text(look.title).font(.system(size: 14, weight: .semibold))
            }
            .padding(.bottom, 9).contentShape(Rectangle())
        }
        .buttonStyle(PressStyle())
        .help(look == .auto ? "Follows your Mac" : "Always \(look.title.lowercased())").accessibilityLabel(look.title).accessibilityAddTraits(isOn ? .isSelected : [])
    }

    private func picture(_ color: Color) -> some View {
        GeometryReader { g in
            let at = CGPoint(x: g.size.width * 0.2, y: g.size.height * 0.26), size = CGSize(width: g.size.width * 0.9, height: g.size.height * 0.84)
            let light = Color(red: 0.95, green: 0.97, blue: 0.98).opacity(0.88), dark = Color(red: 0.078, green: 0.106, blue: 0.133)
            SceneryPart(zoom: 2.6, at: UnitPoint(x: 0.6, y: 0.7))
            ZStack(alignment: .topLeading) {
                RoundedRectangle(cornerRadius: 12, style: .continuous).fill(look == .dark ? dark.opacity(0.88) : light)
                Capsule().fill(color).frame(width: 34, height: 8).padding(12)
                RoundedRectangle(cornerRadius: 7, style: .continuous).fill(Color(red: 0.5, green: 0.56, blue: 0.6).opacity(0.34))
                    .frame(width: size.width - 42, height: 26).padding(EdgeInsets(top: 28, leading: 12, bottom: 0, trailing: 0))
            }
            .frame(width: size.width, height: size.height, alignment: .topLeading).offset(x: at.x, y: at.y)
            if look == .auto { dark.opacity(0.94).frame(width: g.size.width / 2, height: size.height).offset(x: g.size.width / 2, y: at.y) }
        }
    }
}

private struct AccentDot: View {
    let choice: AccentChoice
    let isOn: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Circle().fill(LinearGradient(colors: [Color(nsColor: Theme.ns(choice.high)), Color(nsColor: Theme.ns(choice.low))], startPoint: .top, endPoint: .bottom))
                .overlay(Circle().strokeBorder(.black.opacity(0.2), lineWidth: 0.5))
                .frame(width: 28, height: 28).scaleEffect(isOn ? 0.8 : 1)
                .overlay(Circle().inset(by: -0.75).stroke(Clear.text, lineWidth: 2.5).opacity(isOn ? 1 : 0))
                .contentShape(Circle().inset(by: -4))
        }
        .buttonStyle(PressStyle()).animation(Theme.spring(0.24, damping: 0.6), value: isOn)
        .tip(choice.title, isLabel: true).accessibilityLabel(choice.title).accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

struct ScreenshotsPage: View {
    let settings: SettingsModel
    @AppStorage(Prefs.Key.imageFormat) private var format = ImageFormat.png
    @AppStorage(Prefs.Key.imageSize) private var size = ImageSize.retina
    @AppStorage(Prefs.Key.privateDetails) private var details = PrivateChoice.offer
    @AppStorage(Prefs.Key.covers) private var covers = CoverChoice.label
    @AppStorage(Prefs.Key.windowShadow) private var shadow = true
    @AppStorage(Prefs.Key.screenshotSound) private var sound = false

    var body: some View {
        SettingRows {
            SettingRow(title: "Save as", note: Quality.imageHint(format: format, size: .retina)) {
                SettingChoices("Save as", ImageFormat.allCases, selection: $format) { $0.title }
            }
            SettingRow(title: "Size", note: size == .retina ? "Retina keeps every pixel, Normal is half" : "Half as wide, a little soft when you zoom in") {
                SettingChoices("Size", ImageSize.allCases, selection: $size) { $0 == .retina ? "Retina" : "Normal" }
            }
            SettingRow(title: "Private details", note: "Addresses, numbers and keys in your picture") {
                SettingChoices("Private details", PrivateChoice.allCases, selection: $details) { $0.title }
            }
            SettingRow(title: "What covers them", note: covers == .label ? "A label says what was there" : "Nothing says what was there") {
                SettingChoices("What covers them", CoverChoice.allCases, selection: $covers) { $0.title }
            }
            SettingRow(title: "Colours for drawing", note: "Every tool keeps its own") { ColourWells(settings: settings) }
            SettingSwitch(title: "Window shadow", note: "Around one window. In a JPEG it lies on white", isOn: $shadow)
            SettingSwitch(title: "Play a sound", note: "When a screenshot is taken", isOn: $sound)
        }
    }
}

/// A button per drawing tool with its colour under it; a press opens the colour panel for that tool.
private struct ColourWells: View {
    @ObservedObject var settings: SettingsModel
    @State private var model = DrawModel()

    var body: some View {
        Wells(model: model)
            .onChange(of: settings.isSeen) { _, on in if !on { model.showsColours = false } }
            // The colours can change while this page is open: under a selection, or in the large view of a capture.
            .onReceive(NotificationCenter.default.publisher(for: UserDefaults.didChangeNotification).receive(on: RunLoop.main)) { _ in
                if !model.showsColours, Prefs.inks != model.inks { model = DrawModel() }
            }
    }
}

private struct Wells: View {
    @ObservedObject var model: DrawModel
    @State private var spots = Dictionary(uniqueKeysWithValues: ToolInks.tools.map { ($0, ScreenSpot()) })

    var body: some View {
        HStack(spacing: 4) {
            ForEach(ToolInks.tools, id: \.self) { tool in
                Button { open(tool) } label: {
                    ToolIcon(tool: tool).offset(y: -3).frame(width: 46, height: 42)
                        .overlay(alignment: .bottom) { Capsule().fill(Color(cgColor: model.inks[tool].cgColor)).frame(width: 16, height: 3.5).padding(.bottom, 4) }
                        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(Clear.fill))
                        .contentShape(Rectangle())
                }
                .buttonStyle(PressStyle()).background(spots[tool]?.view)
                .tip(tool.title, isLabel: true).accessibilityLabel("Colour of \(tool.title.lowercased())")
            }
        }
        .background {
            // Esc closes the panel first, then the window.
            if model.showsColours { Button("") { model.showsColours = false }.keyboardShortcut(.cancelAction).opacity(0).accessibilityHidden(true) }
        }
        // The panel closes itself by a click somewhere else.
        .onChange(of: model.showsColours) { _, on in if !on { ColourPanel.hide(model) } }
        .onDisappear { model.showsColours = false; ColourPanel.hide(model) }
    }

    private func open(_ tool: Tool) {
        if model.showsColours, model.inkTool == tool { model.showsColours = false; return }
        model.show(tool)
        model.showsColours = true
        if let spot = spots[tool] { ColourPanel.show(model, at: spot.rect, over: spot.window) }
    }
}
