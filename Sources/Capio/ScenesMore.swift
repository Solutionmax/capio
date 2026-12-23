import AppKit
import CapioCore

/// Scenes of 1.1: private details, text and codes, the same area again and the timer. All of it through the real controller,
/// with real mouse and key events. What is saved is read back: nothing that was hidden may be in it.
@MainActor
enum MoreScenes {
    private struct Rig { let stage: SceneStage, library: Library, capture: CaptureController }

    /// On the stage (screen points, top left origin): the details of the order, all of the page, the bike.
    private static let details = CGRect(x: 86, y: 241, width: 420, height: 361), window = CGRect(x: 72, y: 78, width: 800, height: 590), bike = CGRect(x: 84, y: 168, width: 776, height: 318)
    /// Parts of what is private on the order page, without spaces, and what has to stay.
    private static let secrets = ["marta.vidal", "7700900", "900123", "ES912100", "04184502", "203.0", "vn_live", "8Qm2x", "marta@velo"], open = ["MartaVidal", "Explanada"]

    static func play(_ stage: SceneStage) async throws {
        let hide = ["hide-offer", "hide-ring", "hide-done", "hide-menu", "hide-card"], plain = ["hide-plain"], look = ["hide-look"], auto = ["hide-auto"], unread = ["hide-failed"], text = ["text-aim", "text-card", "text-edit", "text-one"], qr = ["qr-aim", "qr-card"],
            mode = ["text-mode", "bar-narrow"], again = ["again-snap", "again-card", "again-pair"], timer = ["timer-bar", "timer", "timer-card"], moved = ["timer-hide"]
        guard (hide + plain + look + auto + unread + text + qr + mode + again + timer + moved).contains(where: stage.wants) else { return }
        let library = Library(), rig = Rig(stage: stage, library: library, capture: CaptureController(library: library))
        Prefs.defaults.set(LookChoice.light.rawValue, forKey: Prefs.Key.look)
        tell("page order.html")
        tell("front")
        await stage.wait(1.2)
        if hide.contains(where: stage.wants) { try await hidden(rig) }
        if plain.contains(where: stage.wants) { try await plainly(rig) }
        if look.contains(where: stage.wants) { try await large(rig) }
        if auto.contains(where: stage.wants) { try await atOnce(rig) }
        if unread.contains(where: stage.wants) { try await unreadable(rig) }
        if text.contains(where: stage.wants) { try await words(rig) }
        if qr.contains(where: stage.wants) { try await code(rig) }
        if mode.contains(where: stage.wants) { try await textMode(rig) }
        if timer.contains(where: stage.wants) { try await timed(rig) }
        if moved.contains(where: stage.wants) { try await movedAway(rig) }
        tell("page web.html")
        await stage.wait(1.2)
        if again.contains(where: stage.wants) { try await twice(rig) }
    }

    // MARK: private details

    private static func hidden(_ rig: Rig) async throws {
        let stage = rig.stage
        let (c, canvas) = try await choose(rig, details)
        try await until("private details are found") { !canvas.hide.found.isEmpty }
        await stage.wait(0.9)
        if stage.wants("hide-offer") { try await stage.shoot("hide-offer") }
        try expect(canvas.hide.found.count == 6, "6 private details, got \(canvas.hide.found.map(\.text))")
        canvas.hide.isAiming = true
        await stage.wait(0.8)
        if stage.wants("hide-ring") { try await stage.shoot("hide-ring") }
        press(canvas, "x")
        await stage.wait(0.35)
        if stage.wants("hide-done") { try await stage.shoot("hide-beam") }
        try await until("the covers are shut") { canvas.hide.isAtRest && canvas.hide.covered.count == 6 }
        await stage.wait(0.6)
        if stage.wants("hide-done") { try await stage.shoot("hide-done") }
        press(canvas, "z", .command)
        try expect(!canvas.hide.isOn, "undo takes the covers back in one step")
        press(canvas, "x")
        await stage.wait(1)
        // One opened with a click and shut again, one kind switched off and on.
        let first = canvas.hide.found[0].box, mid = CGPoint(x: first.midX, y: first.midY)
        click(canvas, mid)
        try expect(canvas.hide.covered.count == 5, "a click opens a cover")
        click(canvas, mid)
        try expect(canvas.hide.covered.count == 6, "a click shuts it again")
        press(canvas, "x")
        await stage.wait(0.4)
        press(canvas, "\(canvas.hide.kinds.count)")
        await stage.wait(0.6)
        if stage.wants("hide-menu") { try await stage.shoot("hide-menu") }
        try expect(canvas.hide.covered.count == 5, "a kind is switched off with its number")
        press(canvas, "\(canvas.hide.kinds.count)")
        press(canvas, "\u{1B}", code: 53)
        try expect(!canvas.hide.showsMenu && rig.capture.choosing === c, "Esc closes only the menu")
        press(canvas, "\r", code: 36)
        try await landed(stage)
        if stage.wants("hide-card") { try await stage.shoot("hide-card") }
        try await clean(rig, "hide-check")
        try await wayOut(rig)
    }

    /// Covers that do not say what was there.
    private static func plainly(_ rig: Rig) async throws {
        Prefs.defaults.set(CoverChoice.plain.rawValue, forKey: Prefs.Key.covers)
        defer { Prefs.defaults.removeObject(forKey: Prefs.Key.covers) }
        let (_, canvas) = try await choose(rig, details)
        try await until("private details are found") { !canvas.hide.found.isEmpty }
        press(canvas, "x")
        await rig.stage.wait(1.4)
        try await rig.stage.shoot("hide-plain")
        press(canvas, "\r", code: 36)
        try await landed(rig.stage)
        try await clean(rig, "hide-plain-check")
        try await wayOut(rig)
    }

    /// The same pill on a picture that was saved with everything in sight.
    private static func large(_ rig: Rig) async throws {
        let stage = rig.stage
        let (_, canvas) = try await choose(rig, details)
        press(canvas, "\r", code: 36)
        try await landed(stage)
        guard let r = rig.library.records.first else { throw failed("nothing saved") }
        let place = Toast.shared.pictureRect
        Toast.shared.hide()
        Look.open(r, library: rig.library, home: LookHome(place: { place }, delete: { _ in }), on: stage.screen)
        try await until("the large view offers to hide") { Look.current?.pill != nil }
        await stage.wait(0.8)
        guard let look = Look.current, let picture = look.picture else { throw failed("no large view") }
        try expect(!look.model.hasMarks, "looking changes nothing")
        picture.hidePrivate()
        await stage.wait(1.6)
        try await stage.shoot("hide-look")
        try expect(look.model.hasMarks, "covers are something to save")
        let before = rig.library.records.count
        if let e = key("\r", 36, look.panel) { look.panel.sendEvent(e) }
        try await until("the copy is saved") { rig.library.records.count == before + 1 }
        try await clean(rig, "hide-look-check")
        try await wayOut(rig)
    }

    /// Hide at once: quick, before the reading is done, a window and a full page.
    private static func atOnce(_ rig: Rig) async throws {
        let stage = rig.stage
        Prefs.defaults.set(PrivateChoice.hide.rawValue, forKey: Prefs.Key.privateDetails)
        defer { Prefs.defaults.removeObject(forKey: Prefs.Key.privateDetails) }
        rig.capture.start(quick: true)
        try await until("choosing") { rig.capture.choosing != nil }
        guard let quick = canvas(rig) else { throw failed("no overlay") }
        drag(quick, details)
        try await landed(stage)
        try await clean(rig, "hide-quick-check")
        try await wayOut(rig)
        // By itself, soon after the selection.
        let (_, slow) = try await choose(rig, details)
        try await until("hidden without a press") { slow.hide.covered.count == 6 && slow.hide.isAtRest }
        await stage.wait(0.5)
        try await stage.shoot("hide-auto")
        press(slow, "\u{1B}", code: 53)
        await stage.wait(0.4)
        stage.point(at: CGPoint(x: 300, y: 300))
        rig.capture.captureWindow()
        try await landed(stage)
        try await clean(rig, "hide-window-check")
        try await wayOut(rig)
        var isDone = false
        PageCapture.start(on: stage.screen, area: window, library: rig.library) { isDone = true }
        try await until("the full page is done", seconds: 40) { isDone }
        try await landed(stage)
        try await clean(rig, "hide-page-check")
        try await wayOut(rig)
    }

    /// Hide at once, and macOS can not read the picture: into the folder and nowhere else, and it says so.
    private static func unreadable(_ rig: Rig) async throws {
        let stage = rig.stage
        Prefs.defaults.set(PrivateChoice.hide.rawValue, forKey: Prefs.Key.privateDetails)
        OCR.isDemoFailing = true
        defer { Prefs.defaults.removeObject(forKey: Prefs.Key.privateDetails); OCR.isDemoFailing = false }
        func told() -> Bool { if case .error("Private details are not covered", _) = Toast.shared.phase { return Toast.shared.isShown } else { return false } }
        Clipboard.copyText("what was there")
        for (name, take) in [("an area", { rig.capture.start(quick: true) }), ("a window", { stage.point(at: CGPoint(x: 300, y: 300)); rig.capture.captureWindow() }),
                             ("a full page", { PageCapture.start(on: stage.screen, area: window, library: rig.library) {} })] {
            let before = rig.library.records.count
            take()
            if name == "an area" {
                try await until("choosing") { rig.capture.choosing != nil }
                guard let canvas = canvas(rig) else { throw failed("no overlay") }
                drag(canvas, details)
            }
            try await until("\(name): it says that nothing is covered") { told() }
            await stage.wait(0.6)
            if name == "an area" { try await stage.shoot("hide-failed") }
            try expect(rig.library.records.count == before + 1, "\(name) is in the folder")
            try expect(rig.library.records.first?.link == nil, "\(name) has no link")
            try expect(Clipboard.board.string(forType: .string) == "what was there", "\(name) is not on the clipboard")
            try await wayOut(rig)
        }
        let canvas = try await aim(rig)
        drag(canvas, details)
        try await until("the text could not be read") { if case .error("Could not read the text", _) = Toast.shared.phase { return Toast.shared.isShown } else { return false } }
        try await wayOut(rig)
    }

    /// Reads the newest file back: none of the private texts is in it, the rest is. The clipboard has the same bytes, and the
    /// words that the history finds it by are clean too.
    private static func clean(_ rig: Rig, _ name: String) async throws {
        guard let r = rig.library.records.first else { throw failed("nothing saved") }
        let data = try Data(contentsOf: rig.library.url(for: r))
        guard let image = NSBitmapImageRep(data: data)?.cgImage else { throw failed("the file is no picture") }
        let read = await Task.detached { (OCR.text(in: image), ReadText.joined(OCR.lines(in: image), keepLines: true)) }.value
        try await until("the history has read it") { rig.library.records.first { $0.id == r.id }?.ocrText != nil }
        let kept = rig.library.records.first { $0.id == r.id }?.ocrText ?? ""
        for text in [read.0, read.1, kept] {
            let flat = text.filter { !$0.isWhitespace }
            let found = secrets.filter { flat.localizedCaseInsensitiveContains($0) }
            try expect(found.isEmpty, "\(name): \(found) can still be read")
            try expect(open.allSatisfy { flat.localizedCaseInsensitiveContains($0) }, "\(name): the rest can still be read, got \(text)")
        }
        try expect(Clipboard.board.data(forType: .png) == data, "\(name): the clipboard has the picture that was saved")
        try rig.stage.note("read back \(r.pixelWidth) x \(r.pixelHeight), nothing private in it:\n\(read.1)", name)
    }

    // MARK: text

    private static func words(_ rig: Rig) async throws {
        let stage = rig.stage, canvas = try await aim(rig)
        point(rig, canvas, CGPoint(x: 280, y: 340))
        await stage.wait(0.7)
        if stage.wants("text-aim") { try await stage.shoot("text-aim") }
        try expect(canvas.hover?.name == "Text", "the edge is round a block of text, got \(String(describing: canvas.hover))")
        click(canvas, CGPoint(x: 280, y: 340))
        try await until("the text card") { TextCard.shared.isShown }
        await stage.wait(0.18)
        if stage.wants("text-card") { try await stage.shoot("text-fly") }
        try await until("the words arrived") { TextCard.shared.arrived >= 1 }
        await stage.wait(0.7)
        if stage.wants("text-card") { try await stage.shoot("text-card") }
        let card = TextCard.shared
        try stage.note(card.text, "text-card")
        try expect(Clipboard.board.string(forType: .string) == card.text, "the clipboard has what the card shows")
        try expect(rig.library.records.isEmpty || rig.library.records.allSatisfy { $0.createdAt < Date().addingTimeInterval(-3) }, "text is not in the history")
        for line in ["Customer Marta Vidal", "Email marta.vidal@example.com", "Refund to ES91 2100 0418 4502 0005 1332"] { try expect(card.text.contains(line), "\(line) is one line, got \(card.text)") }
        card.keep(lines: false)
        await stage.wait(0.6)
        if stage.wants("text-one") { try await stage.shoot("text-one") }
        try expect(!card.text.contains("\n") && Clipboard.board.string(forType: .string) == card.text, "one line on the clipboard")
        card.keep(lines: true)
        let app = NSWorkspace.shared.frontmostApplication?.processIdentifier
        card.beginTyping()
        card.typed("Changed by hand")
        await stage.wait(0.5)
        if stage.wants("text-edit") { try await stage.shoot("text-edit") }
        Toast.shared.showInfo("A notice", detail: "It waits for the words.")
        await stage.wait(0.4)
        try expect(card.isTyping && card.isShown && !Toast.shared.isShown, "a notice does not end the typing")
        card.endTyping()
        await stage.wait(0.5)
        try expect(!card.isShown && Toast.shared.isShown, "the notice comes after it")
        Toast.shared.hide()
        try expect(Clipboard.board.string(forType: .string) == "Changed by hand", "what was changed is copied")
        try expect(NSWorkspace.shared.frontmostApplication?.processIdentifier == app, "the app in front stays in front")
        card.delete()
        try expect(Clipboard.board.string(forType: .string) == nil, "deleted from the clipboard")
        await stage.wait(0.5)
    }

    private static func code(_ rig: Rig) async throws {
        let stage = rig.stage, canvas = try await aim(rig)
        guard let block = canvas.blocks.first(where: { $0.name == "QR code" })?.rect else { throw failed("no code found") }
        point(rig, canvas, CGPoint(x: block.midX, y: block.midY))
        await stage.wait(0.7)
        if stage.wants("qr-aim") { try await stage.shoot("qr-aim") }
        click(canvas, CGPoint(x: block.midX, y: block.midY))
        try await until("the card of the code") { TextCard.shared.isShown && TextCard.shared.arrived >= 1 }
        await stage.wait(0.7)
        if stage.wants("qr-card") { try await stage.shoot("qr-card") }
        try expect(TextCard.shared.grabbed.isLink && TextCard.shared.text == "https://velonorte.test/frame/7785", "the link of the code, got \(TextCard.shared.text)")
        TextCard.shared.hide()
        await stage.wait(0.5)
        // Nothing there.
        let next = try await aim(rig)
        drag(next, CGRect(x: 1000, y: 700, width: 60, height: 40))
        try await until("no text here") { if case .info("No text here", _) = Toast.shared.phase { return Toast.shared.isShown } else { return false } }
        await stage.wait(0.6)
        try await stage.shoot("text-none")
        // The code with the words next to it.
        let both = try await aim(rig)
        drag(both, CGRect(x: block.minX - 190, y: block.minY - 20, width: block.width + 210, height: block.height + 40))
        try await until("words and a code") { TextCard.shared.isShown && TextCard.shared.arrived >= 1 }
        await stage.wait(0.7)
        try await stage.shoot("qr-both")
        TextCard.shared.hide()
        await stage.wait(0.5)
    }

    /// Text as one of the kinds in the bar.
    private static func textMode(_ rig: Rig) async throws {
        let (c, canvas) = try await choose(rig, details)
        // A screen of 1024 points.
        c.bar.model.set(narrow: true)
        c.bar.model.set(timer: 10)
        await rig.stage.wait(0.8)
        try await rig.stage.shoot("bar-narrow")
        let wide = c.bar.pods.reduce(NSRect.null) { $0.union($1) }.width
        try expect(wide > 0 && wide <= 1024 - 2 * BarPlace.side, "the bar fits on a small screen, it is \(wide) wide")
        c.bar.model.set(timer: 0)
        c.bar.model.set(narrow: false)
        c.bar.model.pick(.text)
        try await until("the words are read") { canvas.reader.result != nil }
        await rig.stage.wait(0.8)
        try await rig.stage.shoot("text-mode")
        press(canvas, "\u{1B}", code: 53)
        await rig.stage.wait(0.4)
    }

    // MARK: again

    private static func twice(_ rig: Rig) async throws {
        let stage = rig.stage
        Toast.shared.actions.pair = { r in
            let place = Toast.shared.pictureRect
            rig.library.pair(r) { made in
                Toast.shared.hide()
                Look.open(made, library: rig.library, home: LookHome(place: { place }, delete: { _ in }), on: stage.screen)
            }
        }
        let (_, canvas) = try await choose(rig, bike)
        press(canvas, "\r", code: 36)
        try await landed(stage)
        try expect(Again.shot(before: rig.library.records[0].id) == nil, "the first one has nothing before it")
        Toast.shared.hide()
        tell("js document.querySelector('.frame').setAttribute('stroke','#2B6F7E')")
        await stage.wait(1)
        stage.point(at: CGPoint(x: 700, y: 820))
        rig.capture.sameArea()
        try await until("the area snaps in") { rig.capture.choosing?.active != nil }
        await stage.wait(0.2)
        if stage.wants("again-snap") { try await stage.shoot("again-snap") }
        try await landed(stage)
        if stage.wants("again-card") { try await stage.shoot("again-card") }
        guard let r = Toast.shared.record else { throw failed("no card") }
        try expect(Again.shot(before: r.id) != nil && r.pixelWidth == Int(bike.width * stage.screen.backingScaleFactor), "the same area, with the one before it")
        Toast.shared.actions.pair(r)
        try await until("the pair is open") { Look.current?.picture?.isLive == true }
        await stage.wait(0.8)
        if stage.wants("again-pair") { try await stage.shoot("again-pair") }
        Look.leave()
        await stage.wait(0.4)
    }

    // MARK: timer

    private static func timed(_ rig: Rig) async throws {
        let stage = rig.stage, area = CGRect(x: 440, y: 150, width: 420, height: 330)
        guard let app = NSWorkspace.shared.frontmostApplication, app.localizedName == "stage" else { throw failed("the stage is not in front") }
        let (c, canvas) = try await choose(rig, area)
        press(canvas, "w")
        press(canvas, "w")
        try expect(c.bar.model.timer == 5, "W goes to 5")
        await stage.wait(0.8)
        if stage.wants("timer-bar") { try await stage.shoot("timer-bar") }
        // Esc goes back to the selection, not away.
        press(canvas, "\r", code: 36)
        await stage.wait(0.5)
        try expect(c.bar.model.stage == .counting, "it counts")
        // The other app has the keyboard now. Without the permission to press real keys the overlay gets them.
        let isReal = pressForReal(53)
        if !isReal { press(canvas, "\u{1B}", code: 53) }
        try await until("Esc stops the timer", seconds: 2) { c.bar.model.stage == .choosing }
        try expect(c.bar.model.stage == .choosing && rig.capture.choosing === c && canvas.selection == area, "Esc stops only the timer")
        await stage.wait(0.5)
        press(canvas, "\r", code: 36)
        await stage.wait(0.4)
        try expect(!NSApp.isActive && NSWorkspace.shared.frontmostApplication == app, "Capio is not the active app, \(NSWorkspace.shared.frontmostApplication?.localizedName ?? "nothing") is")
        tell("menu 9")
        await stage.wait(1.4)
        if stage.wants("timer") { try await stage.shoot("timer") }
        try expect(!NSApp.isActive, "Capio is still not the active app")
        try await landed(stage, seconds: 12)
        if stage.wants("timer-card") { try await stage.shoot("timer-card") }
        guard let r = rig.library.records.first, let image = NSImage(contentsOf: rig.library.url(for: r))?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { throw failed("nothing saved") }
        let text = await Task.detached { OCR.text(in: image) }.value
        try expect(text.contains("Print packing slip") && text.contains("Refund the order"), "the open menu is in the picture, got \(text)")
        try expect(!text.contains("Take now"), "Capio is not in the picture")
        Toast.shared.hide()
        await stage.wait(4)
        // Return takes it at once.
        let (_, soon) = try await choose(rig, area)
        for _ in 0..<3 { press(soon, "w") }
        press(soon, "\r", code: 36)
        await stage.wait(0.6)
        let start = Date()
        if !pressForReal(36) { press(soon, "\r", code: 36) }
        try await landed(stage, seconds: 5)
        try expect(Date().timeIntervalSince(start) < 5, "Return does not wait for the 10 seconds")
        try stage.note("real keys: \(isReal)\n\(text)", "timer-check")
        Toast.shared.hide()
        await stage.wait(0.5)
    }

    /// Covers were on when the timer started, and what they cover moves while it counts.
    private static func movedAway(_ rig: Rig) async throws {
        let (_, canvas) = try await choose(rig, details)
        try await until("private details are found") { !canvas.hide.found.isEmpty }
        press(canvas, "x")
        await rig.stage.wait(1.2)
        let place = { canvas.reader.result?.details.first { $0.kind == .bank }?.box.minY ?? 0 }, old = place()
        press(canvas, "w")
        press(canvas, "\r", code: 36)
        await rig.stage.wait(0.6)
        tell("js document.querySelector('.who2').style.transform='translateY(24px)'")
        try await landed(rig.stage)
        tell("js document.querySelector('.who2').style.transform=''")
        try await rig.stage.shoot("timer-hide")
        try await clean(rig, "timer-hide-check")
        try expect(place() > old + 10, "the page moved while it counted, from \(old) to \(place())")
        try await wayOut(rig)
    }

    // MARK: hands

    /// Something for the stage tool to do.
    private static func tell(_ what: String) {
        DistributedNotificationCenter.default().postNotificationName(Notification.Name("capio.stage"), object: what, userInfo: nil, deliverImmediately: true)
    }

    private static func canvas(_ rig: Rig) -> CanvasView? { rig.capture.choosing?.windows.first { $0.canvas.frozen.screen.displayID == rig.stage.screen.displayID }?.canvas }

    private static func choose(_ rig: Rig, _ area: CGRect) async throws -> (Choosing, CanvasView) {
        rig.stage.point(at: CGPoint(x: area.maxX + 40, y: area.maxY + 160))
        rig.capture.start()
        try await until("choosing") { rig.capture.choosing != nil }
        guard let c = rig.capture.choosing, let canvas = canvas(rig) else { throw failed("no overlay") }
        await rig.stage.wait(0.3)
        drag(canvas, area)
        return (c, canvas)
    }

    /// The shortcut of Text, until the words are read.
    private static func aim(_ rig: Rig) async throws -> CanvasView {
        rig.stage.point(at: CGPoint(x: 700, y: 760))
        rig.capture.grabText()
        try await until("choosing") { rig.capture.choosing != nil }
        guard let canvas = canvas(rig) else { throw failed("no overlay") }
        try await until("the words are read") { canvas.reader.result != nil }
        return canvas
    }

    private static func point(_ rig: Rig, _ canvas: CanvasView, _ p: CGPoint) {
        rig.stage.point(at: p)
        canvas.pointer(at: p)
    }

    private static func mouse(_ type: NSEvent.EventType, _ p: CGPoint, _ canvas: CanvasView) -> NSEvent? {
        NSEvent.mouseEvent(with: type, location: canvas.convert(p, to: nil), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                           windowNumber: canvas.window?.windowNumber ?? 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
    }

    private static func drag(_ canvas: CanvasView, _ r: CGRect) {
        guard let down = mouse(.leftMouseDown, r.origin, canvas), let move = mouse(.leftMouseDragged, CGPoint(x: r.maxX, y: r.maxY), canvas), let up = mouse(.leftMouseUp, CGPoint(x: r.maxX, y: r.maxY), canvas) else { return }
        canvas.mouseDown(with: down)
        canvas.mouseDragged(with: move)
        canvas.mouseUp(with: up)
    }

    private static func click(_ canvas: CanvasView, _ p: CGPoint) {
        guard let down = mouse(.leftMouseDown, p, canvas), let up = mouse(.leftMouseUp, p, canvas) else { return }
        canvas.mouseDown(with: down)
        canvas.mouseUp(with: up)
    }

    private static func key(_ chars: String, _ code: UInt16, _ window: NSWindow?, _ flags: NSEvent.ModifierFlags = []) -> NSEvent? {
        NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window?.windowNumber ?? 0, context: nil,
                         characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code)
    }

    private static func press(_ canvas: CanvasView, _ chars: String, _ flags: NSEvent.ModifierFlags = [], code: UInt16 = 0) {
        if let e = key(chars, code, canvas.window, flags) { canvas.keyDown(with: e) }
    }

    /// As if it was pressed on the keyboard, for whoever has it. False without the permission for that.
    private static func pressForReal(_ code: CGKeyCode) -> Bool {
        guard AXIsProcessTrusted() || CGPreflightPostEventAccess() else { return false }
        for down in [true, false] { CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)?.post(tap: .cghidEventTap) }
        return true
    }

    // MARK: looking

    private static func failed(_ what: String) -> Scenes.Failure { Scenes.Failure(errorDescription: what) }
    private static func expect(_ ok: Bool, _ what: String) throws { if !ok { throw failed(what) } }

    private static func until(_ what: String, seconds: Double = 40, _ ok: () -> Bool) async throws {
        let start = Date()
        while !ok() {
            guard Date().timeIntervalSince(start) < seconds else { throw failed("waited too long: \(what)") }
            try? await Task.sleep(for: .milliseconds(30))
        }
    }

    private static func landed(_ stage: SceneStage, seconds: Double = 40) async throws {
        try await until("the card", seconds: seconds) { Toast.shared.isShown && Toast.shared.isLanded && Toast.shared.isCard }
        await stage.wait(0.9)
    }

    private static func wayOut(_ rig: Rig) async throws {
        Toast.shared.hide()
        await rig.stage.wait(0.6)
    }
}
