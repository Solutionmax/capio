import AppKit
import CapioCore
import SwiftUI

/// The drawing tools, the colour and undo as one group of glass: under a selection and in the large view of a capture.
/// The colour panel comes with it (`ColourPanel`).
struct ToolsPod: View {
    let model: DrawModel

    var body: some View { Pod { ToolsRow(model: model) } }
}

/// The buttons of that group, without the glass.
struct ToolsRow: View {
    @ObservedObject var model: DrawModel

    var body: some View {
        HStack(spacing: 3) {
            PickRow(ids: Tool.allCases, picked: model.tool, patch: AnyShapeStyle(Theme.accentColor)) { tool in
                ToolButton(tool: tool, color: ToolInks.tools.contains(tool) ? model.inks[tool] : nil, isOn: model.tool == tool) { model.toggle(tool) }
                    .melts(Tool.allCases.firstIndex(of: tool) ?? 0)
            }
            ColourDot(model: model).melts(Tool.allCases.count)
            GlassButton(symbol: "arrow.uturn.backward", tip: "Undo  ⌘Z") { model.undo() }
                .opacity(model.canUndo ? 1 : 0.4).disabled(!model.canUndo)
                .melts(Tool.allCases.count + 1)
        }
    }
}

/// A tool with a dash in its colour under it.
private struct ToolButton: View {
    let tool: Tool
    let color: RGBA?
    let isOn: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            ToolIcon(tool: tool)
                .offset(y: color == nil ? 0 : -3)
                .frame(width: HUD.button, height: HUD.button)
                .overlay(alignment: .bottom) { if let color { Dash(color: color).padding(.bottom, 4) } }
        }
        .buttonStyle(GlassStyle(isOn: isOn))
        .tip("\(tool.title)  \(tool.key.uppercased())")
        .accessibilityLabel(tool.title).accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

struct ToolIcon: View {
    let tool: Tool

    var body: some View {
        // The letter T, as in every drawing program; SF Symbols only has an "Aa".
        if tool == .text { Text("T").font(.system(size: 17, weight: .medium, design: .serif)) }
        else { Image(systemName: tool.symbol).font(.system(size: 15, weight: .medium)) }
    }
}

struct Dash: View {
    let color: RGBA

    var body: some View {
        Capsule().fill(Color(cgColor: color.cgColor)).frame(width: 16, height: 3.5)
            .overlay(Capsule().inset(by: -1).stroke(.white.opacity(0.55), lineWidth: 1))
    }
}

/// The colour of the picked tool; opens the colour panel.
private struct ColourDot: View {
    @ObservedObject var model: DrawModel
    @State private var spot = ScreenSpot()

    var body: some View {
        Button { model.showsColours.toggle() } label: {
            Circle().fill(Color(cgColor: model.color.cgColor)).frame(width: 22, height: 22)
                .overlay(Circle().inset(by: -1).stroke(.white, lineWidth: 2))
                .frame(width: HUD.button, height: HUD.button)
        }
        .buttonStyle(GlassStyle()).background(spot.view)
        .onChange(of: model.showsColours) { _, on in if on { ColourPanel.show(model, at: spot.rect, over: spot.window) } else { ColourPanel.hide(model) } }
        .onDisappear { model.showsColours = false; ColourPanel.hide(model) }
        .tip("Colour  C").accessibilityLabel("Colour of \(model.inkTool.title.lowercased())")
    }
}
