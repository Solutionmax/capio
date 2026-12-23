import AppKit
import CapioCore

/// What stands on the frozen screens while choosing: the private details in the selection with their pill, and the words
/// for Text. Reading takes a while, so it starts at once, in the background; nothing waits for it.
@MainActor
final class ReadStep {
    private let choice = Prefs.privateDetails
    private let windows: [OverlayWindow]
    private var pills: [ObjectIdentifier: HidePill] = [:]
    private var soon: DispatchWorkItem?
    /// Counting down: what is on the screen is not what was read.
    var isPaused = false { didSet { if isPaused { rest() } } }
    /// Hide at once waits until you have seen what you selected.
    private static let look = 0.42

    init(_ windows: [OverlayWindow]) {
        self.windows = windows
        for w in windows {
            w.canvas.hide.isAuto = choice == .hide
            w.canvas.reader.onRead = { [weak self, weak w] in
                guard let self, let w else { return }
                w.canvas.wordsCame()
                follow(w)
            }
        }
    }

    /// Not a letter is read when nobody asked for it.
    private func needs(_ mode: CaptureMode) -> Bool { mode == .text || (mode == .capture && choice != .off) }

    func read(_ w: OverlayWindow) {
        guard needs(w.canvas.mode) else { return }
        w.canvas.reader.start(w.canvas.frozen.image, scale: w.canvas.frozen.scale)
    }

    /// The selection came, moved, changed or went.
    func follow(_ w: OverlayWindow) {
        soon?.cancel()
        let canvas = w.canvas, hide = canvas.hide
        guard choice != .off, canvas.mode == .capture, !canvas.quick, !isPaused, let s = canvas.selection, !canvas.isSelecting else { pills[ObjectIdentifier(w)]?.hide(); return }
        read(w)
        guard let all = canvas.reader.result?.details else { return }
        hide.look(HideModel.inside(s, all))
        guard !hide.found.isEmpty else { pills[ObjectIdentifier(w)]?.hide(); return }
        pill(of: w).show(at: s, tag: canvas.tagFrame(at: s), screen: w.frame)
        guard hide.wantsCovers, !hide.isOn else { return }
        let next = DispatchWorkItem { [weak canvas] in canvas?.hidePrivate() }
        soon = next
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.look, execute: next)
    }

    func pill(of w: OverlayWindow) -> HidePill {
        if let p = pills[ObjectIdentifier(w)] { return p }
        // Above the bar: its menu can come over it.
        let p = HidePill(w.canvas.hide, level: NSWindow.Level(rawValue: OverlayWindow.overlayLevel.rawValue + 2)) { [weak w] in w?.canvas.hidePrivate() }
        pills[ObjectIdentifier(w)] = p
        return p
    }

    private func rest() {
        soon?.cancel()
        pills.values.forEach { $0.hide() }
    }

    /// Choosing is over. `keeping` is still read to the end: its covers have to be in the picture.
    func close(keeping: OverlayWindow?) {
        soon?.cancel()
        pills.values.forEach { $0.close() }
        pills = [:]
        for w in windows {
            w.canvas.reader.onRead = nil
            if w !== keeping { w.canvas.reader.drop() }
        }
    }
}
