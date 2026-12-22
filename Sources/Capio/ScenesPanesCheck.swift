import AppKit
import CapioCore

/// Scene `shelf-check`: no picture, but what only the real screen can tell about the overview. The app in front stays in
/// front, Esc and a click next to it close it, and hundreds of captures do not hold it up.
@MainActor
enum PanesCheck {
    private static let many = 600

    static func run(_ stage: SceneStage, library: Library, icon: CGRect) async throws {
        var wrong: [String] = [], seen: [String] = []
        func expect(_ ok: Bool, _ what: String) { if !ok { wrong.append(what) } }
        let front = { NSWorkspace.shared.frontmostApplication?.processIdentifier }
        let full = try crowd(library), shelf = Shelf(library: full, actions: ShelfActions())
        defer { shelf.close() }
        // Just started, Capio is in front itself: first give that back to the app that had it.
        NSApp.hide(nil)
        expect(await until { front() != getpid() && !NSApp.isActive }, "Capio does not leave the front before the check")
        NSApp.unhideWithoutActivation()
        let before = front()
        stage.point(at: CGPoint(x: 720, y: 700))

        let start = Date()
        shelf.open(from: icon, on: stage.screen)
        let opened = Date().timeIntervalSince(start)
        let pause = await longestPause(during: 1)
        seen.append("\(full.records.count) captures: open() \(Int(opened * 1_000)) ms, longest pause after it \(Int(pause * 1_000)) ms")
        expect(opened < 0.25 && pause < 0.25, "slow to open")
        expect(shelf.window?.isKeyWindow == true, "the overview has no keyboard")
        // Not `NSApp.isActive`: that is true for any app whose panel has the keyboard, also when another app stays in front.
        expect(front() == before, "\(name(front())) is in front instead of \(name(before))")

        press(shelf.window, "x", 7)
        expect(await until { shelf.model.query == "x" }, "typing did not go to the search")
        press(shelf.window, "\u{1b}", 53)
        expect(await until { shelf.model.query.isEmpty } && shelf.isOpen, "Esc did not only clear the search")

        // A file that went away in Finder while the overview is open: a notice, and the overview stays.
        if let gone = shelf.model.plan.cards.first?.record {
            try FileManager.default.removeItem(at: full.url(for: gone))
            shelf.model.look(gone)
            expect(Look.current == nil && shelf.isOpen && shelf.model.away == nil, "a capture without a file")
        }
        if let next = shelf.model.plan.cards.dropFirst().first?.record {
            shelf.model.look(next)
            expect(await until { Look.current?.panel.isKeyWindow == true } && shelf.isOpen, "the large view over the overview")
            await stage.wait(0.8)
            press(Look.current?.panel, "\u{1b}", 53)
            expect(await until { Look.current == nil } && shelf.isOpen, "Esc in the large view")
            expect(await until { shelf.window?.isKeyWindow == true }, "the overview did not get the keyboard back")
        }
        press(shelf.window, "\u{1b}", 53)
        expect(await until { !shelf.isOpen && NSApp.keyWindow == nil }, "Esc did not close it")
        expect(front() == before, "another app is in front after Esc")
        await stage.wait(0.6)

        shelf.open(from: icon, on: stage.screen)
        await stage.wait(0.6)
        if AXIsProcessTrusted() {
            click(stage, CGPoint(x: 720, y: 800))
            expect(await until { !shelf.isOpen }, "a click next to it did not close it")
        } else {
            seen.append("no Accessibility: the click next to it was not tried")
            shelf.close()
        }
        expect(!shelf.isOpen, "it is still open")
        // The same click on the icon closed it: it must not open again.
        shelf.toggle(from: icon, on: stage.screen, held: 1)
        expect(!shelf.isOpen, "a click on the icon opened it again")
        try stage.note((wrong.map { "WRONG " + $0 } + seen).joined(separator: "\n"), "shelf-check")
        guard wrong.isEmpty else { throw Scenes.Failure(errorDescription: "overview: " + wrong.joined(separator: "; ")) }
    }

    /// The same captures over and over, as links to the same files.
    private static func crowd(_ library: Library) throws -> Library {
        let store = HistoryStore(indexURL: Prefs.historyURL), pictures = library.records.filter { $0.kind == .screenshot }
        for i in 0..<many {
            let r = pictures[i % pictures.count], name = "Crowd \(i).png"
            try FileManager.default.linkItem(at: library.url(for: r), to: Prefs.folder.appendingPathComponent(name))
            try store.add(CaptureRecord(fileName: name, kind: .screenshot, createdAt: Date().addingTimeInterval(Double(i - many) * 1_800), bytes: r.bytes,
                                        pixelWidth: r.pixelWidth, pixelHeight: r.pixelHeight, ocrText: r.ocrText, app: r.app, appID: r.appID))
        }
        return Library()
    }

    /// The longest the main thread was busy.
    private static func longestPause(during seconds: TimeInterval) async -> TimeInterval {
        let end = Date().addingTimeInterval(seconds)
        var last = Date(), longest: TimeInterval = 0
        while last < end {
            try? await Task.sleep(nanoseconds: 2_000_000)
            longest = max(longest, Date().timeIntervalSince(last))
            last = Date()
        }
        return longest
    }

    private static func name(_ pid: pid_t?) -> String { pid.flatMap { NSRunningApplication(processIdentifier: $0)?.localizedName } ?? "nothing" }

    private static func until(_ ready: () -> Bool) async -> Bool {
        for _ in 0..<100 where !ready() { try? await Task.sleep(nanoseconds: 20_000_000) }
        return ready()
    }

    private static func press(_ window: NSWindow?, _ chars: String, _ code: UInt16) {
        guard let window, let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                                       windowNumber: window.windowNumber, context: nil, characters: chars, charactersIgnoringModifiers: chars,
                                                       isARepeat: false, keyCode: code) else { return }
        NSApp.postEvent(event, atStart: false)
    }

    private static func click(_ stage: SceneStage, _ p: CGPoint) {
        let b = stage.screen.displayID.map(CGDisplayBounds) ?? .zero, at = CGPoint(x: b.minX + p.x, y: b.minY + p.y)
        for type in [CGEventType.leftMouseDown, .leftMouseUp] {
            CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: at, mouseButton: .left)?.post(tap: .cghidEventTap)
        }
    }
}
