import AppKit
import CapioCore
import SwiftUI

/// The clipboard history. Off until switched on, so nobody gets one unnoticed after an update.
struct ClipboardPage: View {
    let settings: SettingsModel
    @AppStorage(Prefs.Key.clipOn) private var on = false
    @AppStorage(Prefs.Key.clipKeep) private var keep = ClipRules.standardKeep
    @AppStorage(Prefs.Key.clipDays) private var days = ClipRules.standardDays
    @AppStorage(Prefs.Key.clipPaste) private var paste = true
    @AppStorage(Prefs.Key.clipSkipSecrets) private var skipSecrets = true
    @State private var asking = false
    @State private var isCleared = false

    var body: some View {
        SettingRows {
            SettingSwitch(title: "Remember what you copy", note: "Stays on this Mac, it is never uploaded", isOn: $on)
            SettingRow(title: "Keep it for", note: "Pinned items stay") {
                SettingChoices("Keep it for", ClipRules.dayChoices, selection: $days) { Self.period($0) }
            }
            SettingRow(title: "Keep at most", note: "Items, the oldest one makes room") {
                SettingChoices("Keep at most", ClipRules.keepChoices, selection: $keep) { "\($0)" }
            }
            SettingRow(title: "When you choose something", note: "Pasting needs Accessibility, once") {
                SettingChoices("When you choose something", [true, false], selection: $paste) { $0 ? "Paste it" : "Only copy it" }
            }
            SettingSwitch(title: "Skip passwords", note: "And codes you use once", isOn: $skipSecrets)
            SettingRow(title: "Open the clipboard", note: "From any app") {
                if let keys = Prefs.shortcuts[.clipboard] { KeyCaps(keys) }
                SettingButton("Change") { settings.go(.shortcuts) }.help("Choose other keys, under Shortcuts")
            }
            SettingRow(title: "Clear the history", note: "Everything, or everything except what you pinned") {
                SettingButton(isCleared ? "Cleared" : "Clear") { asking = true }.help("Asks what to clear first")
            }
        }
        .onChange(of: on) { _, _ in ClipboardKeeper.shared.apply() }
        .onChange(of: keep) { _, _ in ClipboardKeeper.shared.trim() }
        .onChange(of: days) { _, _ in ClipboardKeeper.shared.trim() }
        .confirmationDialog("Clear the clipboard history?", isPresented: $asking) {
            Button("Clear, Keep Pinned", role: .destructive) { clear(pinned: false) }
            Button("Clear Everything", role: .destructive) { clear(pinned: true) }
        } message: {
            Text("What is on the clipboard now stays.")
        }
    }

    private func clear(pinned: Bool) {
        ClipboardKeeper.shared.clear(pinned: pinned)
        isCleared = true
        Task { try? await Task.sleep(nanoseconds: 1_800_000_000); isCleared = false }
    }

    private static func period(_ days: Int) -> String {
        switch days {
        case 0: return "Forever"
        case 1: return "1 day"
        default: return "\(days) days"
        }
    }
}
