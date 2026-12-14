import AppKit
import ApplicationServices
import AVFoundation
import SwiftUI

/// What macOS allows Capio, as a dot: green allowed, orange not asked yet, red not allowed.
enum PermissionState: Equatable {
    case allowed, notAsked, denied

    init(_ status: AVAuthorizationStatus) {
        switch status {
        case .authorized: self = .allowed
        case .notDetermined: self = .notAsked
        default: self = .denied
        }
    }

    var color: Color {
        switch self {
        case .allowed: return .green
        case .notAsked: return .orange
        case .denied: return .red
        }
    }

    var text: String {
        switch self {
        case .allowed: return "Allowed"
        case .notAsked: return "Not asked yet"
        case .denied: return "Not allowed"
        }
    }
}

/// The Permissions block in Settings, General. Refreshed whenever Capio comes back to the front, so a box ticked in
/// System Settings turns green at once.
struct PermissionsSection: View {
    @State private var screen = ScreenGrabber.hasPermission ? PermissionState.allowed : .denied
    @State private var mic = PermissionState(AVCaptureDevice.authorizationStatus(for: .audio))
    @State private var camera = PermissionState(AVCaptureDevice.authorizationStatus(for: .video))
    @State private var accessibility = AXIsProcessTrusted() ? PermissionState.allowed : .denied
    @AppStorage(Prefs.Key.clipOn) private var clipOn = false
    /// Set when the screen recording pane was opened; still not allowed on return means macOS wants a restart.
    @State private var sentToScreenPane = false

    var body: some View {
        Section("Permissions") {
            row("Screen & System Audio Recording", state: screen, pane: "Privacy_ScreenCapture",
                ask: nil, restart: sentToScreenPane && screen != .allowed)
            row("Microphone", state: mic, pane: "Privacy_Microphone", ask: .audio, restart: false)
            row("Camera", note: "Only needed for the webcam bubble", state: camera, pane: "Privacy_Camera", ask: .video, restart: false)
            if clipOn {
                row("Accessibility", note: "Only needed to paste from the clipboard list", state: accessibility, pane: "Privacy_Accessibility",
                    ask: nil, restart: false)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in refresh() }
    }

    private func row(_ title: String, note: String? = nil, state: PermissionState, pane: String,
                     ask media: AVMediaType?, restart: Bool) -> some View {
        LabeledContent {
            HStack(spacing: 8) {
                Circle().fill(state.color).frame(width: 9, height: 9)
                    .overlay(Circle().stroke(state.color.opacity(0.25), lineWidth: 3))
                    .accessibilityHidden(true)
                Text(state.text).foregroundStyle(.secondary)
                if restart {
                    Button("Restart Capio") { Self.relaunch() }
                } else if state == .notAsked, let media {
                    Button("Ask") { Task { await AVCaptureDevice.requestAccess(for: media); refresh() } }
                } else if state == .denied {
                    Button("Open System Settings") { open(pane) }
                }
            }
        } label: {
            Text(title)
            if let note { Text(note) }
        }
        .accessibilityElement(children: .combine)
    }

    private func open(_ pane: String) {
        if pane == "Privacy_ScreenCapture" {
            ScreenGrabber.requestPermission()
            sentToScreenPane = true
        }
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)") { NSWorkspace.shared.open(url) }
    }

    private func refresh() {
        screen = ScreenGrabber.hasPermission ? .allowed : .denied
        mic = PermissionState(AVCaptureDevice.authorizationStatus(for: .audio))
        camera = PermissionState(AVCaptureDevice.authorizationStatus(for: .video))
        accessibility = AXIsProcessTrusted() ? .allowed : .denied
    }

    /// macOS often hands out screen recording only to a fresh process: start a new Capio, then quit this one.
    private static func relaunch() {
        let cfg = NSWorkspace.OpenConfiguration()
        cfg.createsNewApplicationInstance = true
        NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: cfg) { _, error in
            if let error { log.error("restart failed: \(error.localizedDescription)"); return }
            DispatchQueue.main.async { NSApp.terminate(nil) }
        }
    }
}
