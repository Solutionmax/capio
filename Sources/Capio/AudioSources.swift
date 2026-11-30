import AppKit
import AVFoundation
import CapioCore
import CoreAudio

/// The microphones a screencast can record from.
enum Microphones {
    struct Option: Identifiable, Equatable {
        let id: String
        let name: String
    }

    /// Every audio input macOS knows: built in, USB, Bluetooth, virtual devices.
    static func all() -> [Option] {
        let session = AVCaptureDevice.DiscoverySession(deviceTypes: [.microphone, .external], mediaType: .audio, position: .unspecified)
        var seen = Set<String>()
        return session.devices.compactMap { d in
            guard seen.insert(d.uniqueID).inserted else { return nil }
            return Option(id: d.uniqueID, name: d.localizedName)
        }
    }

    /// The device to record from. A chosen device that is not connected falls back to the system default.
    static func device(for choice: MicChoice) -> AVCaptureDevice? {
        switch choice {
        case .off: return nil
        case .systemDefault: return AVCaptureDevice.default(for: .audio)
        case .device(let id):
            if let d = AVCaptureDevice(uniqueID: id) { return d }
            log.info("microphone \(id) is not connected, using the system default")
            return AVCaptureDevice.default(for: .audio)
        }
    }

    /// What the ready bar shows for a choice.
    static func name(for choice: MicChoice) -> String {
        switch choice {
        case .off: return "Off"
        case .systemDefault: return AVCaptureDevice.default(for: .audio)?.localizedName ?? "System default"
        case .device(let id): return AVCaptureDevice(uniqueID: id)?.localizedName ?? "Not connected"
        }
    }
}

/// An app whose sound can be recorded on its own (Computer audio, One app).
struct SoundApp: Identifiable {
    let id: String
    let name: String
    let icon: NSImage
    let isPlaying: Bool
}

enum SoundApps {
    /// Regular apps that run now, Capio left out, playing ones first, then by name.
    static func running() -> [SoundApp] {
        let playing = playingBundleIDs()
        let own = Bundle.main.bundleIdentifier
        var seen = Set<String>()
        let apps: [SoundApp] = NSWorkspace.shared.runningApplications.compactMap { app in
            guard app.activationPolicy == .regular, let id = app.bundleIdentifier, id != own, seen.insert(id).inserted else { return nil }
            return SoundApp(id: id, name: app.localizedName ?? id, icon: small(app.icon), isPlaying: SoundMatch.isPlaying(id, playing: playing))
        }
        return apps.sorted { a, b in
            a.isPlaying != b.isPlaying ? a.isPlaying : a.name.localizedCaseInsensitiveCompare(b.name) == .orderedAscending
        }
    }

    /// The name of an app that may not be running, for the picker and messages.
    static func name(of bundleID: String) -> String {
        if let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first, let name = app.localizedName { return name }
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
            return FileManager.default.displayName(atPath: url.path).replacingOccurrences(of: ".app", with: "")
        }
        return bundleID
    }

    static func icon(of bundleID: String) -> NSImage {
        guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else {
            return small(NSImage(systemSymbolName: "app", accessibilityDescription: nil))
        }
        return small(NSWorkspace.shared.icon(forFile: url.path))
    }

    private static func small(_ image: NSImage?) -> NSImage {
        let out = (image?.copy() as? NSImage) ?? NSImage(size: NSSize(width: 16, height: 16))
        out.size = NSSize(width: 16, height: 16)
        return out
    }

    /// Bundle IDs of the processes that have sound output running, from Core Audio's process objects.
    /// Limit: a process without a bundle ID of its own (WebKit plays Safari's sound) is not tied to its app.
    static func playingBundleIDs() -> Set<String> {
        let system = AudioObjectID(kAudioObjectSystemObject)
        var addr = address(kAudioHardwarePropertyProcessObjectList)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(system, &addr, 0, nil, &size) == noErr, size > 0 else { return [] }
        var ids = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(system, &addr, 0, nil, &size, &ids) == noErr else { return [] }
        var out = Set<String>()
        for id in ids where isRunningOutput(id) {
            if let b = bundleID(of: id) { out.insert(b) }
        }
        return out
    }

    private static func address(_ selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    }

    private static func isRunningOutput(_ id: AudioObjectID) -> Bool {
        var addr = address(kAudioProcessPropertyIsRunningOutput)
        var value: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        return AudioObjectGetPropertyData(id, &addr, 0, nil, &size, &value) == noErr && value != 0
    }

    private static func bundleID(of id: AudioObjectID) -> String? {
        var addr = address(kAudioProcessPropertyBundleID)
        var value: Unmanaged<CFString>?
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        guard AudioObjectGetPropertyData(id, &addr, 0, nil, &size, &value) == noErr, let value else { return nil }
        let s = value.takeRetainedValue() as String
        if !s.isEmpty { return s }
        // No bundle ID: maybe the process is an app after all.
        var pidAddr = address(kAudioProcessPropertyPID)
        var pid: pid_t = -1
        var pidSize = UInt32(MemoryLayout<pid_t>.size)
        guard AudioObjectGetPropertyData(id, &pidAddr, 0, nil, &pidSize, &pid) == noErr, pid > 0 else { return nil }
        return NSRunningApplication(processIdentifier: pid)?.bundleIdentifier
    }
}
