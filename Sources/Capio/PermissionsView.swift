import AppKit
import ApplicationServices
import AVFoundation
import SwiftUI

/// What macOS has to allow Capio, in the order of the page.
enum Permission: CaseIterable {
    case screen, microphone, camera, accessibility

    var title: String {
        switch self {
        case .screen: return "Screen recording"
        case .microphone: return "Microphone"
        case .camera: return "Camera"
        case .accessibility: return "Accessibility"
        }
    }

    var note: String {
        switch self {
        case .screen: return "Needed to see your screen and hear the computer"
        case .microphone: return "Only while you record"
        case .camera: return "Only while you record, or look at yourself in Recording"
        case .accessibility: return "To scroll a full page and to paste from the clipboard"
        }
    }

    /// Its page in System Settings.
    var pane: String {
        switch self {
        case .screen: return "Privacy_ScreenCapture"
        case .microphone: return "Privacy_Microphone"
        case .camera: return "Privacy_Camera"
        case .accessibility: return "Privacy_Accessibility"
        }
    }

    /// macOS asks for these in a window of its own, once.
    var media: AVMediaType? { self == .microphone ? .audio : self == .camera ? .video : nil }

    @MainActor var state: PermissionState {
        switch self {
        case .screen: return ScreenGrabber.hasPermission ? .allowed : .denied
        case .accessibility: return AXIsProcessTrusted() ? .allowed : .denied
        case .microphone, .camera: return PermissionState(AVCaptureDevice.authorizationStatus(for: self == .camera ? .video : .audio))
        }
    }

    func openSystemSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)") { NSWorkspace.shared.open(url) }
    }
}

enum PermissionState: Equatable {
    case allowed, notAsked, denied

    init(_ status: AVAuthorizationStatus) {
        switch status {
        case .authorized: self = .allowed
        case .notDetermined: self = .notAsked
        default: self = .denied
        }
    }
}

/// Looks again whenever Capio comes back to the front, so a box ticked in System Settings shows at once.
@MainActor
final class PermissionsModel: ObservableObject {
    @Published private(set) var states: [Permission: PermissionState] = [:]
    /// The screen recording page was opened; still not allowed on return means macOS wants a restart.
    @Published private(set) var wantsRestart = false
    private var sentToScreen = false
    private var front: NSObjectProtocol?

    init() {
        look()
        front = NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.look() }
        }
    }

    deinit { if let front { NotificationCenter.default.removeObserver(front) } }

    private func look() {
        states = Dictionary(uniqueKeysWithValues: Permission.allCases.map { ($0, $0.state) })
        wantsRestart = sentToScreen && states[.screen] != .allowed
    }

    func ask(_ p: Permission) {
        guard let media = p.media else { return }
        Task { await AVCaptureDevice.requestAccess(for: media); look() }
    }

    func open(_ p: Permission) {
        if p == .screen {
            ScreenGrabber.requestPermission()
            sentToScreen = true
        }
        p.openSystemSettings()
    }

    /// macOS often hands out screen recording only to a fresh process: start a new Capio, then quit this one.
    func relaunch() {
        let cfg = NSWorkspace.OpenConfiguration()
        cfg.createsNewApplicationInstance = true
        NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: cfg) { _, error in
            if let error { log.error("restart failed: \(error.localizedDescription)"); return }
            RunLoop.main.perform { MainActor.assumeIsolated { NSApp.terminate(nil) } }
        }
    }
}

struct PermissionRow: View {
    let permission: Permission
    @ObservedObject var model: PermissionsModel

    var body: some View {
        SettingRow(title: permission.title, note: permission.note) {
            switch model.states[permission] ?? .notAsked {
            case .allowed: SettingOK(text: "Allowed")
            case .notAsked: SettingButton("Allow") { model.ask(permission) }.help("macOS asks if Capio may")
            case .denied:
                if permission == .screen, model.wantsRestart { SettingButton("Restart Capio") { model.relaunch() }.help("The permission works after a restart") }
                else { SettingButton("Open System Settings") { model.open(permission) }.help("Privacy & Security, \(permission.title)") }
            }
        }
        .accessibilityElement(children: .contain)
    }
}
