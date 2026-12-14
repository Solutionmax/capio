import AppKit
import CapioCore
import SwiftUI

/// Settings, Clipboard: the clipboard history. Off until switched on, so nobody gets one unnoticed after an update.
struct ClipboardPane: View {
    @AppStorage(Prefs.Key.clipOn) private var on = false
    @AppStorage(Prefs.Key.clipKeep) private var keep = ClipRules.standardKeep
    @AppStorage(Prefs.Key.clipDays) private var days = ClipRules.standardDays
    @AppStorage(Prefs.Key.clipPaste) private var paste = true
    @AppStorage(Prefs.Key.clipSkipSecrets) private var skipSecrets = true
    @State private var asking = false

    var body: some View {
        Form {
            Section {
                Toggle("Remember the clipboard", isOn: $on)
                LabeledContent("Keep") {
                    HStack(spacing: 8) {
                        Picker("Items", selection: $keep) {
                            ForEach(ClipRules.keepChoices, id: \.self) { Text("\($0) items").tag($0) }
                        }
                        Text("for")
                        Picker("Time", selection: $days) {
                            ForEach(ClipRules.dayChoices, id: \.self) { Text(Self.period($0)).tag($0) }
                        }
                    }
                    .labelsHidden().fixedSize()
                }
            } footer: {
                Text("Text and pictures you copy. A pinned item stays on top and is never cleaned up.")
                    .font(.footnote).foregroundStyle(.secondary)
            }
            Section {
                LabeledContent("Open the list") {
                    HStack(spacing: 8) {
                        Text(Prefs.shortcuts[.clipboard]?.display ?? "None").font(.system(.body, design: .rounded).weight(.semibold))
                        Button("Change…") { (NSApp.delegate as? AppDelegate)?.showSettings(.shortcuts) }
                    }
                }
                Picker("When I pick an item", selection: $paste) {
                    Text("Paste it right away").tag(true)
                    Text("Only put it on the clipboard").tag(false)
                }
                .pickerStyle(.radioGroup)
            } footer: {
                Text("Pasting right away needs the Accessibility permission, once.").font(.footnote).foregroundStyle(.secondary)
            }
            Section {
                Toggle("Skip passwords and one time codes", isOn: $skipSecrets)
                LabeledContent {
                    Button("Clear History…") { asking = true }
                } label: {
                    Text("History stays on this Mac. It is never uploaded to Amfora.").font(.footnote).foregroundStyle(.secondary)
                }
            } header: {
                Text("Privacy")
            }
        }
        .onChange(of: on) { _, _ in ClipboardKeeper.shared.apply() }
        .onChange(of: keep) { _, _ in ClipboardKeeper.shared.trim() }
        .onChange(of: days) { _, _ in ClipboardKeeper.shared.trim() }
        .confirmationDialog("Clear the clipboard history?", isPresented: $asking) {
            Button("Clear History", role: .destructive) { ClipboardKeeper.shared.clear() }
        } message: {
            Text("Every remembered copy goes, pinned ones too. What is on the clipboard now stays.")
        }
    }

    private static func period(_ days: Int) -> String {
        switch days {
        case 0: return "ever"
        case 1: return "1 day"
        default: return "\(days) days"
        }
    }
}
