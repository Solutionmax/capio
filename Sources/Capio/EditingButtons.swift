import AppKit
import SwiftUI

/// The footer buttons of Trim Video: white with a hairline, or the accent with white text for the
/// one that saves. Drawn here so the window looks the same active or not.
struct WindowButtonStyle: ButtonStyle {
    var primary = false
    @Environment(\.isEnabled) private var isEnabled
    @State private var hover = false

    func makeBody(configuration: Configuration) -> some View {
        let shape = RoundedRectangle(cornerRadius: 7, style: .continuous)
        configuration.label
            .font(.system(size: 13, weight: primary ? .semibold : .medium))
            .foregroundStyle(primary ? Color.white : Color.primary)
            .padding(.horizontal, 14)
            .frame(height: 28)
            .background(shape.fill(primary ? Theme.accentColor : Color(nsColor: .controlBackgroundColor)))
            .overlay(shape.fill(Color.black.opacity(configuration.isPressed ? 0.15 : hover && isEnabled ? 0.05 : 0)))
            .overlay(shape.stroke(Color.black.opacity(primary ? 0 : 0.18), lineWidth: 0.5))
            .shadow(color: .black.opacity(primary ? 0 : 0.08), radius: 0.5, y: 0.5)
            .opacity(isEnabled ? 1 : 0.45)
            .contentShape(shape)
            .onHover { hover = $0 }
    }
}
