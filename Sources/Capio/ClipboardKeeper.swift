import AppKit
import ApplicationServices
import CapioCore
import ImageIO

/// The clipboard history: while "Remember the clipboard" is on it keeps what is copied (text and pictures), and its
/// shortcut opens the list at the mouse. A picked item goes back on the clipboard and is pasted into the app the user
/// was in. Everything stays on this Mac.
@MainActor
final class ClipboardKeeper {
    static let shared = ClipboardKeeper()

    private lazy var store = ClipStore(indexURL: Prefs.clipboardURL)
    private var timer: Timer?
    private var lastChange = NSPasteboard.general.changeCount
    /// The list while it is open.
    private(set) var panel: ClipboardPanel?
    /// The app that had the keyboard when the list opened: the paste goes there.
    private var target: NSRunningApplication?
    /// Small pictures for the rows, by file name.
    private let pictures: NSCache<NSString, NSImage> = {
        let cache = NSCache<NSString, NSImage>()
        cache.countLimit = 30
        return cache
    }()
    /// The last copy that was skipped as a password, as a digest: for a few seconds it is skipped again when it comes
    /// back unmarked.
    private var lastSecret: (digest: String, at: Date)?
    /// Held while remembering: macOS slows the timers of an app without windows (App Nap), and a slow look misses the
    /// password mark.
    private var awake: NSObjectProtocol?
    /// macOS has no notice for a new copy, so Capio looks. Ten times a second: apps that share the clipboard with
    /// another computer (AnyDesk, measured) write a copy again within 70 to 300 ms, without the password mark.
    /// Limit: a rewrite faster than this still hides the mark, and the copy is then remembered.
    private static let interval: TimeInterval = 0.1

    var items: [ClipItem] { store.items }

    /// Starts or stops remembering: at launch and after a change in Settings. `on` is for the check run.
    func apply(on: Bool = Prefs.clipOn) {
        timer?.invalidate()
        timer = nil
        if let awake { ProcessInfo.processInfo.endActivity(awake) }
        awake = nil
        let refused = HotKeys.shared.apply(Prefs.shortcuts)
        guard on else { closePanel(); return }
        // Not in a check run: that has no keys of its own.
        if refused.contains(.clipboard), Prefs.dataDir == nil {
            Toast.shared.showError("The clipboard list has no shortcut",
                                   detail: "\(Prefs.shortcuts[.clipboard]?.display ?? "Its shortcut") is taken by another app. Choose other keys in Settings, Shortcuts.")
        }
        trim()
        // What is on the clipboard now was copied before the switch went on: it is not remembered.
        lastChange = NSPasteboard.general.changeCount
        // The Mac may still go to sleep by itself; only App Nap is held off.
        awake = ProcessInfo.processInfo.beginActivity(options: .userInitiatedAllowingIdleSystemSleep, reason: "Clipboard history")
        let timer = Timer(timeInterval: Self.interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.poll() }
        }
        timer.tolerance = Self.interval / 4
        // Common modes: it also runs while a menu is open or a window is dragged.
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    /// Keep and for, after a change in Settings or before the list opens.
    func trim() {
        guard !store.items.isEmpty else { return }
        commit { try store.trim(keep: Prefs.clipKeep, days: Prefs.clipDays) }
    }

    func clear(pinned: Bool = true) {
        commit { try store.clear(pinned: pinned) }
        pictures.removeAllObjects()
    }

    /// One row gone, with its files and its small picture.
    func remove(_ item: ClipItem) {
        commit { try store.remove(id: item.id) }
        if let name = item.image { pictures.removeObject(forKey: name as NSString) }
    }

    // MARK: remembering

    /// Looks whether something new was copied. Also called by the check run, right after its own copy.
    func poll() {
        let pb = NSPasteboard.general
        guard pb.changeCount != lastChange else { return }
        lastChange = pb.changeCount
        let front = NSWorkspace.shared.frontmostApplication
        if lastChange == Clipboard.ownChange { remember(pb, app: "Capio", id: nil) } else { remember(pb, app: front?.localizedName ?? "", id: front?.bundleIdentifier) }
    }

    private func remember(_ pb: NSPasteboard, app: String, id appID: String?) {
        let types = pb.types ?? []
        let copied = pb.string(forType: .string).map { ClipRules.digest(Data($0.utf8)) }
        if Prefs.clipSkipSecrets, ClipRules.isSecret(types: types.map(\.rawValue)) {
            lastSecret = copied.map { ($0, Date()) }
            return
        }
        if Prefs.clipSkipSecrets, ClipRules.isSecretEcho(copied, of: lastSecret, now: Date()) { return }
        // Files are not remembered: next to the file Finder puts its name and icon on the clipboard, and that is not
        // what was copied.
        if types.contains(.fileURL) { return }
        let id = UUID()
        if let text = pb.string(forType: .string), !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            // The formatting, when the app gave it: pasted back with the text, left out for plain text.
            let rich = [(NSPasteboard.PasteboardType.rtf, "rtf"), (.html, "html")].lazy
                .compactMap { type, ext in pb.data(forType: type).map { (name: "\(id).\(ext)", type: type.rawValue, data: $0) } }
                .first { $0.data.count <= ClipRules.maxBytes }
            guard let made = ClipRules.textItem(id: id, text, rich: rich.map { ($0.name, $0.type) }, app: app, appID: appID, date: Date()) else { return }
            add(made.item, files: made.files.merging(rich.map { [$0.name: $0.data] } ?? [:]) { own, _ in own })
        } else if let png = pb.data(forType: .png) ?? Self.png(fromTIFF: pb.data(forType: .tiff)),
                  png.count <= ClipRules.maxBytes, let size = Self.pixelSize(png) {
            add(ClipItem(id: id, kind: .image, image: "\(id).png", app: app, appID: appID, date: Date(), pixelWidth: size.width,
                         pixelHeight: size.height, bytes: png.count, digest: ClipRules.digest(png)),
                files: ["\(id).png": png])
        }
    }

    /// A picture another app copies as TIFF only, as PNG. A TIFF is not packed, so it may be four times the limit;
    /// a bigger one is not even unpacked.
    /// Limit: the conversion runs on the main thread.
    private static func png(fromTIFF tiff: Data?) -> Data? {
        guard let tiff, tiff.count <= ClipRules.maxBytes * 4 else { return nil }
        return NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
    }

    /// Width and height from the file's header, without decoding the picture.
    private static func pixelSize(_ data: Data) -> (width: Int, height: Int)? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = info[kCGImagePropertyPixelWidth] as? Int, let height = info[kCGImagePropertyPixelHeight] as? Int else { return nil }
        return (width, height)
    }

    private func add(_ item: ClipItem, files: [String: Data]) {
        commit { try store.add(item, files: files, keep: Prefs.clipKeep, days: Prefs.clipDays) }
    }

    private func commit(_ change: () throws -> Void) {
        do { try change() } catch { log.error("clipboard history: \(error.localizedDescription)") }
        panel?.model.items = store.items
    }

    // MARK: the list

    func togglePanel() {
        if panel != nil { closePanel(); return }
        // Switched off a moment ago, with the key press still on its way.
        guard timer != nil else { return }
        trim()
        target = NSWorkspace.shared.frontmostApplication
        let model = ClipPanelModel(items: store.items, days: Prefs.clipDays, pastes: Prefs.clipPaste)
        model.picture = { [weak self] in self?.picture(for: $0) }
        model.preview = { [weak self] item in
            guard let url = item.image.flatMap({ self?.store.url(for: $0) }) else { return nil }
            // Not kept in memory: what is deleted from the history is gone.
            return await Thumbnails.picture(url, longSide: 900)
        }
        model.text = { [weak self] in self?.store.text(of: $0) ?? $0.text }
        model.onPick = { [weak self] item, plain in self?.pick(item, plain: plain) }
        model.onPin = { [weak self] item in
            guard let self else { return }
            self.commit { try self.store.setPinned(!item.pinned, id: item.id) }
        }
        model.onDelete = { [weak self] item in self?.remove(item) }
        model.onClose = { [weak self] in self?.closePanel() }
        let panel = ClipboardPanel(model: model)
        self.panel = panel
        panel.show()
    }

    func closePanel() {
        guard let open = panel else { return }
        panel = nil
        open.close()
    }

    /// The picture of a row, small: made by ImageIO without unpacking the whole file, and kept.
    func picture(for item: ClipItem) -> NSImage? {
        guard let name = item.image else { return nil }
        if let cached = pictures.object(forKey: name as NSString) { return cached }
        let options: [CFString: Any] = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: Self.thumbnailPixels]
        guard let source = CGImageSourceCreateWithURL(store.url(for: name) as CFURL, nil),
              let small = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { return nil }
        let image = NSImage(cgImage: small, size: NSSize(width: small.width, height: small.height))
        pictures.setObject(image, forKey: name as NSString)
        return image
    }

    /// The row shows 58 by 36 points; this covers it on a Retina screen.
    private static let thumbnailPixels = 160

    // MARK: picking

    /// Back on the clipboard, and pasted where the user was when Settings says so and macOS allows it.
    private func pick(_ item: ClipItem, plain: Bool) {
        closePanel()
        guard write(item, plain: plain) else {
            Toast.shared.showError("Could not paste", detail: "The picture is no longer in the clipboard history.")
            return
        }
        // A check run stops here: it must not type into whatever app is in front, or put up the macOS question.
        guard Prefs.clipPaste, Prefs.dataDir == nil else { return }
        guard AXIsProcessTrusted() else {
            askForAccessOnce()
            Toast.shared.showInfo("On the clipboard", detail: "Press ⌘V to paste. To paste right away, allow Capio in System Settings, Privacy & Security, Accessibility.")
            return
        }
        if let target, target != .current, !target.isActive { target.activate() }
        // A moment for the list to go and the app to have the keyboard again.
        pasteWhenInFront(target?.processIdentifier, after: 0.12, tries: 8)
    }

    /// Types ⌘V once the app the list was opened over is in front. If it is not within half a second, nothing is
    /// typed (it would land in another app) and the item stays on the clipboard.
    private func pasteWhenInFront(_ app: pid_t?, after delay: TimeInterval, tries: Int) {
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            if let app, NSWorkspace.shared.frontmostApplication?.processIdentifier == app {
                Self.postPaste()
            } else if tries > 1 {
                self?.pasteWhenInFront(app, after: 0.05, tries: tries - 1)
            } else {
                Toast.shared.showInfo("On the clipboard", detail: "Press ⌘V to paste.")
            }
        }
    }

    /// Puts an item on the clipboard; false when its picture is gone from disk (nothing changes then).
    @discardableResult
    func write(_ item: ClipItem, plain: Bool = false) -> Bool {
        let pb = NSPasteboard.general
        switch item.kind {
        case .text:
            let rich = plain ? nil : item.rich.flatMap { try? Data(contentsOf: store.url(for: $0)) }
            pb.clearContents()
            pb.setString(store.text(of: item), forType: .string)
            if let rich, let type = item.richType { pb.setData(rich, forType: NSPasteboard.PasteboardType(type)) }
        case .image:
            guard let name = item.image, let data = try? Data(contentsOf: store.url(for: name)), let picture = NSImage(data: data) else { return false }
            pb.clearContents()
            pb.writeObjects([picture])
            pb.addTypes([.png], owner: nil)
            pb.setData(data, forType: .png)
        }
        // The item is in the list already: this copy is not remembered again.
        lastChange = pb.changeCount
        return true
    }

    /// macOS shows its own question for Accessibility; once is enough, after that Settings and the notice say it.
    private func askForAccessOnce() {
        let key = "clipAskedAccessibility"
        guard !Prefs.defaults.bool(forKey: key) else { return }
        Prefs.defaults.set(true, forKey: key)
        AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary)
    }

    /// ⌘V to the app in front, as if typed.
    /// Limit: key 9 is V on QWERTY, QWERTZ and AZERTY; a layout like Dvorak needs the key looked up.
    private static func postPaste() {
        let source = CGEventSource(stateID: .combinedSessionState)
        for down in [true, false] {
            let event = CGEvent(keyboardEventSource: source, virtualKey: 9, keyDown: down)
            event?.flags = .maskCommand
            event?.post(tap: .cgSessionEventTap)
        }
    }
}
