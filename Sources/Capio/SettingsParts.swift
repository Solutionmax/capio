import AppKit
import CapioCore
import SwiftUI

// What the pages of the settings are made of. Every row: a name, a line about it, and the control on the right.

/// Rows with a thin line between them; they come in one after the other when the page changes.
struct SettingRows<Content: View>: View {
    /// A line above the first row too, for rows that do not start the page.
    var hasTop = false
    @ViewBuilder let content: () -> Content

    var body: some View {
        Group(subviews: content()) { rows in
            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.element.id) { i, row in
                    if i > 0 || hasTop { Clear.line.frame(height: 1) }
                    row.melts(i)
                }
            }
        }
    }
}

struct SettingRow<Control: View>: View {
    let title: String
    var note = ""
    /// Something is wrong: the line under the name is red.
    var isWarning = false
    @ViewBuilder let control: () -> Control

    var body: some View {
        HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.system(size: 14, weight: .semibold))
                if !note.isEmpty { Text(note).settingNote().foregroundStyle(isWarning ? Clear.warn : Clear.mute).frame(maxWidth: 330, alignment: .leading) }
            }
            .fixedSize(horizontal: false, vertical: true).layoutPriority(1)
            Spacer(minLength: 0)
            HStack(spacing: 14) { control() }.fixedSize().layoutPriority(2)
        }
        .padding(.vertical, 8).frame(minHeight: 56)
    }
}

extension View {
    func settingNote() -> some View { font(.system(size: 12.5, weight: .medium)).lineSpacing(1) }

    /// `Theme` reads the accent itself, so SwiftUI does not see that another one was picked in Settings. This does.
    func followsAccent() -> some View { modifier(FollowsAccent()) }
}

private struct FollowsAccent: ViewModifier {
    @AppStorage(Prefs.Key.accent, store: Prefs.defaults) private var accent = ""

    func body(content: Content) -> some View { content.id(accent).tint(Theme.accentColor) }
}

/// A row that is only a switch.
struct SettingSwitch: View {
    let title: String
    var note = ""
    @Binding var isOn: Bool

    var body: some View {
        SettingRow(title: title, note: note) { Toggle(title, isOn: $isOn).toggleStyle(GlassSwitch()) }
    }
}

/// Green when it is on.
struct GlassSwitch: ToggleStyle {
    private static let on = Color(nsColor: Theme.ns(RGBA(hex: 0x1E9E50)))

    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            Capsule().fill(configuration.isOn ? AnyShapeStyle(Self.on) : AnyShapeStyle(Clear.fill)).frame(width: 46, height: 28)
                .overlay(Capsule().strokeBorder(Clear.line).opacity(configuration.isOn ? 0 : 1))
                .overlay(alignment: configuration.isOn ? .trailing : .leading) {
                    Circle().fill(.white).frame(width: 22, height: 22).padding(3).shadow(color: .black.opacity(0.28), radius: 2, y: 1)
                }
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .animation(Theme.spring(0.3, damping: 0.7), value: configuration.isOn)
        .help(configuration.isOn ? "Turn off" : "Turn on")
        .accessibilityRepresentation { Toggle(isOn: configuration.$isOn) { configuration.label } }
    }
}

/// A few choices next to each other; the light patch slides to the one that is picked.
struct SettingChoices<Value: Hashable>: View {
    let label: String
    let options: [Value]
    @Binding var selection: Value
    let title: (Value) -> String

    init(_ label: String, _ options: [Value], selection: Binding<Value>, title: @escaping (Value) -> String) {
        self.label = label
        self.options = options
        _selection = selection
        self.title = title
    }

    var body: some View {
        PickRow(ids: options, picked: selection, spacing: 0, patch: AnyShapeStyle(Clear.patch.shadow(.drop(color: .black.opacity(0.18), radius: 2.5, y: 1)))) { v in
            Button { selection = v } label: {
                Text(title(v)).font(.system(size: 13.5, weight: .semibold)).lineLimit(1).fixedSize()
                    .padding(.horizontal, 13).frame(minWidth: 44, minHeight: 32).contentShape(Capsule())
            }
            .buttonStyle(PressStyle()).help("\(label): \(title(v))")
            .accessibilityAddTraits(selection == v ? .isSelected : [])
        }
        .padding(3).background(Capsule().fill(Clear.fill))
        .accessibilityElement(children: .contain).accessibilityLabel(label)
    }
}

/// What is chosen, and a menu with the rest.
struct SettingMenu<Items: View>: View {
    let label: String
    let value: String
    var icon: NSImage?
    @ViewBuilder let items: () -> Items

    var body: some View {
        Menu(content: items) {
            HStack(spacing: 7) {
                if let icon { Image(nsImage: icon) }
                Text(value).font(.system(size: 14, weight: .semibold)).lineLimit(1).truncationMode(.middle)
                Image(systemName: "chevron.down").font(.system(size: 10, weight: .bold)).opacity(0.7)
            }
            .padding(.leading, 15).padding(.trailing, 12).frame(height: 36)
            .background(Capsule().fill(Clear.fill)).contentShape(Capsule())
        }
        .menuStyle(.button).buttonStyle(PressStyle()).menuIndicator(.hidden)
        .frame(maxWidth: 270, alignment: .trailing).fixedSize()
        .help("\(label): \(value)").accessibilityLabel(label).accessibilityValue(value)
    }
}

/// A small word on a soft patch.
struct SettingButton: View {
    let title: String
    let height: CGFloat
    let action: () -> Void
    @State private var hover = false

    init(_ title: String, height: CGFloat = 36, action: @escaping () -> Void) {
        self.title = title
        self.height = height
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            Text(title).font(.system(size: 14, weight: .semibold)).lineLimit(1).fixedSize()
                .padding(.horizontal, height > 40 ? 20 : 15).frame(height: height)
                .background(Capsule().fill(Clear.fill)).background(Capsule().fill(Clear.fill).opacity(hover ? 1 : 0)).contentShape(Capsule())
        }
        .buttonStyle(PressStyle()).onHover { hover = $0 }
    }
}

/// A green check with a word: all is well here.
struct SettingOK: View {
    let text: String

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "checkmark").font(.system(size: 12, weight: .bold))
            Text(text).font(.system(size: 14, weight: .semibold)).lineLimit(1)
        }
        .foregroundStyle(Clear.ok).accessibilityElement(children: .combine)
    }
}

/// A line to type on.
struct SettingField<Field: View>: View {
    var width: CGFloat = 240
    @ViewBuilder let field: () -> Field
    @FocusState private var hasFocus: Bool

    var body: some View {
        field().textFieldStyle(.plain).font(.system(size: 14, weight: .medium)).focused($hasFocus).focusEffectDisabled()
            .padding(.horizontal, 14).frame(width: width, height: 38)
            .background(Capsule().fill(Clear.card))
            .overlay(Capsule().strokeBorder(hasFocus ? AnyShapeStyle(Theme.accentColor) : AnyShapeStyle(Clear.line), lineWidth: hasFocus ? 1.5 : 1))
            .contentShape(Capsule()).onTapGesture { hasFocus = true }
    }
}

/// Keys as they are on the keyboard.
struct KeyCaps: View {
    let keys: [String]

    /// "⇧⌘V" is three keys, "⌃Page Up" two.
    init(_ shortcut: Shortcut) { keys = shortcut.display.dropLast(shortcut.label.count).map(String.init) + [shortcut.label] }
    init(_ keys: [String]) { self.keys = keys }

    var body: some View {
        HStack(spacing: 4) { ForEach(Array(keys.enumerated()), id: \.offset) { KeyCap(text: $0.element) } }
    }
}

struct KeyCap: View {
    let text: String

    var body: some View {
        Text(text).font(.system(size: 14, weight: .semibold, design: .rounded)).lineLimit(1).fixedSize()
            .padding(.horizontal, 9).frame(minWidth: 32, minHeight: 32)
            .background {
                RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .fill(Clear.patch.shadow(.drop(color: .black.opacity(0.16), radius: 2.5, y: 2)).shadow(.drop(color: .black.opacity(0.14), radius: 0.5, y: 0.5)))
            }
    }
}
