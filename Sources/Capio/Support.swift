import AppKit
import Carbon.HIToolbox
import CapioCore
import os
import Security
import SwiftUI
import UniformTypeIdentifiers

let log = Logger(subsystem: "net.solutionmax.capio", category: "app")

enum Theme {
    /// Capio's indigo, or the colour chosen in Settings, Appearance.
    static var accent: NSColor { ns(choice.base) }
    static var accentColor: Color { Color(nsColor: accent) }

    static func ns(_ c: RGBA) -> NSColor { NSColor(srgbRed: c.r, green: c.g, blue: c.b, alpha: c.a) }

    /// Menu bar glyph: viewfinder corners around the shutter dot. Template, so macOS tints it.
    static let menuBarIcon: NSImage = {
        let img = NSImage(size: NSSize(width: 18, height: 18), flipped: true) { _ in
            let p = NSBezierPath()
            let corners: [[NSPoint]] = [
                [NSPoint(x: 3, y: 7.5), NSPoint(x: 3, y: 3), NSPoint(x: 7.5, y: 3)],
                [NSPoint(x: 10.5, y: 3), NSPoint(x: 15, y: 3), NSPoint(x: 15, y: 7.5)],
                [NSPoint(x: 15, y: 10.5), NSPoint(x: 15, y: 15), NSPoint(x: 10.5, y: 15)],
                [NSPoint(x: 7.5, y: 15), NSPoint(x: 3, y: 15), NSPoint(x: 3, y: 10.5)],
            ]
            for c in corners {
                p.move(to: c[0]); p.line(to: c[1]); p.line(to: c[2])
            }
            p.lineWidth = 1.7
            p.lineCapStyle = .round
            p.lineJoinStyle = .round
            NSColor.black.setStroke()
            p.stroke()
            NSColor.black.setFill()
            NSBezierPath(ovalIn: NSRect(x: 6.4, y: 6.4, width: 5.2, height: 5.2)).fill()
            return true
        }
        img.isTemplate = true
        return img
    }()

    static let appIcon: NSImage = {
        guard let cg = CapioIcon.image(pixels: 128) else { return NSImage() }
        return NSImage(cgImage: cg, size: NSSize(width: 64, height: 64))
    }()
}

extension View {
    /// Liquid Glass on macOS 26 and later, material before that.
    @ViewBuilder func glassPanel(radius: CGFloat) -> some View {
        if #available(macOS 26.0, *) {
            self.glassEffect(.regular, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
        } else {
            self.background(.regularMaterial, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
        }
    }
}

extension NSScreen {
    var displayID: CGDirectDisplayID? {
        (deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
    }
}

/// System wide shortcuts through Carbon: no Accessibility permission needed.
final class HotKeys {
    static let shared = HotKeys()
    private var refs: [EventHotKeyRef] = []
    private var handler: EventHandlerRef?
    /// What a pressed shortcut starts; set once at launch.
    var onPress: ((ShortcutAction) -> Void)?
    /// Actions whose keys macOS refused to register.
    private(set) var refused: Set<ShortcutAction> = []

    /// Replaces every registration with `set` and returns the actions that were refused.
    @discardableResult
    func apply(_ set: ShortcutSet) -> Set<ShortcutAction> {
        installHandlerOnce()
        pause()
        refused = []
        for action in ShortcutAction.allCases {
            // The clipboard list only has its keys while it is switched on: ⇧⌘V stays with the other apps until then.
            guard let s = set[action], action != .clipboard || Prefs.clipOn else { continue }
            var ref: EventHotKeyRef?
            let id = EventHotKeyID(signature: OSType(0x4341_5049), id: action.id) // 'CAPI'
            let status = RegisterEventHotKey(UInt32(s.keyCode), UInt32(s.modifiers), id, GetApplicationEventTarget(), 0, &ref)
            if status == noErr, let ref {
                refs.append(ref)
            } else {
                refused.insert(action)
                log.error("shortcut for \(action.rawValue) refused (status \(status))")
            }
        }
        return refused
    }

    /// True for macOS's own shortcuts that are switched on (screenshots, Spotlight, Mission Control and so on).
    /// Limit: macOS does not tell which keys other apps hold, so only Capio's own and the system's are checked.
    static func usedBySystem(_ s: Shortcut) -> Bool {
        var out: Unmanaged<CFArray>?
        guard CopySymbolicHotKeys(&out) == noErr, let list = out?.takeRetainedValue() as? [[String: Any]] else { return false }
        return list.contains {
            ($0[kHISymbolicHotKeyEnabled as String] as? Bool) == true
                && ($0[kHISymbolicHotKeyCode as String] as? Int) == s.keyCode
                && ($0[kHISymbolicHotKeyModifiers as String] as? Int).map { $0 & 0x1B00 } == s.modifiers // Carbon mask, measured on macOS 26
        }
    }

    /// Lets go of every shortcut, so the settings pane can read the keys the user presses.
    func pause() {
        refs.forEach { UnregisterEventHotKey($0) }
        refs = []
    }

    private func installHandlerOnce() {
        guard handler == nil else { return }
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
            var id = EventHotKeyID()
            GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID),
                              nil, MemoryLayout<EventHotKeyID>.size, nil, &id)
            let pressed = id.id
            DispatchQueue.main.async {
                guard let action = ShortcutAction.allCases.first(where: { $0.id == pressed }) else { return }
                HotKeys.shared.onPress?(action)
            }
            return noErr
        }, 1, &spec, nil, &handler)
    }
}

/// The Amfora API key lives in the login Keychain, never in preferences.
enum Keychain {
    static let service = "net.solutionmax.capio"
    static let account = "amfora-api-key"
    private static var cached: String??

    static func read() -> String? {
        // A snapshot run stays away from the real key: macOS may ask for it, and nobody is there to answer.
        if Prefs.dataDir != nil { return nil }
        if let cached { return cached }
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                                    kSecAttrAccount as String: account, kSecReturnData as String: true]
        var out: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &out)
        let value = status == errSecSuccess ? (out as? Data).flatMap { String(data: $0, encoding: .utf8) } : nil
        if status != errSecSuccess && status != errSecItemNotFound { log.error("keychain read failed: \(status)") }
        cached = .some(value)
        return value
    }

    @discardableResult
    static func save(_ key: String) -> Bool {
        let match: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                                    kSecAttrAccount as String: account]
        var status = SecItemUpdate(match as CFDictionary, [kSecValueData as String: Data(key.utf8)] as CFDictionary)
        if status == errSecItemNotFound {
            var item = match
            item[kSecValueData as String] = Data(key.utf8)
            item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
            status = SecItemAdd(item as CFDictionary, nil)
        }
        if status == errSecSuccess { cached = .some(key) } else { log.error("keychain save failed: \(status)") }
        return status == errSecSuccess
    }

    static func delete() {
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service,
                                    kSecAttrAccount as String: account]
        SecItemDelete(query as CFDictionary)
        cached = .some(nil)
    }
}

enum Prefs {
    /// A test run (CAPIO_DATA_DIR) has settings of its own, empty at every start. SwiftUI views read the same ones
    /// through `.defaultAppStorage(Prefs.defaults)`.
    static let defaults: UserDefaults = {
        let suite = "net.solutionmax.capio.testrun"
        guard dataDir != nil, let own = UserDefaults(suiteName: suite) else { return .standard }
        own.removePersistentDomain(forName: suite)
        return own
    }()
    /// Shown as the example in Settings; there is no built in server, everyone names their own Amfora.
    static let serverExample = "https://files.example.net"

    static var server: String {
        get { defaults.string(forKey: "server") ?? "" }
        set { defaults.set(newValue, forKey: "server") }
    }

    /// "Always create an external link". Off: a capture stays on this Mac until you ask for a link.
    static var uploadEnabled: Bool {
        get { defaults.bool(forKey: "upload") }
        set { defaults.set(newValue, forKey: "upload") }
    }

    /// 0.4 sent every capture to Amfora; from 0.5 that is a choice. Turns it off once, after that it is yours.
    static func migrate() {
        guard !defaults.bool(forKey: "migrated05") else { return }
        defaults.set(false, forKey: "upload")
        defaults.set(true, forKey: "migrated05")
    }

    static var shortcuts: ShortcutSet {
        get { ShortcutSet(stored: (defaults.dictionary(forKey: "shortcuts") ?? [:]).compactMapValues { $0 as? String }) }
        set { defaults.set(newValue.stored, forKey: "shortcuts") }
    }

    /// Keys shared with `@AppStorage` in the settings panes.
    enum Key {
        static let screenshotSound = "screenshotSound"
        static let drawColor = "drawColor"
        static let micOn = "micOn"
        static let camOn = "camOn"
        static let clickRings = "clickRings"
        static let viewerLinks = "viewerLinks"
        static let imageFormat = "imageFormat"
        static let imageSize = "imageSize"
        static let videoSize = "videoSize"
        static let videoRate = "videoRate"
        static let gifWidth = "gifWidth"
        static let gifRate = "gifRate"
        static let autoCheck = "autoCheck"
        static let autoInstall = "autoInstall"
        // 0.8.0
        /// "off", "" (system default) or an AVCaptureDevice uniqueID.
        static let micDevice = "micDevice"
        /// "off", "all" or "app".
        static let systemAudio = "systemAudio"
        /// Bundle identifier of the app whose sound is recorded when systemAudio is "app".
        static let systemAudioApp = "systemAudioApp"
        /// Seconds to count down before a screencast or GIF starts: 0, 3, 5 or 10.
        static let countdown = "countdown"
        static let windowShadow = "windowShadow"
        // 0.9.5
        /// "" (system default) or an AVCaptureDevice uniqueID.
        static let camDevice = "camDevice"
        /// "Remember the clipboard": off until switched on.
        static let clipOn = "clipOn"
        static let clipKeep = "clipKeep"
        /// Days an item stays in the clipboard history; 0 is for ever.
        static let clipDays = "clipDays"
        /// Paste a picked item right away (on unless switched off), or only put it on the clipboard.
        static let clipPaste = "clipPaste"
        static let clipSkipSecrets = "clipSkipSecrets"
        // 1.0
        /// `AccentChoice`, `LookChoice` and `DimChoice` by name.
        static let accent = "accent"
        static let look = "look"
        static let dim = "dim"
        /// The colour per drawing tool (`ToolInks.stored`) and the colours the user mixed.
        static let inks = "inks"
        static let ownInks = "ownInks"
        /// Webcam bubble: shape ("circle", "soft", "tall"), width in points, room blurred, picture mirrored.
        static let camShape = "camShape"
        static let camSize = "camSize"
        static let camBlur = "camBlur"
        static let camMirror = "camMirror"
        /// The card with a new capture at the top right (on unless switched off).
        static let showCard = "showCard"
        // 1.1
        /// `PrivateChoice` and `CoverChoice` by name.
        static let privateDetails = "privateDetails"
        static let covers = "covers"
        /// `BackgroundChoice` as JSON: the last one behind a screenshot.
        static let background = "background"
        /// `LastAreas`: the last area of every screen.
        static let lastAreas = "lastAreas"
        /// Copied text keeps its lines (on unless switched off).
        static let keepLines = "keepLines"
        /// Videos go closer to where you click.
        static let autoZoom = "autoZoom"
        /// `KeysChoice` by name.
        static let showKeys = "showKeys"
    }

    /// Updates: look when Capio starts and once a day (on until switched off), and ask before installing (until switched on).
    static var autoCheck: Bool { defaults.object(forKey: Key.autoCheck) as? Bool ?? true }
    static var autoInstall: Bool { defaults.bool(forKey: Key.autoInstall) }
    static var lastUpdateCheck: Date? {
        get { defaults.object(forKey: "lastUpdateCheck") as? Date }
        set { defaults.set(newValue, forKey: "lastUpdateCheck") }
    }
    /// The version the user chose Skip This Version for; the one after it is offered again.
    static var skippedVersion: String? {
        get { defaults.string(forKey: "skippedVersion") }
        set { defaults.set(newValue, forKey: "skippedVersion") }
    }

    // Nothing stored means what Capio always did: PNG at Retina, video as large as the area at 30.
    static var imageFormat: ImageFormat { defaults.string(forKey: Key.imageFormat).flatMap(ImageFormat.init) ?? .png }
    static var imageSize: ImageSize { defaults.string(forKey: Key.imageSize).flatMap(ImageSize.init) ?? .retina }
    /// Window screenshot with the macOS shadow and see through corners (on unless switched off).
    static var windowShadow: Bool { defaults.object(forKey: Key.windowShadow) as? Bool ?? true }
    static var videoSize: VideoSize { defaults.string(forKey: Key.videoSize).flatMap(VideoSize.init) ?? .original }
    static var videoRate: Int { Quality.choice(defaults.integer(forKey: Key.videoRate), from: Quality.videoRates, fallback: Quality.defaultVideoRate) }
    static var gifWidth: Int { Quality.choice(defaults.integer(forKey: Key.gifWidth), from: Quality.gifWidths, fallback: Quality.defaultGIFWidth) }
    static var gifRate: Int { Quality.choice(defaults.integer(forKey: Key.gifRate), from: Quality.gifRates, fallback: Quality.defaultGIFRate) }

    static var screenshotSound: Bool { defaults.bool(forKey: Key.screenshotSound) }
    /// Off until the viewer runs next to Amfora; a /v/ link without it leads nowhere.
    static var viewerLinks: Bool { defaults.bool(forKey: Key.viewerLinks) }
    static var clickRings: Bool { defaults.object(forKey: Key.clickRings) as? Bool ?? true }

    /// The colour a new drawing starts with; a stale index falls back to the first.
    static var drawColor: RGBA {
        let i = defaults.integer(forKey: Key.drawColor)
        return Palette.all.indices.contains(i) ? Palette.all[i].color : Palette.all[0].color
    }

    /// Snapshot runs keep their files apart from the real ones.
    static let dataDir = ProcessInfo.processInfo.environment["CAPIO_DATA_DIR"].map { URL(fileURLWithPath: $0, isDirectory: true) }

    // Limit: records keep only a file name, so captures made before a folder change are looked up in the new folder.
    static var folder: URL {
        get {
            if let dataDir { return dataDir.appendingPathComponent("Captures", isDirectory: true) }
            if let p = defaults.string(forKey: "folder") { return URL(fileURLWithPath: p, isDirectory: true) }
            return standardFolder
        }
        set { defaults.set(newValue.path, forKey: "folder") }
    }

    /// Until another folder is chosen.
    static let standardFolder = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Capio", isDirectory: true)

    static var folderDisplay: String {
        (folder.path as NSString).abbreviatingWithTildeInPath
    }

    /// The Amfora behind the saved key, whether or not every capture goes there.
    static var amfora: AmforaConfig? {
        guard let key = Keychain.read() else { return nil }
        return AmforaConfig(address: server, key: key)
    }

    static var historyURL: URL {
        if let dataDir { return dataDir.appendingPathComponent("history.json") }
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("Capio", isDirectory: true).appendingPathComponent("history.json")
    }

    /// The clipboard history, next to the capture history.
    static var clipboardURL: URL { historyURL.deletingLastPathComponent().appendingPathComponent("clipboard.json") }
}

enum Sounds {
    /// The system's own screenshot sound; quiet when the file is not there.
    @MainActor private static let sound: NSSound? = {
        let path = "/System/Library/Components/CoreAudio.component/Contents/SharedSupport/SystemSounds/system/Screen Capture.aif"
        return NSSound(contentsOfFile: path, byReference: true) ?? NSSound(named: "Tink")
    }()

    /// Kept in a static so it is not released halfway through playing.
    @MainActor static func shutter() {
        guard let sound else { return }
        if sound.isPlaying { sound.stop() }
        sound.play()
    }
}

enum Clipboard {
    /// The pasteboard's change count after Capio's own last copy, so the clipboard history can name Capio as the source.
    private(set) static var ownChange = -1
    /// When what Capio copied last was taken.
    private static var ownTime: TimeInterval = 0
    /// Scenes have one of their own: they never touch what the user of that Mac copied.
    static let board = CommandLine.arguments.contains("--scenes") ? NSPasteboard(name: NSPasteboard.Name("net.solutionmax.capio.scenes")) : .general

    /// The picture itself plus the file's own bytes, so an app that takes PNG or JPEG gets exactly what was saved.
    /// With a `turn` something that was copied after that moment stays.
    static func copyImage(data: Data, format: ImageFormat, image: NSImage, turn: CopyTurn? = nil) {
        guard turn?.mayCopy(change: board.changeCount, own: ownChange, ownTime: ownTime) != false else { return }
        let type: NSPasteboard.PasteboardType = format == .png ? .png : NSPasteboard.PasteboardType(UTType.jpeg.identifier)
        let pb = board
        pb.clearContents()
        pb.writeObjects([image])
        pb.addTypes([type], owner: nil)
        pb.setData(data, forType: type)
        ownChange = pb.changeCount
        ownTime = turn?.time ?? now
    }

    static func copyText(_ s: String) {
        let pb = board
        pb.clearContents()
        pb.setString(s, forType: .string)
        ownChange = pb.changeCount
        ownTime = now
    }

    private static var now: TimeInterval { ProcessInfo.processInfo.systemUptime }
    /// For a picture that is taken now and copied a moment later.
    static var turn: CopyTurn { CopyTurn(change: board.changeCount, time: now) }

    /// Empty again, but only when what Capio copied last is still on it.
    static func clearOwn() {
        let pb = board
        guard pb.changeCount == ownChange else { return }
        pb.clearContents()
    }

    static func copyFile(_ url: URL) {
        let pb = board
        pb.clearContents()
        pb.writeObjects([url as NSURL])
        ownChange = pb.changeCount
        ownTime = now
    }
}

// MARK: 0.8.0 recording choices

extension Prefs {
    /// The microphone for a screencast. Before 0.8 this was the toggle `micOn`; read from that until a choice is stored.
    static var micChoice: MicChoice {
        get { MicChoice.resolve(stored: defaults.string(forKey: Key.micDevice), legacyMicOn: defaults.object(forKey: Key.micOn) as? Bool) }
        set { defaults.set(newValue.stored, forKey: Key.micDevice) }
    }

    static var systemAudio: SystemAudio { SystemAudio(stored: defaults.string(forKey: Key.systemAudio)) }

    /// Bundle ID of the one app whose sound is recorded; empty when none is chosen yet.
    static var systemAudioApp: String { defaults.string(forKey: Key.systemAudioApp) ?? "" }

    static var countdown: Int {
        get { Countdown.value(stored: defaults.object(forKey: Key.countdown) as? Int) }
        set { defaults.set(newValue, forKey: Key.countdown) }
    }

    static var camOn: Bool { defaults.bool(forKey: Key.camOn) }
}

// MARK: 0.9.5 camera choice and clipboard history

extension Prefs {
    /// The camera for the webcam bubble: "" for the system default, or one camera's unique ID.
    static var camDevice: String {
        get { defaults.string(forKey: Key.camDevice) ?? "" }
        set { defaults.set(newValue, forKey: Key.camDevice) }
    }

    static var clipOn: Bool { defaults.bool(forKey: Key.clipOn) }
    static var clipKeep: Int { ClipRules.keep(stored: defaults.object(forKey: Key.clipKeep) as? Int) }
    static var clipDays: Int { ClipRules.days(stored: defaults.object(forKey: Key.clipDays) as? Int) }
    static var clipPaste: Bool { defaults.object(forKey: Key.clipPaste) as? Bool ?? true }
    static var clipSkipSecrets: Bool { defaults.object(forKey: Key.clipSkipSecrets) as? Bool ?? true }
}

// MARK: 1.0 look and colours per tool

extension Prefs {
    static var accentChoice: AccentChoice { AccentChoice(stored: defaults.string(forKey: Key.accent)) }
    static var look: LookChoice { LookChoice(stored: defaults.string(forKey: Key.look)) }
    static var dim: DimChoice { DimChoice(stored: defaults.string(forKey: Key.dim)) }

    /// The colour each drawing tool has. Until one is chosen that is the drawing colour from before 1.0.
    static var inks: ToolInks {
        get {
            ToolInks(stored: (defaults.dictionary(forKey: Key.inks) ?? [:]).compactMapValues { $0 as? String },
                     own: defaults.stringArray(forKey: Key.ownInks) ?? [], legacy: drawColor)
        }
        set {
            defaults.set(newValue.stored, forKey: Key.inks)
            defaults.set(newValue.storedOwn, forKey: Key.ownInks)
        }
    }

    static var camBlur: Bool { defaults.bool(forKey: Key.camBlur) }
    static var camMirror: Bool { defaults.object(forKey: Key.camMirror) as? Bool ?? true }
    static var showCard: Bool { defaults.object(forKey: Key.showCard) as? Bool ?? true }
}

// MARK: 1.1

extension Prefs {
    static var privateDetails: PrivateChoice { PrivateChoice(stored: defaults.string(forKey: Key.privateDetails)) }
    static var covers: CoverChoice { CoverChoice(stored: defaults.string(forKey: Key.covers)) }
    static var background: BackgroundChoice {
        get { BackgroundChoice(data: defaults.data(forKey: Key.background)) ?? BackgroundChoice() }
        set { defaults.set(newValue.data, forKey: Key.background) }
    }
    static var keepLines: Bool { defaults.object(forKey: Key.keepLines) as? Bool ?? true }
    static var autoZoom: Bool { defaults.bool(forKey: Key.autoZoom) }
    static var showKeys: KeysChoice { KeysChoice(stored: defaults.string(forKey: Key.showKeys)) }
}
