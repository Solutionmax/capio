import AppKit
import CapioCore
import SwiftUI

/// The overview and the large view in the snapshot run: how they look, and the real keys, drags and buttons on them.
extension Snapshot {
    static func panes(desktop: CGImage, scale: CGFloat, into dir: URL) async throws {
        let seeded = Library()
        guard seeded.records.count == 5, seeded.records.filter(seeded.exists).count == 4 else { throw SnapshotError("overview: seeds") }
        let library = try await DemoCaptures.fill(from: desktop, scale: scale)
        try await shelf(library, into: dir)
        try await look(library, into: dir)
        try await lookVideo(library, into: dir)
    }

    // MARK: overview

    private static func sheet(_ model: ShelfModel, dark: Bool = false) -> some View {
        ShelfPane(model: model, from: .zero, to: CGRect(x: 10, y: 10, width: 1420, height: Shelf.height)).frame(width: 1440, height: 410)
            .environment(\.colorScheme, dark ? .dark : .light)
    }

    private static func shelf(_ library: Library, into dir: URL) async throws {
        var actions = ShelfActions(), looked: [UUID] = []
        actions.openLink = { _ in }
        let model = ShelfModel(library: library, actions: actions)
        model.onLook = { looked.append($0.id) }
        model.open()
        // 4 of the seeds and the demo captures; the one that is gone from the folder is not there.
        guard model.plan.cards.count == model.counts[nil], !model.plan.cards.contains(where: { $0.record.fileName == "Capio gone.png" }) else {
            throw SnapshotError("overview: a capture that is gone from the folder shows")
        }
        try save(try await render(sheet(model), settle: 1.6), dir, "8-shelf")
        try save(try await render(sheet(model, dark: true), settle: 1), dir, "8-shelf-dark")
        model.show(kind: .screencast)
        try save(try await render(sheet(model), settle: 1), dir, "8-shelf-videos")
        model.show(kind: nil)
        model.show(publicOnly: true)
        try save(try await render(sheet(model), settle: 1), dir, "8-shelf-public")
        model.show(publicOnly: false)
        model.query = "invoices"
        guard !model.plan.cards.isEmpty, model.plan.cards.count < model.counts[nil] ?? 0 else { throw SnapshotError("overview: search found \(model.plan.cards.count)") }
        try save(try await render(sheet(model), settle: 3), dir, "8-shelf-found")
        model.query = "zzz"
        try save(try await render(sheet(model), settle: 0.6), dir, "8-shelf-none")
        try checkShelfKeys(model, looked: { looked })
    }

    /// Arrows, Return, Space, Delete with Undo, and Esc that clears the search before it closes.
    private static func checkShelfKeys(_ model: ShelfModel, looked: () -> [UUID]) throws {
        var wrong: [String] = [], closed = 0
        model.onClose = { closed += 1 }
        let press = { (code: UInt16, chars: String) throws -> Bool in
            guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil,
                                           characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code) else { throw SnapshotError("no key event") }
            return model.handle(e)
        }
        _ = try press(53, "\u{1b}")
        if !model.query.isEmpty || closed != 0 { wrong.append("Esc did not clear the search first") }
        if try press(0, "a") { wrong.append("a letter did not go to the search") }
        if try press(51, "\u{8}") { wrong.append("Backspace without a picked card did not go to the search") }
        let ids = model.plan.cards.map(\.id)
        _ = try press(124, ""); _ = try press(124, ""); _ = try press(123, ""); _ = try press(124, "")
        if model.picked != ids[1] { wrong.append("the arrows ended on another card") }
        _ = try press(36, "\r"); _ = try press(49, " ")
        if looked() != [ids[1], ids[1]] { wrong.append("Return and Space opened \(looked().count)") }
        for _ in ids { _ = try press(124, "") }
        if model.picked != ids.last || model.offset <= 0 { wrong.append("the row did not follow the arrows") }
        model.query = "invoices"
        _ = try press(124, "")
        let isPicked = model.picked != nil, isTaken = try press(51, "\u{8}")
        if !isPicked || isTaken || model.note?.canUndo == true { wrong.append("Backspace after a search went for the picked card") }
        model.query = ""
        _ = try press(53, "\u{1b}")
        if closed != 1 { wrong.append("Esc did not close") }
        guard wrong.isEmpty else { throw SnapshotError("overview keys: " + wrong.joined(separator: "; ")) }
    }

    // MARK: large view

    /// Off screen, driven with real key and mouse events.
    @MainActor private final class Driver {
        let look: Look
        init(_ look: Look) { self.look = look }

        func key(_ chars: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = []) throws {
            guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: look.panel.windowNumber,
                                           context: nil, characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code)
            else { throw SnapshotError("no key event") }
            look.panel.contentView?.keyDown(with: e)
        }

        func drag(on view: NSView, from a: CGPoint, to b: CGPoint) throws {
            for (type, p) in [(NSEvent.EventType.leftMouseDown, a), (.leftMouseDragged, b), (.leftMouseUp, b)] {
                guard let e = NSEvent.mouseEvent(with: type, location: view.convert(p, to: nil), modifierFlags: [], timestamp: 0, windowNumber: look.panel.windowNumber,
                                                 context: nil, eventNumber: 0, clickCount: 1, pressure: 1) else { throw SnapshotError("no mouse event") }
                switch type {
                case .leftMouseDown: view.mouseDown(with: e)
                case .leftMouseDragged: view.mouseDragged(with: e)
                default: view.mouseUp(with: e)
                }
            }
        }
    }

    private static func open(_ r: CaptureRecord, _ library: Library, deleted: @escaping (CaptureRecord) -> Void = { _ in }) async throws -> Driver {
        guard Look.open(r, library: library, home: LookHome(place: { nil }, delete: deleted)), let look = Look.current else { throw SnapshotError("the large view did not open") }
        try await wait("the picture in the large view") { look.picture == nil || look.picture?.image != nil }
        try await Task.sleep(nanoseconds: 400_000_000)
        return Driver(look)
    }

    private static func shoot(_ look: Look, _ dir: URL, _ name: String) throws {
        guard let view = look.panel.contentView, let picture = try cache(view).cgImage else { throw SnapshotError("no picture of the large view") }
        try save(picture, dir, name)
    }

    private static func look(_ library: Library, into dir: URL) async throws {
        guard let record = library.records.first(where: { $0.kind == .screenshot && !$0.isLong && $0.app == "Safari" }),
              let long = library.records.first(where: \.isLong) else { throw SnapshotError("no screenshot to look at") }
        let original = try Data(contentsOf: library.url(for: record)), count = library.records.count
        let d = try await open(record, library)
        guard let p = d.look.picture else { throw SnapshotError("no picture in the large view") }
        var wrong: [String] = []
        let tools = d.look.model.tools, inks = Prefs.inks
        defer { Prefs.inks = inks }

        try d.key("r", 15)
        try d.key("3", 20)
        if tools.tool != .rectangle || tools.color != Palette.all[2].color { wrong.append("keys r and 3 gave \(String(describing: tools.tool)) \(tools.color.hexText)") }
        try d.drag(on: p, from: CGPoint(x: 40, y: 40), to: CGPoint(x: 220, y: 120))
        if p.annotations.count != 1 || p.annotations.first?.tool != .rectangle || !d.look.model.hasMarks { wrong.append("a drag did not draw a rectangle") }
        try d.key("z", 6, .command)
        if p.hasMarks || d.look.model.hasMarks { wrong.append("⌘Z did not take the mark back") }

        let s = p.size
        p.demo([
            Annotation(tool: .arrow, color: Palette.indigo, points: [CGPoint(x: s.width * 0.34, y: s.height * 0.46), CGPoint(x: s.width * 0.56, y: s.height * 0.3)]),
            Annotation(tool: .text, color: Palette.indigo, points: [CGPoint(x: s.width * 0.14, y: s.height * 0.48)], text: "Check this total"),
            Annotation(tool: .obfuscate, color: Palette.indigo, points: [CGPoint(x: s.width * 0.1, y: s.height * 0.7), CGPoint(x: s.width * 0.5, y: s.height * 0.8)]),
            Annotation(tool: .number, color: Palette.indigo, points: [CGPoint(x: s.width * 0.6, y: s.height * 0.26)], number: 1),
        ])
        try await Task.sleep(nanoseconds: 400_000_000)
        try shoot(d.look, dir, "17-look")
        guard let image = p.image, let out = p.export() else { throw SnapshotError("the large view exports nothing") }
        try save(out, dir, "17-look-export")
        if out.width != image.width || out.height != image.height { wrong.append("export is \(out.width)x\(out.height), picture \(image.width)x\(image.height)") }

        // Esc asks; Return keeps the marks, ⌘D throws them away.
        try d.key("\u{1b}", 53)
        try await Task.sleep(nanoseconds: 300_000_000)
        if !d.look.model.asks { wrong.append("Esc with marks did not ask") }
        try shoot(d.look, dir, "17-look-discard")
        try d.key("\r", 36)
        if d.look.model.asks || p.annotations.count != 4 || Look.current == nil { wrong.append("Keep editing lost the marks") }
        if Look.leave() { wrong.append("something else could start over marks that are not saved") }
        try d.key("d", 2, .command)
        try await wait("the large view to close") { Look.current == nil }
        if (try? Data(contentsOf: library.url(for: record))) != original || library.records.count != count { wrong.append("Discard changed something") }

        // Saving makes a new screenshot and leaves the original alone.
        let e = try await open(record, library)
        e.look.picture?.demo([Annotation(tool: .rectangle, color: Palette.red, points: [CGPoint(x: 20, y: 20), CGPoint(x: 200, y: 90)])])
        try e.key("\r", 36)
        try await wait("the new screenshot") { library.records.count == count + 1 }
        if (try? Data(contentsOf: library.url(for: record))) != original { wrong.append("the original file changed") }
        if Look.current != nil { wrong.append("Save did not close the large view") }

        // Nothing drawn: Esc closes at once. A long picture scrolls.
        let l = try await open(long, library)
        l.look.picture?.scroll(by: 500)
        if (l.look.picture?.scrolled ?? 0) <= 0 { wrong.append("a long picture did not scroll") }
        try await Task.sleep(nanoseconds: 300_000_000)
        try shoot(l.look, dir, "17-look-long")
        try l.key("\u{1b}", 53)
        if Look.current != nil { wrong.append("Esc without marks did not close at once") }
        try (wrong.isEmpty ? "ok\n" : wrong.joined(separator: "\n")).write(to: dir.appendingPathComponent("17-look.txt"), atomically: true, encoding: .utf8)
        guard wrong.isEmpty else { throw SnapshotError("large view: " + wrong.joined(separator: "; ")) }
    }

    private static func lookVideo(_ library: Library, into dir: URL) async throws {
        guard let video = library.records.first(where: { $0.kind == .screencast }) else { throw SnapshotError("no video to look at") }
        var deleted: [UUID] = []
        let d = try await open(video, library) { deleted.append($0.id) }
        try await wait("the length of the video") { d.look.model.player.length > 3 }
        d.look.model.player.seek(to: 1.5)
        try await Task.sleep(nanoseconds: 500_000_000)
        try shoot(d.look, dir, "17-look-video")
        try d.key("\u{8}", 51, .command)
        try await wait("the video to be deleted") { deleted == [video.id] && Look.current == nil }
    }
}
