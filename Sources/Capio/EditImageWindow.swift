import AppKit
import CapioCore
import ImageIO
import SwiftUI

/// The Edit Image window: an older screenshot with the capture tool strip; Save as New keeps the original.
@MainActor
enum EditImageWindow {
    private static var windows: [UUID: EditImageController] = [:]

    static func open(_ record: CaptureRecord, library: Library) {
        if let open = windows[record.id] {
            NSApp.activate()
            open.window.makeKeyAndOrderFront(nil)
            return
        }
        guard let (image, scale) = load(library.url(for: record)) else {
            Toast.shared.showError("Could not open the screenshot", detail: "It was moved or deleted in Finder, or it is not a picture.")
            return
        }
        let controller = EditImageController(record: record, image: image, scale: scale, library: library) { windows[record.id] = nil }
        windows[record.id] = controller
        controller.show()
    }

    /// The picture and its scale (from its density; the main screen's when the file does not say).
    static func load(_ url: URL) -> (CGImage, CGFloat)? {
        guard let src = CGImageSourceCreateWithURL(url as CFURL, nil),
              let image = CGImageSourceCreateImageAtIndex(src, 0, nil) else { return nil }
        return (image, Exporter.scale(of: src) ?? NSScreen.main?.backingScaleFactor ?? 2)
    }
}

/// One Edit Image window: tool strip on top, the picture, Cancel and Save as New.
@MainActor
final class EditImageController: NSObject, NSWindowDelegate {
    let window: NSWindow
    let canvas: EditCanvas
    private let root: EditRoot
    private let library: Library
    private let onGone: () -> Void

    init(record: CaptureRecord, image: CGImage, scale: CGFloat, library: Library, onGone: @escaping () -> Void = {}) {
        self.library = library
        self.onGone = onGone
        canvas = EditCanvas(image: image, scale: scale)
        root = EditRoot(canvas: canvas)
        let size = Self.contentSize(for: canvas.size)
        window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        super.init()
        window.title = "Edit Image · \(CaptureNaming.title(record))"
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.contentMinSize = EditRoot.minSize
        window.contentView = root
        window.initialFirstResponder = canvas
        window.center()
        root.onCancel = { [weak self] in self?.cancel() }
        root.onSave = { [weak self] in self?.saveAsNew() }
        canvas.onCancel = { [weak self] in self?.cancel() }
        canvas.onSave = { [weak self] in self?.saveAsNew() }
        canvas.onChange = { [weak root] in root?.refresh() }
        root.strip.onTool = { [weak canvas] t in canvas?.pick(tool: t) }
        root.strip.onColor = { [weak canvas] c in canvas?.pick(color: c) }
        root.strip.onUndo = { [weak canvas] in canvas?.undoLast() }
        root.refresh()
    }

    /// Big enough for the picture at its own size, within most of the screen.
    static func contentSize(for picture: CGSize) -> NSSize {
        let screen = NSScreen.main?.visibleFrame.size ?? NSSize(width: 1440, height: 900)
        let w = min(max(picture.width + 2 * EditRoot.side, EditRoot.minSize.width), screen.width * 0.85)
        let h = min(max(picture.height + EditRoot.top + EditRoot.bottom, EditRoot.minSize.height), screen.height * 0.85)
        return NSSize(width: w.rounded(), height: h.rounded())
    }

    func show() {
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(canvas)
    }

    /// Cancel, Esc or the close button. Closes at once when nothing was drawn; new drawings are not thrown away unasked.
    func cancel() {
        guard canvas.hasChanges else { window.close(); return }
        askToDiscard()
    }

    /// The question as a sheet on the window. Keep Editing is the default (Return); Discard closes without saving.
    private func askToDiscard() {
        guard window.attachedSheet == nil else { return }
        let alert = NSAlert()
        alert.messageText = "Discard your drawings?"
        alert.informativeText = "The screenshot stays as it was."
        alert.addButton(withTitle: "Keep Editing")
        let discard = alert.addButton(withTitle: "Discard")
        discard.hasDestructiveAction = true
        alert.beginSheetModal(for: window) { [weak self] answer in
            guard let self, answer == .alertSecondButtonReturn else { return }
            self.discarded = true
            self.window.close()
        }
    }

    /// Set once Discard was chosen, so the close goes through.
    private var discarded = false

    /// A new screenshot next to the original, through the usual steps: folder, clipboard, text, notice.
    private func saveAsNew() {
        guard canvas.hasChanges else { return }
        guard let out = canvas.export() else {
            Toast.shared.showError("Could not save the picture", detail: "The drawings could not be added. The original is unchanged.")
            return
        }
        library.saveScreenshot(out, scale: canvas.scale)
        window.close()
    }

    /// Whether Save as New can be pressed (snapshot run).
    var saveEnabled: Bool { root.canSave }

    /// The red close button asks too.
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard canvas.hasChanges, !discarded else { return true }
        askToDiscard()
        return false
    }

    func windowWillClose(_ notification: Notification) { onGone() }
}

/// Lays out the Edit Image window: the strip centred on top, the picture, the buttons bottom right.
final class EditRoot: NSView {
    let canvas: EditCanvas
    let strip = ToolStrip()
    private let buttons = NSHostingView(rootView: EditButtons(canSave: false, cancel: {}, save: {}))
    var onCancel: () -> Void = {}
    var onSave: () -> Void = {}
    private(set) var canSave = false

    static let minSize = NSSize(width: 640, height: 420)
    static let side: CGFloat = 24
    static let top: CGFloat = 76
    static let bottom: CGFloat = 60

    init(canvas: EditCanvas) {
        self.canvas = canvas
        super.init(frame: NSRect(origin: .zero, size: Self.minSize))
        wantsLayer = true
        [canvas, strip, buttons].forEach(addSubview)
        refresh()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    override func resizeSubviews(withOldSize oldSize: NSSize) {
        super.resizeSubviews(withOldSize: oldSize)
        place()
    }

    private func place() {
        strip.frame.origin = NSPoint(x: ((bounds.width - strip.frame.width) / 2).rounded(), y: 18)
        canvas.frame = NSRect(x: Self.side, y: Self.top, width: max(bounds.width - 2 * Self.side, 1),
                              height: max(bounds.height - Self.top - Self.bottom, 1))
        let size = buttons.fittingSize
        buttons.frame = NSRect(x: bounds.width - 16 - size.width, y: bounds.height - 14 - size.height, width: size.width, height: size.height)
    }

    /// The strip and Save follow the canvas: active tool and colour, undo, something to save.
    func refresh() {
        strip.show(tool: canvas.tool, color: canvas.color, canUndo: canvas.canUndo)
        canSave = canvas.hasChanges
        buttons.rootView = EditButtons(canSave: canSave, cancel: { [weak self] in self?.onCancel() }, save: { [weak self] in self?.onSave() })
        place()
    }
}
