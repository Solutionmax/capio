import AppKit
import CapioCore
import SwiftUI

/// Over the picture on the card: drag it into another app, or right click for the rest.
struct CardDrag: NSViewRepresentable {
    let model: Toast

    func makeNSView(context: Context) -> CardDragView { CardDragView(model: model) }
    func updateNSView(_ view: CardDragView, context: Context) {}
}

final class CardDragView: NSView, NSDraggingSource {
    private let model: Toast
    private var down: NSPoint?
    /// Picked up after this many points, so a click is not a drag.
    private static let slack: CGFloat = 5

    init(model: Toast) {
        self.model = model
        super.init(frame: .zero)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .openHand) }
    override func mouseDown(with event: NSEvent) { down = event.locationInWindow }
    override func mouseUp(with event: NSEvent) { down = nil }

    override func mouseDragged(with event: NSEvent) {
        guard let from = down, hypot(event.locationInWindow.x - from.x, event.locationInWindow.y - from.y) > Self.slack,
              let file = file, let picture = model.thumbnail else { return }
        down = nil
        let item = NSDraggingItem(pasteboardWriter: file as NSURL)
        let size = NSSize(width: 180, height: 180 * bounds.height / max(bounds.width, 1)), p = convert(event.locationInWindow, from: nil)
        item.setDraggingFrame(NSRect(x: p.x - size.width / 2, y: p.y - size.height / 2, width: size.width, height: size.height), contents: Self.sheet(picture, size: size))
        model.dragging = true
        beginDraggingSession(with: [item], event: event, source: self)
    }

    /// The saved file, as long as it is there.
    private var file: URL? {
        guard let r = model.record else { return nil }
        let url = Prefs.folder.appendingPathComponent(r.fileName)
        return FileManager.default.fileExists(atPath: url.path) ? url : nil
    }

    /// What hangs under the pointer: the picture with round corners and its white edge.
    private static func sheet(_ picture: NSImage, size: NSSize) -> NSImage {
        NSImage(size: size, flipped: false) { r in
            NSColor.white.setFill()
            NSBezierPath(roundedRect: r, xRadius: 16, yRadius: 16).fill()
            let inner = r.insetBy(dx: 2, dy: 2)
            NSBezierPath(roundedRect: inner, xRadius: 14, yRadius: 14).addClip()
            let k = max(inner.width / max(picture.size.width, 1), inner.height / max(picture.size.height, 1))
            let w = picture.size.width * k, h = picture.size.height * k
            picture.draw(in: NSRect(x: inner.midX - w / 2, y: inner.maxY - h, width: w, height: h))
            return true
        }
    }

    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation { .copy }

    func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) { model.dragging = false }

    // MARK: right click

    override func menu(for event: NSEvent) -> NSMenu? {
        guard let r = model.record else { return nil }
        let menu = NSMenu()
        func add(_ title: String, _ run: @escaping () -> Void) { menu.addItem(ClosureItem(title, run)) }
        if let file { add("Copy") { Clipboard.copyFile(file) } }
        add("Show in Finder") { [model] in model.actions.reveal(r) }
        if case .link(let link) = model.phase {
            menu.addItem(.separator())
            add("Open link") { if let url = URL(string: link) { NSWorkspace.shared.open(url) } }
            add("Copy link again") { Clipboard.copyText(link) }
            add("Delete link") { [model] in model.actions.deleteLink(r) }
        }
        return menu
    }
}

/// A menu item that runs a closure.
final class ClosureItem: NSMenuItem {
    private let run: () -> Void

    init(_ title: String, _ run: @escaping () -> Void) {
        self.run = run
        super.init(title: title, action: #selector(fire), keyEquivalent: "")
        target = self
    }

    required init(coder: NSCoder) { fatalError("not used") }

    @objc private func fire() { run() }
}
