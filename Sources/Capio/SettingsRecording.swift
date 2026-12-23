import AppKit
import CapioCore
import SwiftUI

struct RecordingPage: View {
    @ObservedObject var settings: SettingsModel
    @StateObject private var preview = RecordingPreview()
    // Before 0.8 the microphone was a toggle; nothing stored yet means what that toggle said.
    @AppStorage(Prefs.Key.micDevice) private var micDevice = Prefs.micChoice.stored
    @AppStorage(Prefs.Key.systemAudio) private var systemAudio = SystemAudio.off
    @AppStorage(Prefs.Key.systemAudioApp) private var systemApp = ""
    @AppStorage(Prefs.Key.countdown) private var countdown = Countdown.standard
    @AppStorage(Prefs.Key.camOn) private var cam = false
    @AppStorage(Prefs.Key.camDevice) private var camDevice = ""
    @AppStorage(Prefs.Key.camBlur) private var blur = false
    @AppStorage(Prefs.Key.camMirror) private var mirror = true
    @AppStorage(Prefs.Key.clickRings) private var rings = true
    @AppStorage(Prefs.Key.autoZoom) private var zooms = false
    @AppStorage(Prefs.Key.showKeys) private var keys = KeysChoice.off
    /// Picked without the permission for it.
    @State private var needsAccess = false
    @AppStorage(Prefs.Key.videoSize) private var videoSize = VideoSize.original
    @AppStorage(Prefs.Key.videoRate) private var videoRate = Quality.defaultVideoRate
    @AppStorage(Prefs.Key.gifWidth) private var gifWidth = Quality.defaultGIFWidth
    @AppStorage(Prefs.Key.gifRate) private var gifRate = Quality.defaultGIFRate

    /// The main display in pixels, for the megabytes in the hint.
    private var screenPixels: (width: Int, height: Int) {
        guard let s = NSScreen.main else { return (2880, 1800) }
        return (Int(s.frame.width * s.backingScaleFactor), Int(s.frame.height * s.backingScaleFactor))
    }

    var body: some View {
        VStack(spacing: 12) {
            CameraStage(preview: preview).melts(0)
            SettingRows(hasTop: true) {
                cameraRows
                soundRows
                SettingRow(title: "Countdown", note: "In seconds, for GIFs too. Return starts at once") {
                    SettingChoices("Countdown", Countdown.choices, selection: $countdown) { $0 == 0 ? "Off" : "\($0)" }
                }
                SettingSwitch(title: "Ring around clicks", note: "So people see where you press", isOn: $rings)
                SettingSwitch(title: "Zoom to clicks", note: "The video goes closer to where you clicked. Your webcam and your keys can fall outside it then", isOn: $zooms)
                SettingRow(title: "Show the keys you press", note: keysNote, isWarning: needsAccess) {
                    SettingChoices("Show the keys you press", KeysChoice.allCases, selection: Binding(get: { keys }, set: pick)) { $0.title }
                }
                qualityRows
            }
        }
        .onAppear { preview.set(seen: settings.isSeen, demo: settings.demoCamera) }
        .onDisappear { preview.set(seen: false) }
        .onChange(of: settings.isSeen) { _, on in preview.set(seen: on, demo: settings.demoCamera) }
        .onChange(of: [micDevice, camDevice, systemAudio.rawValue]) { _, _ in preview.refresh() }
        .onChange(of: [blur, mirror]) { _, _ in preview.feed?.look(blurred: blur, mirrored: mirror) }
    }

    private var keysNote: String {
        if needsAccess { return "Allow Capio in System Settings, Accessibility, and choose again" }
        return keys == .all ? "All you type is in the video. Password fields are left out, but a password in a terminal can show"
            : "At the bottom of a video or GIF, for a moment. Never in a password field"
    }

    /// Stays off as long as macOS does not let Capio see the keys.
    private func pick(_ choice: KeysChoice) {
        needsAccess = choice != .off && !KeysOverlay.isAllowed
        if needsAccess { PageScroll.ask() } else { keys = choice }
    }

    @ViewBuilder private var cameraRows: some View {
        SettingRow(title: "Camera") {
            SettingMenu(label: "Camera", value: name(camDevice, in: preview.cameras.map { ($0.id, $0.name) }, standard: preview.standardCamera)) {
                Picker("Camera", selection: $camDevice) {
                    Text(standard(preview.standardCamera)).tag("")
                    ForEach(preview.cameras) { Text($0.name).tag($0.id) }
                    if !camDevice.isEmpty, !preview.cameras.contains(where: { $0.id == camDevice }) { Text("Not connected").tag(camDevice) }
                }
                .pickerStyle(.inline).labelsHidden()
            }
        }
        SettingSwitch(title: "Start with the camera on", isOn: $cam)
        SettingSwitch(title: "Blur the room", isOn: $blur)
        SettingSwitch(title: "Mirror", note: "You see yourself as in a mirror", isOn: $mirror)
    }

    @ViewBuilder private var soundRows: some View {
        SettingRow(title: "Microphone") {
            if preview.isListening { Meter(level: preview.level).foregroundStyle(Theme.accentColor) }
            SettingMenu(label: "Microphone", value: micDevice == MicChoice.off.stored ? "Off" : name(micDevice, in: preview.mics.map { ($0.id, $0.name) }, standard: preview.standardMic)) {
                Picker("Microphone", selection: $micDevice) {
                    Text(standard(preview.standardMic)).tag(MicChoice.systemDefault.stored)
                    ForEach(preview.mics) { Text($0.name).tag($0.id) }
                    if case .device(let id) = MicChoice(stored: micDevice), !preview.mics.contains(where: { $0.id == id }) { Text("Not connected").tag(id) }
                    Text("Off").tag(MicChoice.off.stored)
                }
                .pickerStyle(.inline).labelsHidden()
            }
        }
        SettingRow(title: "Computer sound", note: "What you hear, with a headset too. Let people know you are recording") {
            SettingMenu(label: "Computer sound", value: systemAudio != .app ? systemAudio.title : systemApp.isEmpty ? "One app" : SoundApps.name(of: systemApp),
                        icon: systemAudio == .app && !systemApp.isEmpty ? SoundApps.icon(of: systemApp) : nil) { soundMenu }
        }
    }

    /// Off, all of it, or one app: those that play sound now on top, and the chosen one also when it is not running.
    @ViewBuilder private var soundMenu: some View {
        Toggle("Off", isOn: picks(.off))
        Toggle("All apps", isOn: picks(.all))
        let playing = preview.apps.filter(\.isPlaying), others = preview.apps.filter { !$0.isPlaying }
        if !playing.isEmpty { Section("Apps with sound now") { ForEach(playing) { appRow($0.id, $0.name, $0.icon) } } }
        Section(playing.isEmpty ? "One app" : "Other apps") {
            ForEach(others) { appRow($0.id, $0.name, $0.icon) }
            if !systemApp.isEmpty, !preview.apps.contains(where: { $0.id == systemApp }) {
                appRow(systemApp, "\(SoundApps.name(of: systemApp)) (not running)", SoundApps.icon(of: systemApp))
            }
        }
    }

    private func appRow(_ id: String, _ name: String, _ icon: NSImage) -> some View {
        Toggle(isOn: picks(.app, id)) { Label { Text(name) } icon: { Image(nsImage: icon) } }
    }

    private func picks(_ audio: SystemAudio, _ app: String? = nil) -> Binding<Bool> {
        Binding(get: { systemAudio == audio && (app == nil || app == systemApp) }, set: { _ in
            if let app { systemApp = app }
            systemAudio = audio
        })
    }

    @ViewBuilder private var qualityRows: some View {
        SettingRow(title: "Video size", note: Quality.videoHint(size: videoSize, fps: videoRate, screen: screenPixels)) {
            SettingChoices("Video size", VideoSize.allCases, selection: $videoSize) { $0.title }
        }
        SettingRow(title: "Frames per second") {
            SettingChoices("Frames per second", Quality.videoRates, selection: $videoRate) { "\($0)" }
        }
        SettingRow(title: "GIF width", note: Quality.gifHint(width: gifWidth, rate: gifRate)) {
            SettingChoices("GIF width", Quality.gifWidths, selection: $gifWidth) { $0 == Quality.gifOriginal ? "Original" : "\($0)" }
        }
        SettingRow(title: "GIF frames per second") {
            SettingChoices("GIF frames per second", Quality.gifRates, selection: $gifRate) { "\($0)" }
        }
    }

    private func standard(_ name: String?) -> String { name.map { "System default (\($0))" } ?? "System default" }

    private func name(_ stored: String, in devices: [(id: String, name: String)], standard: String?) -> String {
        stored.isEmpty ? standard ?? "System default" : devices.first { $0.id == stored }?.name ?? "Not connected"
    }
}

/// How you look in a video: the webcam in the corner of a small screen, with its shapes and sizes.
private struct CameraStage: View {
    @ObservedObject var preview: RecordingPreview
    @AppStorage(Prefs.Key.camShape) private var shapeName = CamShape.circle.rawValue
    @AppStorage(Prefs.Key.camSize) private var stored = Double(CamPlace.sizes[1])
    /// The three sizes as they are in this picture.
    private static let sizes: [CGFloat] = [84, 108, 132]

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 20, style: .continuous)
        GeometryReader { g in
            SceneryPart(zoom: 1.5, at: UnitPoint(x: 0.4, y: 0.4))
            StagePage().frame(width: g.size.width * 0.82, height: g.size.height * 0.94).offset(x: g.size.width * 0.09, y: g.size.height * 0.13)
        }
        .overlay(alignment: .bottomTrailing) { bubble.padding(.trailing, 70).padding(.bottom, 14) }
        .overlay(alignment: .bottomLeading) { buttons.padding(12) }
        .overlay { notice }
        .frame(height: 216).clipShape(shape)
        .overlay(shape.strokeBorder(.black.opacity(0.22), lineWidth: 0.5).allowsHitTesting(false))
    }

    private var size: CGFloat { CamPlace.size(stored: stored) }

    private var bubble: some View {
        let i = CamPlace.sizes.firstIndex(of: size) ?? 1
        let box = CamPlace.box(CamShape(stored: shapeName), size: Self.sizes[i], in: CGSize(width: 2000, height: 2000))
        let shape = RoundedRectangle(cornerRadius: box.radius, style: box.radius == box.size.height / 2 ? .circular : .continuous)
        return ZStack {
            LinearGradient(colors: [Color(red: 0.3, green: 0.42, blue: 0.47), Color(red: 0.13, green: 0.22, blue: 0.27)], startPoint: .top, endPoint: .bottom)
            Image(systemName: "person.fill").font(.system(size: box.size.height * 0.5)).foregroundStyle(.white.opacity(0.55))
            if let feed = preview.feed { CameraPicture(feed: feed).id(ObjectIdentifier(feed)).opacity(preview.hasPicture ? 1 : 0) }
        }
        .frame(width: box.size.width, height: box.size.height).clipShape(shape)
        .overlay(shape.strokeBorder(.white, lineWidth: 3)).overlay(shape.stroke(.black.opacity(0.2), lineWidth: 0.5))
        .shadow(color: .black.opacity(0.28), radius: 10, y: 5)
        .animation(Theme.spring(0.36, damping: 0.72), value: shapeName).animation(Theme.spring(0.36, damping: 0.72), value: stored)
        .accessibilityElement().accessibilityLabel(preview.feed == nil ? "The camera is off" : "How you look in a video")
    }

    private var buttons: some View {
        HStack(spacing: 2) {
            PickRow(ids: CamShape.allCases, picked: CamShape(stored: shapeName), spacing: 2, patch: AnyShapeStyle(.white.opacity(0.24))) { s in
                Button { shapeName = s.rawValue } label: { ShapeIcon(shape: s).frame(width: 38, height: 38) }
                    .buttonStyle(GlassStyle(isOn: s.rawValue == shapeName)).tip(s.title, isLabel: true).accessibilityLabel(s.title)
                    .accessibilityAddTraits(s.rawValue == shapeName ? .isSelected : [])
            }
            step("minus", "Smaller", bigger: false)
            step("plus", "Bigger", bigger: true)
        }
        .padding(3).hudGlass(radius: 22, blending: .withinWindow).fixedSize()
    }

    private func step(_ symbol: String, _ tip: String, bigger: Bool) -> some View {
        let next = CamPlace.next(after: size, bigger: bigger)
        return GlassButton(symbol: symbol, tip: tip, size: 38) { stored = Double(next) }.disabled(next == size).opacity(next == size ? 0.4 : 1)
    }

    /// Why there is no picture, and what to do about it.
    @ViewBuilder private var notice: some View {
        switch preview.state {
        case .live, .off: EmptyView()
        case .notAsked: GoButton(title: "Show my camera", symbol: "video") { preview.ask() }.help("macOS asks if Capio may use the camera").followsAccent()
        case .denied:
            GlassButton(title: "Allow the camera in System Settings", tip: "Opens System Settings, Privacy & Security, Camera") { Permission.camera.openSystemSettings() }
                .hudGlass(radius: 20, blending: .withinWindow)
        case .none:
            Text("There is no camera").font(.system(size: 14, weight: .semibold)).padding(.horizontal, 16).frame(height: 40).hudGlass(radius: 20, blending: .withinWindow)
        }
    }
}

/// Something to record: a page with a picture, a name and a price.
private struct StagePage: View {
    private static let ink = Color(red: 0.07, green: 0.2, blue: 0.23)

    var body: some View {
        HStack(alignment: .top, spacing: 26) {
            SceneryPart(zoom: 1.7, at: UnitPoint(x: 0.7, y: 0.45)).clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous)).frame(width: 218, height: 142)
            VStack(alignment: .leading, spacing: 11) {
                Capsule().fill(Self.ink).frame(width: 118, height: 15)
                ForEach([164.0, 148.0, 86.0], id: \.self) { Capsule().fill(Self.ink.opacity(0.24)).frame(width: $0, height: 7) }
                Capsule().fill(Self.ink).frame(width: 84, height: 28).padding(.top, 6)
            }
            .padding(.top, 8)
            Spacer(minLength: 0)
        }
        .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(LinearGradient(colors: [Color(red: 0.95, green: 0.98, blue: 0.97), Color(red: 0.78, green: 0.88, blue: 0.87)], startPoint: .topLeading, endPoint: .bottomTrailing))
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous)).shadow(color: .black.opacity(0.3), radius: 18, y: 10)
        .accessibilityHidden(true)
    }
}
