import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// The Trim Video window: drag the grips to what stays, Save cuts it without encoding again.
@MainActor
enum TrimWindow {
    private static var windows: [UUID: TrimController] = [:]

    static func open(_ record: CaptureRecord, library: Library) {
        guard record.kind == .screencast else { return }
        if let open = windows[record.id] {
            NSApp.activate()
            open.window.makeKeyAndOrderFront(nil)
            return
        }
        guard library.exists(record) else {
            Toast.shared.showError("The video is not there", detail: "It was moved or deleted in Finder.")
            return
        }
        let controller = TrimController(record: record, library: library) { windows[record.id] = nil }
        windows[record.id] = controller
        controller.show()
    }
}

/// One Trim Video window and what happens when it closes.
@MainActor
final class TrimController: NSObject, NSWindowDelegate {
    let window: NSWindow
    let model: TrimModel
    private let record: CaptureRecord
    private let library: Library
    private let onGone: () -> Void
    /// The window is done with the capture (kept or saved): closing must not show a second notice.
    private var settled = false

    static let size = NSSize(width: 960, height: 680)

    init(record: CaptureRecord, library: Library, onGone: @escaping () -> Void = {}) {
        self.library = library
        self.record = record
        self.onGone = onGone
        model = TrimModel(url: library.url(for: record), record: record)
        window = NSWindow(contentRect: NSRect(origin: .zero, size: Self.size), styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        super.init()
        window.title = "Trim Video · \(CaptureNaming.title(record))"
        window.isReleasedWhenClosed = false
        window.delegate = self
        let host = NSHostingController(rootView: TrimView(model: model, hasLink: record.link != nil, close: { [weak self] in self?.keepWhole() },
                                                          delete: { [weak self] in self?.delete() }, save: { [weak self] in self?.save() }))
        host.sizingOptions = [.minSize]
        window.appearance = Theme.paneAppearance
        window.contentViewController = host
        window.setContentSize(Self.size)
        window.center()
    }

    func show() {
        Task { await model.load() }
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    private func keepWhole() {
        settle(with: record)
        window.close()
    }

    /// The video goes to the Trash, as from the overview.
    private func delete() {
        guard !model.isSaving else { return }
        settled = true
        window.close()
        library.delete(record)
    }

    /// Once per window: after a recording the notice (or the link) for what was kept.
    private func settle(with record: CaptureRecord?, trimmed: Bool = false) {
        guard !settled else { return }
        settled = true
        guard let record else { return }
        if trimmed { library.showTrimmed(record) }
    }

    /// Save: the cut replaces the file, the history gets the new size and length. Internal for the snapshot run,
    /// which drives the same path as the button.
    func save() {
        guard !model.isSaving else { return }
        let range = TrimMath.clamp(model.range, duration: model.duration)
        guard model.duration > 0, !TrimMath.isWhole(range, duration: model.duration) else { keepWhole(); return }
        guard library.exists(record) else {
            Toast.shared.showError("The video is not there", detail: "It was moved or deleted while this window was open.")
            return
        }
        guard library.beginTrim(record.id) else {
            Toast.shared.showInfo("Still making the link", detail: "Trim the video once the link is ready.")
            return
        }
        model.beginSaving()
        Task {
            defer { library.endTrim(record.id) }
            do {
                let result = try await VideoTrimmer.trim(model.url, to: range)
                Thumbnails.forget(model.url)
                let updated = library.applyTrim(record, bytes: result.bytes, duration: result.duration)
                // Done with the file before the notice: after a recording that may start the upload.
                library.endTrim(record.id)
                settle(with: updated, trimmed: true)
                window.close()
            } catch {
                log.error("trim failed: \(error.localizedDescription)")
                model.endSaving()
                Toast.shared.showError("Could not trim the video", detail: "\(error.localizedDescription) The whole video is still there.")
            }
        }
    }

    // MARK: NSWindowDelegate

    /// No closing halfway through a save: the cut is about to replace the file.
    func windowShouldClose(_ sender: NSWindow) -> Bool { !model.isSaving }

    func windowWillClose(_ notification: Notification) {
        settle(with: record)
        model.stop()
        onGone()
    }
}
