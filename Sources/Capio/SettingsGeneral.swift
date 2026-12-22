import AppKit
import CapioCore
import ServiceManagement
import SwiftUI

struct GeneralPage: View {
    @State private var folder = Prefs.folder
    @State private var loginItem = SMAppService.mainApp.status == .enabled
    @State private var problem = ""
    @AppStorage(Prefs.Key.showCard) private var card = true
    @StateObject private var permissions = PermissionsModel()

    var body: some View {
        SettingRows {
            SettingRow(title: "Keep captures in", note: "Pictures and recordings, in \((folder.path as NSString).abbreviatingWithTildeInPath)") {
                SettingMenu(label: "Keep captures in", value: folder.lastPathComponent) {
                    ForEach(Self.places, id: \.self) { place in
                        Toggle(place.lastPathComponent, isOn: Binding(get: { place.path == folder.path }, set: { _ in use(place) }))
                    }
                    Divider()
                    Button("Another folder…") { choose() }
                }
            }
            SettingRow(title: "Open when you log in", note: problem, isWarning: true) {
                Toggle("Open when you log in", isOn: Binding(get: { loginItem }, set: setLoginItem)).toggleStyle(GlassSwitch())
            }
            SettingSwitch(title: "Show the new capture", note: "The card at the top right, for seven seconds", isOn: $card)
            ForEach(Permission.allCases, id: \.self) { PermissionRow(permission: $0, model: permissions) }
        }
    }

    /// Where captures went before 1.0 when nothing was chosen, and the folder for pictures. Any other one through the panel:
    /// macOS then knows that you chose it and does not ask again.
    private static let places: [URL] = [Prefs.standardFolder] + FileManager.default.urls(for: .picturesDirectory, in: .userDomainMask)

    private func use(_ url: URL) {
        Prefs.folder = url
        folder = Prefs.folder
    }

    private func choose() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.directoryURL = Prefs.folder
        panel.prompt = "Use Folder"
        NSApp.activate()
        guard panel.runModal() == .OK, let url = panel.url else { return }
        use(url)
    }

    private func setLoginItem(_ on: Bool) {
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            problem = ""
        } catch {
            problem = error.localizedDescription
        }
        loginItem = SMAppService.mainApp.status == .enabled
    }
}
