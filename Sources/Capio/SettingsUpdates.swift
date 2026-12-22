import CapioCore
import SwiftUI

struct UpdatesPage: View {
    @ObservedObject private var updates = UpdateController.shared
    @AppStorage(Prefs.Key.autoCheck) private var autoCheck = true
    @AppStorage(Prefs.Key.autoInstall) private var autoInstall = false

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 18) {
                AppMark(size: 76)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Capio \(UpdateInfo.short(updates.current))").font(.system(size: 20, weight: .bold)).tracking(-0.4)
                    Text(updates.status).settingNote().foregroundStyle(Clear.mute)
                }
                Spacer(minLength: 0)
                if let v = updates.waiting { GoButton(title: "Show \(UpdateInfo.short(v))", height: 36) { updates.checkNow() }.help("What is new, and install it").followsAccent() }
                else { SettingButton("Check now") { updates.checkNow() }.help("Looks for a new version") }
            }
            .padding(.top, 2).padding(.bottom, 18).melts(0)
            SettingRows(hasTop: true) {
                SettingSwitch(title: "Look for updates", note: "When Capio starts and once a day", isOn: $autoCheck)
                SettingSwitch(title: "Install by itself", note: "When you are not capturing. Off asks first", isOn: $autoInstall)
            }
        }
    }
}

/// The app icon at the size of the icon itself, without the empty edge macOS wants around it.
struct AppMark: View {
    let size: CGFloat
    var isGrey = false

    var body: some View {
        Color.clear.frame(width: size, height: size).overlay {
            if let image = isGrey ? Self.grey : Self.colour {
                Image(decorative: image, scale: 1).resizable().interpolation(.high).frame(width: size / 0.8, height: size / 0.8)
            }
        }
        .accessibilityHidden(true)
    }

    private static let colour = CapioIcon.image(pixels: 580)
    private static let grey = CapioIcon.image(pixels: 580, accent: RGBA(hex: 0xB2BAC5))
}
