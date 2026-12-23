import AppKit
import CapioCore
import SwiftUI

/// Where the picture of the large view came from: a card in the overview, or the card after a capture.
struct LookHome {
    /// In Cocoa's screen coordinates; asked again when it goes back. Nil: it comes out of nothing.
    var place: () -> CGRect?
    /// Where a copy with new marks goes to; nil: back to `place`.
    var copyPlace: (CGSize) -> CGRect? = { _ in nil }
    var trim: (CaptureRecord) -> Void = { _ in }
    var delete: (CaptureRecord) -> Void
    /// The large view is gone.
    var onClose: () -> Void = {}
}

/// A capture large over a dark veil: draw on a picture, scroll a long one, play a video.
@MainActor
final class Look: NSObject {
    private(set) static var current: Look?

    let model: LookModel
    let panel = GlassPanel(level: NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1), takesKeys: true)
    private(set) var picture: LookPicture?
    let root = LookRoot()
    private let library: Library
    private let home: LookHome
    private let screen: NSScreen
    /// The app in front when it opened; another one coming forward means the user went on.
    private let front = NSWorkspace.shared.frontmostApplication?.processIdentifier
    private var isLeaving = false
    private var isSaving = false
    /// The picture small, for a background made of it.
    var small: CGImage?
    var screenSize: CGSize { screen.frame.size }
    /// Offers to cover what is private in the picture.
    private(set) var pill: HidePill?

    /// False, with the reason on screen, when the file cannot be shown.
    @discardableResult
    static func open(_ r: CaptureRecord, library: Library, home: LookHome, on screen: NSScreen? = nil) -> Bool {
        guard leave(), let screen = screen ?? NSScreen.main else { return false }
        let url = library.url(for: r)
        guard let content = content(of: r, url: url) else {
            Toast.shared.showError("Could not open the \(r.kind.title.lowercased() == "gif" ? "GIF" : r.kind.title.lowercased())",
                                   detail: "It was moved or deleted in Finder, or it cannot be read.")
            return false
        }
        current = Look(r, content: content, url: url, library: library, home: home, screen: screen)
        return true
    }

    /// Closes it before something else starts. False when there are marks that are not saved: then it asks first.
    @discardableResult
    static func leave() -> Bool {
        guard let look = current else { return true }
        if look.model.hasUnsaved { look.model.asks = true; return false }
        look.finish()
        return true
    }

    private enum Content { case picture(CGSize, CGFloat), movie }

    /// Only the head of the file: how large it is and how dense.
    private static func content(of r: CaptureRecord, url: URL) -> Content? {
        guard r.kind == .screenshot else { return FileManager.default.isReadableFile(atPath: url.path) ? .movie : nil }
        guard let src = CGImageSourceCreateWithURL(url as CFURL, nil),
              let info = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any],
              let w = info[kCGImagePropertyPixelWidth] as? CGFloat, let h = info[kCGImagePropertyPixelHeight] as? CGFloat, w > 0, h > 0 else { return nil }
        return .picture(CGSize(width: w, height: h), Exporter.scale(of: src) ?? NSScreen.main?.backingScaleFactor ?? 2)
    }

    private init(_ r: CaptureRecord, content: Content, url: URL, library: Library, home: LookHome, screen: NSScreen) {
        self.library = library
        self.home = home
        self.screen = screen
        model = LookModel(record: r, url: url)
        super.init()
        var size = CGSize(width: max(r.pixelWidth, 1), height: max(r.pixelHeight, 1)), isLong = false
        // What the card shows is there already: that flies while the file is read.
        let small = Thumbnails.ready(r, url: url, width: ShelfPlan.width(of: r), height: ShelfPlan.face)?.cgImage(forProposedRect: nil, context: nil, hints: nil)
        switch content {
        case .picture(let pixels, let scale):
            let p = LookPicture(pixels: pixels, scale: scale, small: small, tools: model.tools)
            p.onChange = { [weak self] in self?.marksChanged() }
            picture = p
            size = p.size
            isLong = r.isLong
            root.show(p)
            read(url, into: p)
        case .movie:
            let k = screen.backingScaleFactor
            // A GIF is made small; a video has the pixels of the screen it was made on.
            if r.kind == .screencast { size = CGSize(width: size.width / k, height: size.height / k) }
            if r.kind == .gif { root.show(NSHostingView(rootView: GIFView(url: url)), still: small) }
            else { root.show(NSHostingView(rootView: PlayerLayerView(player: model.player.start(url))), still: small) }
        }
        let target = LookPlace.frame(picture: size, isLong: isLong, in: screen.frame.size)
        wire()
        appear(target)
    }

    /// Reading a 5K picture takes a moment: off the main thread, the small one flies meanwhile.
    private func read(_ url: URL, into p: LookPicture) {
        Task { [weak self, weak p] in
            let full = await Task.detached(priority: .userInitiated) { () -> CGImage? in
                guard let src = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
                return CGImageSourceCreateImageAtIndex(src, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary)
            }.value
            if let full { p?.show(full); self?.pictureIsRead(full); self?.findPrivate(); self?.onRead?() }
        }
    }

    /// Only an offer, also with Hide at once: opening a picture does not change it.
    private func findPrivate() {
        guard Prefs.privateDetails != .off, !isLeaving, let picture, let image = picture.image else { return }
        picture.reader.onRead = { [weak self] in self?.offerToHide() }
        picture.reader.start(image, scale: picture.scale)
    }

    /// When it is read and the picture has arrived, whichever is last.
    private func offerToHide() {
        guard !isLeaving, let picture, picture.isLive, let found = picture.reader.result?.details, !found.isEmpty, pill == nil else { return }
        picture.hide.look(found)
        let pill = HidePill(picture.hide, level: NSWindow.Level(rawValue: panel.level.rawValue + 1)) { [weak picture] in picture?.hidePrivate() }
        self.pill = pill
        placePill()
    }

    /// At the corner of the picture, or of its background.
    func placePill(glides: Bool = false) {
        let at = root.target
        pill?.show(at: at, tag: CGRect(x: at.minX, y: at.minY - 40, width: 0, height: 28), screen: screen.frame, glides: glides)
    }

    /// The picture itself is there (scenes and the snapshot run wait for it).
    var onRead: (() -> Void)?

    private func wire() {
        model.onCopy = { [weak self] in self?.copyPicture() }
        model.onDelete = { [weak self] in self?.delete() }
        model.onDone = { [weak self] in self?.done() }
        model.onDiscard = { [weak self] in self?.close() }
        model.onTrim = { [weak self] in self.map { $0.finish(); $0.home.trim($0.model.record) } }
        model.background.onChange = { [weak self] in self?.backgroundChanged() }
        root.onKey = { [weak self] in self?.handle($0) ?? false }
        root.onVeil = { [weak self] in self?.cancel() }
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(appCameForward), name: NSWorkspace.didActivateApplicationNotification, object: nil)
    }

    private func appear(_ target: CGRect) {
        panel.setAccessibilityLabel(CaptureNaming.title(model.record))
        panel.contentView = root
        // The snapshot run draws off the screen.
        panel.setFrame(Backdrop.isFlat ? screen.frame.offsetBy(dx: -20_000, dy: 0) : screen.frame, display: false)
        let from = home.place().map(inView)
        root.place(from: from ?? target.insetBy(dx: target.width * 0.06, dy: target.height * 0.06), radius: from == nil ? 18 : 20, to: target, pods: NSHostingView(rootView: LookPods(model: model)))
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(root)
        root.fly(to: target, radius: 18, veil: 0.6) { [weak self] in
            self?.picture?.isLive = true
            self?.offerToHide()
        }
    }

    /// From Cocoa's screen coordinates to the view, top left origin.
    private func inView(_ r: CGRect) -> CGRect { CGRect(x: r.minX - screen.frame.minX, y: screen.frame.maxY - r.maxY, width: r.width, height: r.height) }

    private func marksChanged() {
        model.hasMarks = picture?.hasMarks ?? false
        model.isCopied = false
    }

    @objc private func appCameForward(_ n: Notification) {
        guard let app = n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication,
              app.processIdentifier != front, app.processIdentifier != ProcessInfo.processInfo.processIdentifier else { return }
        cancel()
    }

    // MARK: keys

    private func handle(_ e: NSEvent) -> Bool {
        let tools = model.tools, chars = (e.charactersIgnoringModifiers ?? "").lowercased(), isCommand = e.modifierFlags.contains(.command)
        if model.asks { return answer(e, chars, isCommand) }
        switch e.keyCode {
        case 53:
            if tools.showsColours { tools.showsColours = false }
            else if let hide = picture?.hide, hide.showsMenu { hide.showsMenu = false }
            else if model.background.showsPanel { model.background.close() } else { cancel() }
        case 36, 76: done()
        case 49: if picture == nil { model.player.toggle() } else { cancel() }
        case 51, 117: guard isCommand || e.keyCode == 117 else { return false }; delete()
        case 123, 124, 125, 126: arrow(e)
        case 116: picture?.scroll(by: -root.target.height * 0.9)
        case 121: picture?.scroll(by: root.target.height * 0.9)
        default: return letter(chars, isCommand)
        }
        return true
    }

    private func answer(_ e: NSEvent, _ chars: String, _ isCommand: Bool) -> Bool {
        switch e.keyCode {
        case 53, 36, 76: model.asks = false
        default:
            guard isCommand, chars == "d" else { return true }
            close()
        }
        return true
    }

    private func letter(_ chars: String, _ isCommand: Bool) -> Bool {
        let tools = model.tools
        if isCommand {
            switch chars {
            case "c": copyPicture()
            case "z" where picture != nil: tools.undo()
            case "s" where picture != nil: done()
            case "w": cancel()
            default: return false
            }
            return true
        }
        guard let picture else { return false }
        if picture.hide.pressed(chars, marks: picture.annotations.count) { return true }
        if chars == "g" { model.background.toggle() } else if chars == "c" { tools.showsColours.toggle() } else if let t = Tool.forKey(chars) { tools.toggle(t) }
        else if let n = Int(chars), (1...Palette.all.count).contains(n) { tools.set(Palette.all[n - 1].color) } else { return false }
        return true
    }

    /// Through the colours while their panel is open, along a long picture, through a video.
    private func arrow(_ e: NSEvent) {
        let units: [UInt16: CGVector] = [123: CGVector(dx: -1, dy: 0), 124: CGVector(dx: 1, dy: 0), 125: CGVector(dx: 0, dy: 1), 126: CGVector(dx: 0, dy: -1)]
        guard let unit = units[e.keyCode] else { return }
        if model.tools.showsColours { model.tools.nudge(unit, hue: e.modifierFlags.contains(.shift)) }
        else if let picture { picture.scroll(by: unit.dy * 60) } else { model.player.step(unit.dx * (e.modifierFlags.contains(.shift) ? 5 : 1)) }
    }

    // MARK: what the buttons do

    /// The picture with its marks, or the file of a recording.
    private func copyPicture() {
        guard let picture else { Clipboard.copyFile(model.url); model.tick(); return }
        let scale = picture.scale, format = Prefs.imageFormat, size = Prefs.imageSize
        Task { [weak self, weak model] in
            guard let out = await self?.exported() else { return }
            let made = await Task.detached(priority: .userInitiated) { () -> (Data, CGImage, CGFloat)? in
                let sized = Exporter.sized(out, scale: scale, size: size)
                return Exporter.data(sized.image, scale: sized.scale, format: format).map { ($0, sized.image, sized.scale) }
            }.value
            guard let (data, image, outScale) = made else {
                Toast.shared.showError("Could not copy the picture", detail: "The marks could not be added. The original is unchanged.")
                return
            }
            Clipboard.copyImage(data: data, format: format, image: Exporter.nsImage(image, scale: outScale))
            model?.isCopied = true
            model?.tick()
        }
    }

    /// Return: a picture with marks or a background becomes a new screenshot next to the original; without it only closes.
    private func done() {
        guard let picture, model.hasChanges else { close(); return }
        guard !isSaving else { return }
        isSaving = true
        Task {
            let made = await exported()
            isSaving = false
            guard let out = made else {
                Toast.shared.showError("Could not save the picture", detail: "The marks or the background could not be added. The original is unchanged.")
                return
            }
            library.saveScreenshot(out, scale: picture.scale)
            close(to: home.copyPlace(CGSize(width: out.width, height: out.height)))
        }
    }

    /// Esc, or a click next to the picture. Marks are not thrown away unasked.
    func cancel() {
        if model.hasUnsaved { model.asks = true } else { close() }
    }

    private func delete() {
        guard !isLeaving else { return }
        isLeaving = true
        pill?.close()
        root.fade { [weak self] in
            guard let self else { return }
            self.finish()
            self.home.delete(self.model.record)
        }
    }

    /// Back to where it came from, without the marks that were not saved.
    private func close(to place: CGRect? = nil) {
        guard !isLeaving else { return }
        isLeaving = true
        model.asks = false
        model.tools.showsColours = false
        model.isGone = true
        picture?.isLive = false
        pill?.close()
        if place == nil { picture?.demo([]); picture?.hide.reset(); root.dropBackground() }
        picture?.scrollToTop()
        guard let back = place ?? home.place() else { root.fade { [weak self] in self?.finish() }; return }
        root.fly(to: inView(back), radius: 20, veil: 0, response: 0.4, damping: 0.84) { [weak self] in self?.finish() }
    }

    /// Off the screen, now.
    private func finish() {
        guard Self.current === self else { return }
        Self.current = nil
        isLeaving = true
        pill?.close()
        picture?.reader.drop()
        NSWorkspace.shared.notificationCenter.removeObserver(self)
        model.tools.showsColours = false
        model.player.stop()
        root.stop()
        NSCursor.arrow.set()
        panel.orderOut(nil)
        home.onClose()
    }
}
