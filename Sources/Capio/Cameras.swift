import AVFoundation
import CapioCore

/// The cameras the webcam bubble can show.
enum Cameras {
    struct Option: Identifiable, Equatable {
        let id: String
        let name: String
    }

    /// Every camera macOS knows: built in, USB, an iPhone as Continuity Camera.
    static func all() -> [Option] {
        let session = AVCaptureDevice.DiscoverySession(deviceTypes: [.builtInWideAngleCamera, .external, .continuityCamera],
                                                       mediaType: .video, position: .unspecified)
        var seen = Set<String>()
        // The chosen camera too when the search does not list its kind (a virtual camera, like the one of OBS).
        let chosen = Prefs.camDevice.isEmpty ? nil : AVCaptureDevice(uniqueID: Prefs.camDevice).flatMap { $0.isConnected ? $0 : nil }
        return (session.devices + [chosen].compactMap { $0 }).compactMap { d in
            guard seen.insert(d.uniqueID).inserted else { return nil }
            return Option(id: d.uniqueID, name: d.localizedName)
        }
    }

    /// The camera to show: the one chosen in Settings while it is connected, else the system default.
    static func device() -> AVCaptureDevice? {
        CameraChoice.resolve(stored: Prefs.camDevice, connected: all().map(\.id), systemDefault: AVCaptureDevice.default(for: .video)?.uniqueID)
            .flatMap(AVCaptureDevice.init(uniqueID:))
    }
}
