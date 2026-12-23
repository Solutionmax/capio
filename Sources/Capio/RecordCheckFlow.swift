import AppKit
import AVFoundation
import CapioCore

/// The second half of `--record-check`, only with CAPIO_DATA_DIR set: the app from shortcut to saved file. A drag on the
/// overlay, a press on a kind and on the red button, a real recording of a small area, Stop, and the file in the library.
/// The events go straight to Capio's own windows; the pointer of whoever uses this Mac stays where it is.
extension RecordCheck {
    static func flow() async throws -> [String] {
        let clipboard = (NSPasteboard.general.pasteboardItems ?? []).map { item in item.types.compactMap { t in item.data(forType: t).map { (t, $0) } } }
        defer { putBack(clipboard) }
        Prefs.micChoice = .off
        Prefs.defaults.set(SystemAudio.off.rawValue, forKey: Prefs.Key.systemAudio)
        Prefs.defaults.set(false, forKey: Prefs.Key.camOn)
        let library = Library(), controller = CaptureController(library: library)
        var lines: [String] = []

        // A screenshot, with a mark, on Return.
        let (still, stillBar) = try await choose(controller, .capture)
        still.canvas.keyDown(with: try key(still, "r", 15))
        try drag(still, from: CGPoint(x: area.minX + 20, y: area.minY + 20), to: CGPoint(x: area.minX + 120, y: area.minY + 90))
        guard still.canvas.annotations.count == 1, stillBar.model.tools.canUndo else { throw Failure(errorDescription: "a drag with the rectangle did not draw") }
        still.canvas.keyDown(with: try key(still, "\r", 36))
        try await wait("the screenshot to be saved") { library.records.count == 1 && !controller.isBusy }
        guard let shot = library.records.first, shot.pixelWidth == Int(area.width * still.canvas.frozen.scale), !still.isVisible, !stillBar.panel.isVisible || !stillBar.model.isShown
        else { throw Failure(errorDescription: "the screenshot is \(library.records.first?.pixelWidth ?? 0) wide, or the overlay is still there") }
        lines.append("screenshot \(shot.pixelWidth) x \(shot.pixelHeight)")

        for kind in [CaptureMode.screencast, .gif] {
            // Chosen in the bar and started with its button, stopped with its button.
            let count = library.records.count, (w, bar) = try await choose(controller, .capture)
            Prefs.countdown = 3
            bar.model.pick(kind)
            try await Task.sleep(nanoseconds: 700_000_000)
            guard bar.model.right == .record else { throw Failure(errorDescription: "the big button is not red for \(kind)") }
            try press(bar, .right)
            guard bar.model.stage == .counting else { throw Failure(errorDescription: "a press on Record did not start the countdown for \(kind)") }
            try await wait("the countdown") { controller.isRecording && bar.model.recording.map { $0.elapsed > 1.5 } ?? false }
            guard !w.isVisible, bar.model.stage == .recording, bar.panel.isVisible else { throw Failure(errorDescription: "the overlay is still there while recording, or the bar is not") }
            try press(bar, .right)
            guard !controller.isRecording else { throw Failure(errorDescription: "a press on Stop did not stop the \(kind)") }
            // The film strip asks what to keep: the video loses its first half second, the GIF stays whole.
            try await wait("the film strip of the \(kind)") { TrimStrip.current.map { $0.model.range.end > 1 && NSApp.keyWindow != nil } ?? false }
            guard let strip = TrimStrip.current, let keys = NSApp.keyWindow else { throw Failure(errorDescription: "no film strip") }
            let whole = strip.model.duration
            if kind == .screencast { await strip.model.demo(range: TrimRange(start: 0.5, end: whole), playhead: 0.6) }
            NSApp.postEvent(try key(keys, "\r", 36), atStart: false)
            try await wait("the \(kind) to be saved") { library.records.count == count + 1 && !controller.isBusy }
            guard let r = library.records.first, r.kind == kind.kind, let seconds = r.duration, seconds < 6, abs(seconds - (kind == .screencast ? whole - 0.5 : whole)) < 0.2
            else { throw Failure(errorDescription: "the \(kind) takes \(library.records.first?.duration ?? 0) s, of \(whole) s that were recorded") }
            lines.append("\(r.kind.title) \(r.pixelWidth) x \(r.pixelHeight), \(String(format: "%.1f", seconds)) s")
        }

        lines += try await zooms(controller, library)

        // Thrown away: nothing is saved, and the next capture can start.
        let count = library.records.count, (w, bar) = try await choose(controller, .screencast)
        Prefs.countdown = 3
        w.canvas.keyDown(with: try key(w, "\r", 36))
        w.canvas.keyDown(with: try key(w, "\r", 36)) // Return again starts at once
        try await wait("the recording to start") { controller.isRecording && bar.model.recording.map { $0.elapsed > 0.6 } ?? false }
        bar.model.recording?.actions.discard()
        try await wait("the recording to go") { !controller.isBusy }
        guard library.records.count == count else { throw Failure(errorDescription: "a recording that was thrown away is saved") }
        lines.append("thrown away: nothing saved")

        // Quit halfway: while recording a video, while recording a GIF, and with the film strip on the screen.
        for (kind, atStrip) in [(CaptureMode.screencast, false), (.gif, false), (.screencast, true), (.gif, true)] {
            let mine = CaptureController(library: library), had = library.records.count, (w, bar) = try await choose(mine, kind)
            w.canvas.keyDown(with: try key(w, "\r", 36))
            w.canvas.keyDown(with: try key(w, "\r", 36))
            try await wait("the recording to start") { mine.isRecording && bar.model.recording.map { $0.elapsed > 1.2 } ?? false }
            if atStrip {
                try press(bar, .right)
                try await wait("the film strip") { TrimStrip.current.map { $0.model.range.end > 1 } ?? false }
            }
            mine.finishForQuit()
            guard mine.isSaving || library.records.count == had + 1 else { throw Failure(errorDescription: "quit does not wait for the \(kind)") }
            try await wait("the \(kind) after quit") { !mine.isSaving && !library.isSaving }
            guard library.records.count == had + 1, let r = library.records.first, r.kind == kind.kind, let s = r.duration, s > 1, FileManager.default.fileExists(atPath: library.url(for: r).path), TrimStrip.current == nil
            else { throw Failure(errorDescription: "quit lost the \(kind), strip \(atStrip): \(library.records.count - had) saved") }
            lines.append("quit, \(r.kind.title), \(atStrip ? "film strip" : "recording"): saved, \(String(format: "%.1f", s)) s, \(r.bytes) bytes")
        }

        // Esc in the countdown goes back to setting up, Esc again ends it all.
        let (last, lastBar) = try await choose(controller, .gif)
        last.canvas.keyDown(with: try key(last, "\r", 36))
        lastBar.model.onBack?()
        guard lastBar.model.stage == .choosing, last.isVisible else { throw Failure(errorDescription: "Esc in the countdown does not go back") }
        last.canvas.keyDown(with: try key(last, "\u{1b}", 53))
        try await wait("everything to close") { !controller.isBusy && !last.isVisible && !lastBar.panel.isVisible }
        lines.append("Esc closes")
        Toast.shared.hide()
        return lines
    }

    static let area = CGRect(x: 80, y: 90, width: 320, height: 200)

    /// The shortcut, then a drag on the overlay.
    static func choose(_ controller: CaptureController, _ mode: CaptureMode) async throws -> (OverlayWindow, Bar) {
        controller.start(mode: mode)
        try await wait("the overlay") { controller.choosing?.windows.first?.isVisible ?? false }
        guard let c = controller.choosing, let w = c.windows.first(where: { $0.canvas.frozen.screen == NSScreen.main }) ?? c.windows.first else { throw Failure(errorDescription: "no overlay") }
        try drag(w, from: area.origin, to: CGPoint(x: area.maxX, y: area.maxY))
        guard w.canvas.selection == area, c.bar.model.isShown, c.bar.panel.level.rawValue > w.level.rawValue else {
            throw Failure(errorDescription: "a drag did not select and bring the bar: \(String(describing: w.canvas.selection))")
        }
        try await Task.sleep(nanoseconds: 700_000_000)
        return (w, c.bar)
    }

    static func wait(_ what: String, until isTrue: () -> Bool) async throws {
        for _ in 0..<200 {
            if isTrue() { return }
            try await Task.sleep(nanoseconds: 50_000_000)
        }
        throw Failure(errorDescription: "waited too long for \(what)")
    }

    private static func mouse(_ type: NSEvent.EventType, _ p: NSPoint, in w: NSWindow) throws -> NSEvent {
        guard let e = NSEvent.mouseEvent(with: type, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: w.windowNumber,
                                         context: nil, eventNumber: 0, clickCount: 1, pressure: 1) else { throw Failure(errorDescription: "no mouse event") }
        return e
    }

    /// `from` and `to` in the overlay's view points (top left origin).
    private static func drag(_ w: OverlayWindow, from: CGPoint, to: CGPoint) throws {
        let at = { (p: CGPoint) in NSPoint(x: p.x, y: w.frame.height - p.y) }
        w.sendEvent(try mouse(.leftMouseDown, at(from), in: w))
        w.sendEvent(try mouse(.leftMouseDragged, at(to), in: w))
        w.sendEvent(try mouse(.leftMouseUp, at(to), in: w))
    }

    /// A press in the middle of a group of the bar.
    static func press(_ bar: Bar, _ place: BarModel.Place) throws {
        guard let f = bar.model.frames[place] else { throw Failure(errorDescription: "nothing to press at the \(place) of the bar") }
        let p = NSPoint(x: f.midX, y: bar.panel.frame.height - f.midY)
        bar.panel.sendEvent(try mouse(.leftMouseDown, p, in: bar.panel))
        bar.panel.sendEvent(try mouse(.leftMouseUp, p, in: bar.panel))
    }

    static func key(_ w: NSWindow, _ chars: String, _ code: UInt16) throws -> NSEvent {
        guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: w.windowNumber, context: nil, characters: chars,
                                       charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code) else { throw Failure(errorDescription: "no key event") }
        return e
    }

    /// What was on the clipboard before the checks.
    private static func putBack(_ items: [[(NSPasteboard.PasteboardType, Data)]]) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.writeObjects(items.map { types in
            let item = NSPasteboardItem()
            types.forEach { item.setData($0.1, forType: $0.0) }
            return item
        })
    }
}
