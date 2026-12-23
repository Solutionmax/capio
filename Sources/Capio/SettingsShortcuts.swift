import AppKit
import CapioCore
import SwiftUI

struct ShortcutsPage: View {
    @State private var keys = Prefs.shortcuts
    @State private var recording: ShortcutAction?
    @State private var problem: (action: ShortcutAction, text: String)?
    @State private var refused = HotKeys.shared.refused
    @State private var monitor: Any?

    /// The order of the bar; the clipboard last.
    private static let actions: [ShortcutAction] = ShortcutAction.captures + [.clipboard]
    private static let fixed: [(title: String, note: String, keys: [String])] = [
        ("Drawing tools", "Again puts the tool away", Tool.allCases.map { $0.key.uppercased() }),
        ("Colours", "C opens the panel", ["1", "2", "3", "4", "5", "C"]),
        ("Undo the last drawing", "", ["⌘", "Z"]),
        ("Hide private details", "Again opens the list of what is hidden", ["X"]),
        ("Timer for a screenshot", "3, 5 or 10 seconds, then none again", ["W"]),
        ("Screenshot, full page, text, video or GIF", "The next one, with ⇧ the one before", ["Tab"]),
        ("Move the area", "A point at a time, with ⇧ ten", ["←", "↓", "↑", "→"]),
        ("Take or record", "", ["Return"]),
        ("Cancel", "", ["Esc"]),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SettingRows {
                ForEach(Self.actions, id: \.self) { action in
                    let note = note(for: action)
                    SettingRow(title: action.title, note: note.text, isWarning: note.isWarning) {
                        ShortcutField(name: action.title, shortcut: keys[action], isRecording: recording == action,
                                      onClick: { toggle(action) }, onClear: { change(action, to: nil) })
                    }
                }
                SettingRow(title: "The keys Capio came with", note: "Puts all of the above back") {
                    SettingButton("Restore") { restore() }.help("Puts the first keys back").disabled(keys == .standard).opacity(keys == .standard ? 0.45 : 1)
                }
            }
            Text("While you choose an area").font(.system(size: 17, weight: .bold)).tracking(-0.3).padding(.top, 26).padding(.bottom, 4)
                .accessibilityAddTraits(.isHeader)
            SettingRows {
                ForEach(Self.fixed, id: \.title) { row in SettingRow(title: row.title, note: row.note) { KeyCaps(row.keys) } }
            }
        }
        .onDisappear { stopRecording() }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in stopRecording() }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didResignKeyNotification)) { _ in stopRecording() }
    }

    private func note(for action: ShortcutAction) -> (text: String, isWarning: Bool) {
        if let problem, problem.action == action { return (problem.text, true) }
        if recording == action { return (keys[action].map { "Esc keeps \($0.display)" } ?? "Esc to stop", false) }
        if refused.contains(action) { return ("Not active: macOS refused these keys", true) }
        return (action.hint, false)
    }

    /// While a field listens, Capio's own shortcuts are off: otherwise pressing one would start a capture instead.
    private func toggle(_ action: ShortcutAction) {
        let wasRecording = recording == action
        stopRecording()
        if wasRecording { return }
        problem = nil
        recording = action
        HotKeys.shared.pause()
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let code = Int(event.keyCode)
            let mods = Shortcut.carbon(cocoaFlags: event.modifierFlags.rawValue)
            if code == 53, mods == 0 { stopRecording(); return nil }
            record(Shortcut(keyCode: code, modifiers: mods, label: Shortcut.label(keyCode: code, characters: event.characters(byApplyingModifiers: []))),
                   for: action)
            return nil
        }
    }

    private func stopRecording() {
        guard recording != nil else { return }
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        recording = nil
        refused = HotKeys.shared.apply(keys)
    }

    private func record(_ shortcut: Shortcut, for action: ShortcutAction) {
        guard shortcut.isValid else {
            problem = (action, "Use ⌘, ⌃ or ⌥ together with a key")
            return
        }
        stopRecording()
        change(action, to: shortcut)
    }

    /// Saves only what macOS accepts; a refused or double shortcut leaves the old one in place.
    private func change(_ action: ShortcutAction, to shortcut: Shortcut?) {
        stopRecording()
        let still = keys[action].map { ". Still \($0.display)" } ?? ""
        if let shortcut, let owner = keys.owner(of: shortcut, besides: action) {
            problem = (action, "\(shortcut.display) is already used for \(owner.title)\(still)")
            return
        }
        if let shortcut, HotKeys.usedBySystem(shortcut) {
            problem = (action, "\(shortcut.display) is used by macOS\(still)")
            return
        }
        let candidate = keys.setting(shortcut, for: action)
        if HotKeys.shared.apply(candidate).contains(action) {
            problem = (action, "\(shortcut?.display ?? "This") was refused by macOS\(still)")
        } else {
            keys = candidate
            Prefs.shortcuts = candidate
            problem = nil
        }
        refused = HotKeys.shared.apply(keys)
    }

    private func restore() {
        stopRecording()
        keys = .standard
        Prefs.shortcuts = .standard
        problem = nil
        refused = HotKeys.shared.apply(keys)
    }
}

/// Shows one shortcut; a click makes it listen for the next key press. With the pointer on it there is a cross to take it away.
private struct ShortcutField: View {
    let name: String
    let shortcut: Shortcut?
    let isRecording: Bool
    let onClick: () -> Void
    let onClear: () -> Void
    @State private var hover = false

    var body: some View {
        HStack(spacing: 4) {
            if shortcut != nil, !isRecording {
                Button(action: onClear) { Image(systemName: "xmark").font(.system(size: 11, weight: .bold)).frame(width: 28, height: 32).contentShape(Rectangle()) }
                    .buttonStyle(PressStyle()).foregroundStyle(Clear.mute).opacity(hover ? 1 : 0)
                    .tip("Remove these keys", isLabel: true).accessibilityLabel("Remove the keys for \(name)")
            }
            Button(action: onClick) {
                Group {
                    if isRecording { KeyCap(text: "Press the new keys") }
                    else if let shortcut { KeyCaps(shortcut) }
                    else { KeyCap(text: "None").opacity(0.6) }
                }
                .padding(3).contentShape(Rectangle())
                .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).stroke(Theme.accentColor, lineWidth: 2.5).opacity(isRecording ? 1 : 0))
            }
            .buttonStyle(PressStyle()).animation(Theme.spring(0.24), value: isRecording)
            .tip(isRecording ? "" : "Press to choose other keys", isLabel: true)
            .accessibilityLabel(isRecording ? "Press the new keys" : "Shortcut for \(name), \(shortcut?.display ?? "none"), press to change")
        }
        .onHover { hover = $0 }.padding(.trailing, -3)
    }
}
