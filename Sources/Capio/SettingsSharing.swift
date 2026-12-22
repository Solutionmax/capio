import CapioCore
import SwiftUI

/// Links to captures, through an Amfora of your own.
struct SharingPage: View {
    @State private var server = Prefs.server
    @State private var key = ""
    @State private var hasKey = Keychain.read() != nil
    /// Typing another key over the saved one.
    @State private var isChanging = false
    @State private var upload = Prefs.uploadEnabled
    @State private var status = ""
    @State private var isOK = true
    @State private var isTesting = false
    @AppStorage(Prefs.Key.viewerLinks) private var viewerLinks = false

    var body: some View {
        SettingRows {
            SettingRow(title: "Your Amfora server", note: "Where links to your captures live") {
                SettingField { TextField("Your Amfora server", text: $server, prompt: Text(Prefs.serverExample)).onSubmit(test) }
            }
            SettingRow(title: "Access key", note: hasKey && !isChanging ? "In the Keychain of this Mac" : "Make one in Amfora under Profile, API keys, with full access") {
                if hasKey, !isChanging {
                    SettingOK(text: isOK && !status.isEmpty ? "Connected" : "Saved")
                    SettingButton("Change") { isChanging = true }.help("Type another access key")
                    SettingButton("Remove") { remove() }.help("Takes the key out of the Keychain")
                } else {
                    SettingField { SecureField("Access key", text: $key, prompt: Text("amf_…")).onSubmit(test) }
                }
            }
            SettingRow(title: "Connection", note: status.isEmpty ? "Keeps both when the server answers" : status, isWarning: !isOK) {
                SettingButton(isTesting ? "Checking…" : "Save and test") { test() }.help("Asks your server if the address and the key are right").disabled(isTesting)
            }
            SettingSwitch(title: "Always make a link", note: "Every new capture goes to your server. Off means only when you ask for a link", isOn: $upload)
                .onChange(of: upload) { _, on in Prefs.uploadEnabled = on }
            SettingSwitch(title: "Show a page with the capture", note: "Needs the Capio viewer next to your Amfora. Without it these links lead nowhere", isOn: $viewerLinks)
            SettingRow(title: "A link looks like this", note: "\(example)\nIt works for 7 days, then Capio takes it down") {}
        }
    }

    private var example: String {
        let base = AmforaConfig(address: server, key: "k")?.base.absoluteString ?? "https://your-server"
        return "\(base)/\(viewerLinks ? "v" : "e")/k7f2m9x3qa"
    }

    private func test() {
        guard !isTesting else { return }
        let typed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        let useKey = typed.isEmpty ? (Keychain.read() ?? "") : typed
        guard let cfg = AmforaConfig(address: server, key: useKey) else {
            isOK = false
            status = useKey.isEmpty ? "Paste your access key first" : "The address must start with https:// (http only on your own network)"
            return
        }
        isTesting = true
        Task {
            defer { isTesting = false }
            do {
                let who = try await AmforaClient(cfg: cfg).whoAmI()
                // Only a key that works replaces the saved one.
                if !typed.isEmpty {
                    guard Keychain.save(typed) else { isOK = false; status = "Could not save the key in your Keychain"; return }
                    key = ""
                    hasKey = true
                    isChanging = false
                }
                Prefs.server = cfg.base.absoluteString
                server = Prefs.server
                isOK = true
                status = "Connected as \(who)"
            } catch {
                isOK = false
                status = error.localizedDescription
            }
        }
    }

    private func remove() {
        Keychain.delete()
        hasKey = false
        isOK = true
        status = "Key removed. Captures stay on this Mac"
    }
}
