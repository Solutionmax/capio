import AppKit
import AVFoundation
import CapioCore
import ImageIO

/// A capture floating above everything, to compare or keep in view: a picture, a GIF or a video that goes round.
final class PinWindow: NSPanel {
    private static var open: [PinWindow] = []

    /// `place`: where it comes from on the screen (Cocoa), such as the card. It does not take the keyboard until you click it.
    static func show(_ file: URL, kind: CaptureKind, from place: CGRect? = nil) {
        Task {
            guard let content = await PinContent.load(file, kind: kind) else {
                Toast.shared.showError("Could not pin it", detail: "The file was moved or deleted in Finder.")
                return
            }
            let screen = NSScreen.screens.first { $0.frame.contains(NSEvent.mouseLocation) }?.visibleFrame ?? NSScreen.main?.visibleFrame ?? .zero
            let k = min(1, 480 / content.size.width, screen.height * 0.6 / content.size.height)
            let size = NSSize(width: (content.size.width * k).rounded(), height: (content.size.height * k).rounded())
            let n = CGFloat(open.count % 4)
            let frame = NSRect(x: screen.maxX - size.width - 60 - n * 34, y: max(screen.minY, screen.maxY - 90 - n * 40 - size.height), width: size.width, height: size.height)
            let w = PinWindow(content, frame: frame)
            open.append(w)
            w.come(from: place)
        }
    }

    private let picture: NSImage?
    private var looper: AVPlayerLooper?
    private let closeButton = NSButton()
    private static let radius: CGFloat = 18, edge: CGFloat = 3

    private init(_ content: PinContent, frame: NSRect) {
        picture = content.picture
        super.init(contentRect: frame.insetBy(dx: -Self.edge, dy: -Self.edge), styleMask: [.borderless, .resizable, .nonactivatingPanel], backing: .buffered, defer: false)
        level = .floating
        isMovableByWindowBackground = true
        hasShadow = true
        backgroundColor = .clear
        isOpaque = false
        isReleasedWhenClosed = false
        hidesOnDeactivate = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        contentAspectRatio = self.frame.size
        minSize = NSSize(width: 90, height: 60)
        let sheet = PinSheet(frame: NSRect(origin: .zero, size: self.frame.size))
        sheet.wantsLayer = true
        sheet.layer?.backgroundColor = CGColor(gray: 1, alpha: 1)
        sheet.layer?.cornerRadius = Self.radius + Self.edge
        sheet.layer?.masksToBounds = true
        let inside = inner(content, frame: sheet.bounds.insetBy(dx: Self.edge, dy: Self.edge))
        inside.autoresizingMask = [.width, .height]
        inside.wantsLayer = true
        inside.layer?.cornerRadius = Self.radius
        inside.layer?.masksToBounds = true
        sheet.addSubview(inside)
        addClose(to: sheet)
        contentView = sheet
        setAccessibilityLabel("Pinned capture")
        let menu = NSMenu()
        if picture != nil { menu.addItem(withTitle: "Copy", action: #selector(copyPicture), keyEquivalent: "c").target = self }
        menu.addItem(withTitle: "Close", action: #selector(closePin), keyEquivalent: "w").target = self
        sheet.menu = menu
    }

    private func inner(_ content: PinContent, frame: NSRect) -> NSView {
        if let url = content.video {
            let view = NSView(frame: frame), player = AVQueuePlayer()
            player.isMuted = true
            looper = AVPlayerLooper(player: player, templateItem: AVPlayerItem(url: url))
            let layer = AVPlayerLayer(player: player)
            layer.videoGravity = .resizeAspect
            view.layer = layer
            player.play()
            return view
        }
        let view = NSImageView(frame: frame)
        view.image = content.picture
        view.animates = true
        view.imageScaling = .scaleProportionallyUpOrDown
        view.toolTip = "Drag to move · double click or Esc to close · right click for more"
        return view
    }

    private func addClose(to sheet: PinSheet) {
        closeButton.frame = NSRect(x: sheet.bounds.maxX - 40, y: sheet.bounds.maxY - 40, width: 32, height: 32)
        closeButton.autoresizingMask = [.minXMargin, .minYMargin]
        closeButton.isBordered = false
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")?.withSymbolConfiguration(.init(pointSize: 12, weight: .bold))
        closeButton.contentTintColor = .white
        closeButton.wantsLayer = true
        closeButton.layer?.backgroundColor = CGColor(srgbRed: 12 / 255, green: 18 / 255, blue: 25 / 255, alpha: 0.8)
        closeButton.layer?.cornerRadius = 16
        closeButton.target = self
        closeButton.action = #selector(closePin)
        closeButton.toolTip = "Close"
        closeButton.alphaValue = 0
        sheet.onHover = { [weak self] on in self?.closeButton.animator().alphaValue = on ? 1 : 0 }
        sheet.addSubview(closeButton)
    }

    private func come(from place: CGRect?) {
        let to = frame
        if let place, !Theme.isCalm {
            let h = place.width * to.height / to.width
            setFrame(NSRect(x: place.minX, y: place.maxY - h, width: place.width, height: h), display: true)
        } else { alphaValue = 0 }
        orderFrontRegardless()
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = Theme.isCalm ? 0.12 : 0.42
            ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.3, 1.25, 0.5, 1)
            animator().setFrame(to, display: true)
            animator().alphaValue = 1
        }
    }

    override var canBecomeKey: Bool { true }

    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 { closePin() } else { super.mouseDown(with: event) }
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 { closePin() } else { super.keyDown(with: event) }
    }

    @objc private func copyPicture() {
        guard let picture else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects([picture])
    }

    @objc private func closePin() {
        PinWindow.open.removeAll { $0 === self }
        looper?.disableLooping()
        NSAnimationContext.runAnimationGroup({ $0.duration = 0.16; animator().alphaValue = 0 }, completionHandler: { self.orderOut(nil) })
    }
}

/// What is in a pin, at the size it has on the screen.
private struct PinContent {
    let size: NSSize
    let picture: NSImage?
    let video: URL?

    @MainActor static func load(_ file: URL, kind: CaptureKind) async -> PinContent? {
        if kind == .screencast {
            guard let track = try? await AVURLAsset(url: file).loadTracks(withMediaType: .video).first,
                  let size = try? await track.load(.naturalSize), size.width > 0 else { return nil }
            return PinContent(size: size, picture: nil, video: file)
        }
        guard let src = CGImageSourceCreateWithURL(file as CFURL, nil), let cg = CGImageSourceCreateImageAtIndex(src, 0, nil) else { return nil }
        let scale = kind == .gif ? 1 : Exporter.scale(of: src) ?? NSScreen.main?.backingScaleFactor ?? 2
        // A GIF from its file, so it moves.
        let picture = (kind == .gif ? NSImage(contentsOf: file) : nil) ?? Exporter.nsImage(cg, scale: scale)
        return PinContent(size: NSSize(width: CGFloat(cg.width) / scale, height: CGFloat(cg.height) / scale), picture: picture, video: nil)
    }
}

/// Tells when the pointer is on it, for the close button.
private final class PinSheet: NSView {
    var onHover: ((Bool) -> Void)?

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { onHover?(true) }
    override func mouseExited(with event: NSEvent) { onHover?(false) }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}
