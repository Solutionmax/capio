import AppKit
import CapioCore

/// Selecting and the keys of the overlay, with made up events.
extension Snapshot {
    /// Real mouse events on the canvas: a drag selects, a click picks the window or the screen, and after such a click
    /// a drag still draws a selection of one's own (it used to move the picked one, which on a whole screen does nothing).
    static func checkSelecting(_ canvas: CanvasView, in host: NSWindow, into dir: URL) throws {
        func mouse(_ type: NSEvent.EventType, _ p: CGPoint) throws -> NSEvent {
            // The canvas is flipped and fills the window: window coordinates count from the bottom.
            guard let e = NSEvent.mouseEvent(with: type, location: CGPoint(x: p.x, y: canvas.bounds.height - p.y), modifierFlags: [], timestamp: 0,
                                             windowNumber: host.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
            else { throw SnapshotError("no mouse event") }
            return e
        }
        func drag(_ a: CGPoint, _ b: CGPoint) throws {
            canvas.mouseDown(with: try mouse(.leftMouseDown, a))
            if a != b { canvas.mouseDragged(with: try mouse(.leftMouseDragged, b)) }
            canvas.mouseUp(with: try mouse(.leftMouseUp, b))
        }
        var lines: [String] = []
        var wrong: [String] = []
        func expect(_ name: String, _ want: CGRect) {
            lines.append("\(name): \(canvas.selection.map { "\($0)" } ?? "none")")
            if canvas.selection != want { wrong.append("\(name): \(String(describing: canvas.selection)), wanted \(want)") }
        }
        let own = CGRect(x: 300, y: 200, width: 400, height: 250)
        let inWindow = CGPoint(x: window.midX, y: window.midY)
        let onDesktop = CGPoint(x: 6, y: canvas.bounds.height - 6)
        guard !window.contains(onDesktop) else { throw SnapshotError("demo window covers the corner") }

        canvas.demo(selection: nil, annotations: [])
        try drag(own.origin, CGPoint(x: own.maxX, y: own.maxY))
        expect("drag on a fresh overlay", own)
        try drag(CGPoint(x: own.midX, y: own.midY), CGPoint(x: own.midX + 50, y: own.midY + 30))
        expect("drag inside an own selection moves it", own.offsetBy(dx: 50, dy: 30))

        canvas.demo(selection: nil, annotations: [])
        try drag(inWindow, inWindow)
        expect("click on a window", window)
        try drag(own.origin, CGPoint(x: own.maxX, y: own.maxY))
        expect("drag after a window click", own)

        canvas.demo(selection: nil, annotations: [])
        try drag(onDesktop, onDesktop)
        expect("click on the desktop", canvas.bounds)
        try drag(own.origin, CGPoint(x: own.maxX, y: own.maxY))
        expect("drag after a whole screen click", own)

        canvas.demo(selection: nil, annotations: [])
        try lines.joined(separator: "\n").write(to: dir.appendingPathComponent("14-selecting.txt"), atomically: true, encoding: .utf8)
        guard wrong.isEmpty else { throw SnapshotError("selecting: " + wrong.joined(separator: "; ")) }
    }

    /// A bar that nobody holds any more takes its window with it.
    static func checkBarGoes() async throws {
        var bar: Bar? = Bar(mode: .capture)
        weak let held = bar
        guard let panel = bar?.panel else { return }
        bar?.show(at: CGRect(x: 100, y: 100, width: 300, height: 200), screen: NSScreen.screens[0].frame, notch: 0)
        guard panel.isVisible else { throw SnapshotError("the bar did not come") }
        bar?.hide()
        bar = nil
        guard held == nil else { throw SnapshotError("something else holds the bar: this shows nothing") }
        try await Task.sleep(nanoseconds: 500_000_000)
        guard !panel.isVisible else { throw SnapshotError("the bar left its window on the screen") }
    }

    /// The keys while the overlay is there: the kinds with Tab, a tool, colours with digits, the colour panel, Esc and Return.
    static func checkKeys(frozen: FrozenScreen, into dir: URL) async throws {
        let c = choose(on: frozen), w = c.windows[0], canvas = w.canvas, bar = c.bar.model, tools = bar.tools
        var wrong: [String] = [], ends: [Choosing.Outcome] = []
        c.onEnd = { ends.append($0) }
        defer { c.bar.hide() }
        func press(_ chars: String, _ code: UInt16 = 0, _ flags: NSEvent.ModifierFlags = []) throws {
            guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: w.windowNumber, context: nil,
                                           characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code) else { throw SnapshotError("no key event") }
            canvas.keyDown(with: e)
        }
        func expect(_ what: String, _ ok: Bool) { if !ok { wrong.append(what) } }

        // Less than half of its window, so Full page takes the window.
        canvas.demo(selection: CGRect(x: 172, y: 160, width: 596, height: 220), annotations: marks)
        try await Task.sleep(nanoseconds: 300_000_000)
        expect("the bar comes with a selection", bar.isShown && bar.left == .tools && bar.right == .take)
        try press("p")
        expect("P picks the pen", tools.tool == .pen)
        try press("2")
        expect("2 makes the pen red and nothing else", tools.inks[.pen] == Palette.red && tools.inks[.arrow] == Palette.indigo)
        try press("a")
        try press("4")
        expect("the newest arrow turns green", canvas.annotations.last { $0.tool == .arrow }?.color == Palette.green && canvas.annotations.last { $0.tool == .number }?.color == Palette.indigo)
        try press("c")
        try await shoot(c, dir, "3-colours")
        expect("C opens the colours", tools.showsColours && ColourPanel.window != nil)
        try press("", 124, .shift)
        try press("", 124, .shift)
        expect("Shift and an arrow key change the hue, and a mixed colour is kept once", tools.inks.own == [tools.color] && tools.color != Palette.green)
        let before = canvas.selection
        try press("", 53)
        try await Task.sleep(nanoseconds: 100_000_000)
        expect("Esc closes only the colours", !tools.showsColours && ColourPanel.window == nil && ends.isEmpty)
        try press("", 124)
        expect("then an arrow key moves the selection", canvas.selection == before?.offsetBy(dx: 1, dy: 0))
        try press("z", 6, .command)
        expect("undo takes the last mark", canvas.annotations.count == marks.count - 1)
        try press("\t", 48)
        expect("Tab goes to Full page, round the window", bar.mode == .fullPage && bar.left == nil && canvas.selection == window)
        try await shoot(c, dir, "3-full-page")
        expect("the tools leave the bar with Full page", c.bar.pods.count == 2)
        try press("\t", 48, .shift)
        expect("Shift Tab goes back, with the area and the marks", bar.mode == .capture && canvas.selection == before?.offsetBy(dx: 1, dy: 0) && !canvas.annotations.isEmpty)
        try press("\r", 36)
        if case .screenshot = ends.last {} else { wrong.append("Return takes the screenshot") }
        try press("", 53)
        if case .cancelled = ends.last {} else { wrong.append("Esc cancels") }
        guard wrong.isEmpty else { throw SnapshotError("keys: " + wrong.joined(separator: "; ")) }
    }
}
