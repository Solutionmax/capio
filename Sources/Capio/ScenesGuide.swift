import AppKit
import CapioCore

/// Scenes: the step guide, really clicked together. Every click is posted to the pages on the stage, so what is seen is
/// what the watching, the choosing of the window and the reading of the words made of it.
@MainActor
enum GuideScenes {
    enum Hit { case click(CGPoint), double(CGPoint), right(CGPoint) }

    static func play(_ stage: SceneStage) async throws {
        try await BackgroundScenes.play(stage)
        let bar = stage.wants("guide-bar"), page = stage.wants("guide-page"), hide = stage.wants("guide-page-hide"), save = stage.wants("guide-save"), files = stage.wants("guide-files")
        guard bar || page || hide || save || files else { return }
        if files { try await GuideSaveScene.withoutClicks(stage) }
        guard bar || page || hide || save else { return }
        guard AXIsProcessTrusted() else { throw Scenes.Failure(errorDescription: "no Accessibility: the clicks can not be posted") }
        let library = Library()
        if bar || page {
            // The right click opens the menu of the page, the click after it is in that menu.
            let shop: [Hit] = [.click(CGPoint(x: 672, y: 155)), .click(CGPoint(x: 584, y: 366)), .double(CGPoint(x: 566, y: 238)), .right(CGPoint(x: 330, y: 300)), .click(CGPoint(x: 370, y: 316)), .click(CGPoint(x: 594, y: 420))]
            try await click(through: shop, stage, library, shoots: bar)
            let pane = try await opened()
            if page { try await self.page(pane, stage, library) }
            try await close(pane, stage)
        }
        if hide { try await self.hide(stage, library) }
        if save { try await GuideSaveScene.play(stage, library) }
    }

    // MARK: clicking

    private static func click(through hits: [Hit], _ stage: SceneStage, _ library: Library, shoots: Bool = false) async throws {
        stage.point(at: CGPoint(x: 940, y: 780))
        await stage.wait(0.4)
        StepGuide.start(library: library)
        guard let run = StepGuide.current, await until({ run.bar.model.stage == .watching }) else { throw Scenes.Failure(errorDescription: "the guide did not start") }
        await stage.wait(0.5)
        if shoots { try await stage.shoot("guide-bar-start") }
        for (i, hit) in hits.enumerated() {
            try await post(hit, stage)
            guard await until({ run.count == i + 1 }) else { throw Scenes.Failure(errorDescription: "click \(i + 1) is not a step, there are \(run.count)") }
            if shoots, i == 2 { await stage.wait(0.16); try await stage.shoot("guide-bar-pop") }
            // Longer than a double click, or two steps close to each other are one.
            await stage.wait(1.1)
            if shoots, i == 2 { try await stage.shoot("guide-bar") }
        }
        guard run.count == hits.count else { throw Scenes.Failure(errorDescription: "\(hits.count) clicks made \(run.count) steps") }
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier != getpid() else { throw Scenes.Failure(errorDescription: "the bar took the front from the app that was clicked") }
        if shoots {
            run.bar.model.set(.asking)
            await stage.wait(0.6)
            try await stage.shoot("guide-bar-ask")
            run.bar.model.set(.watching)
        }
        StepGuide.finish()
    }

    static func post(_ hit: Hit, _ stage: SceneStage) async throws {
        switch hit {
        case .click(let p): try press(stage, p, .left, 1)
        case .double(let p):
            try press(stage, p, .left, 1)
            await stage.wait(0.08)
            try press(stage, p, .left, 2)
        case .right(let p): try press(stage, p, .right, 1)
        }
    }

    private static func press(_ stage: SceneStage, _ p: CGPoint, _ button: CGMouseButton, _ count: Int64) throws {
        let b = stage.screen.displayID.map(CGDisplayBounds) ?? .zero, at = CGPoint(x: b.minX + p.x, y: b.minY + p.y)
        if let other = stranger(at) { throw Scenes.Failure(errorDescription: "\(other) is at \(p), nothing clicked there (STAGE_OVER=1 helps)") }
        for type in button == .right ? [CGEventType.rightMouseDown, .rightMouseUp] : [.leftMouseDown, .leftMouseUp] {
            let e = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: at, mouseButton: button)
            e?.setIntegerValueField(.mouseEventClickState, value: count)
            e?.post(tap: .cghidEventTap)
        }
    }

    /// Who a click there would go to when it is not the stage. A question of macOS can lie over it, and no scene ever answers one of those.
    private static func stranger(_ p: CGPoint) -> String? {
        let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
        let under = all.first { w in
            guard let d = w[kCGWindowBounds as String] as? NSDictionary, let r = CGRect(dictionaryRepresentation: d), r.contains(p) else { return false }
            // Above the menus there are only things clicks go through: the pointer, a dimmer.
            return w[kCGWindowOwnerPID as String] as? pid_t != getpid() && w[kCGWindowLayer as String] as? Int ?? 0 <= 101
        }
        guard let under else { return "nothing" }
        return Scenes.belongs(under) ? nil : "\(under[kCGWindowOwnerName as String] ?? "someone") on level \(under[kCGWindowLayer as String] ?? "?")"
    }

    /// To the stage (see `hear` there).
    static func tell(_ what: String) {
        DistributedNotificationCenter.default().postNotificationName(NSNotification.Name("capio.stage"), object: what, userInfo: nil, deliverImmediately: true)
    }

    static func until(_ ready: () -> Bool) async -> Bool {
        for _ in 0..<250 where !ready() { try? await Task.sleep(nanoseconds: 20_000_000) }
        return ready()
    }

    static func opened() async throws -> StepPane {
        guard await until({ StepGuide.pane?.window.isVisible == true }), let pane = StepGuide.pane else { throw Scenes.Failure(errorDescription: "the page did not open") }
        pane.window.level = NSWindow.Level(rawValue: 10) // over the stage, also when that lies over a question of macOS
        return pane
    }

    // MARK: the page

    private static func page(_ pane: StepPane, _ stage: SceneStage, _ library: Library) async throws {
        let m = pane.model, steps = m.guide.steps
        await stage.wait(1.2)
        try await stage.shoot("guide-page-new")
        try stage.note(steps.indices.map { "\(m.item($0).title) | picture \(steps[$0].shot.size) at \(steps[$0].shot.scale)x, \(steps[$0].shot.png.count / 1024) kB" }.joined(separator: "\n"), "guide-steps")
        m.type(.head, in: nil)
        m.typed("How to order a bike with the right frame size")
        m.endTyping()
        m.type(.note, in: steps[1].id)
        m.typed("Not sure about the size? Measure the inside of your leg, or come by the workshop and we do it for you.")
        m.endTyping()
        await stage.wait(0.6)
        try await stage.shoot("guide-page")
        // Typing lies on the drawn words: the same picture, once drawn and once in the field.
        m.type(.title, in: steps[0].id)
        await stage.wait(0.5)
        try await stage.shoot("guide-page-type")
        m.type(.head, in: nil)
        await stage.wait(0.5)
        try await stage.shoot("guide-page-type-head")
        m.endTyping()
        m.show(steps[2].id)
        await stage.wait(0.8)
        try await stage.shoot("guide-page-step")
        m.show(steps[4].id)
        await stage.wait(0.8)
        try await stage.shoot("guide-page-menu")
        try await files(m, "guide", stage)
    }

    private static func files(_ m: StepModel, _ name: String, _ stage: SceneStage) async throws {
        let from = Date(), export = await m.export()
        guard let export, let made = export.image(), let png = Exporter.png(made.image, scale: made.scale), let pdf = export.pdf() else { throw Scenes.Failure(errorDescription: "no files of the guide") }
        try stage.note("\(made.image.width) x \(made.image.height) at \(made.scale)x, png \(png.count / 1024) kB, pdf \(pdf.count / 1024) kB, \(String(format: "%.1f", Date().timeIntervalSince(from))) s", name + "-files")
        try stage.keep(png, name + "-export.png")
        try stage.keep(pdf, name + "-export.pdf")
    }

    private static func close(_ pane: StepPane, _ stage: SceneStage) async throws {
        guard pane.model.hasUnsaved, !StepGuide.leave(), pane.window.isVisible, pane.model.asks else { throw Scenes.Failure(errorDescription: "it closed without asking") }
        await stage.wait(0.5)
        if stage.wants("guide-page") { try await stage.shoot("guide-page-ask") }
        pane.model.asks = false
        pane.model.took(.copied)
        guard StepGuide.leave() else { throw Scenes.Failure(errorDescription: "it did not close") }
        guard await until({ StepGuide.pane == nil }) else { throw Scenes.Failure(errorDescription: "the page is still there") }
        await stage.wait(0.5)
    }

    // MARK: private details

    private static func hide(_ stage: SceneStage, _ library: Library) async throws {
        tell("page order.html")
        await stage.wait(1.2)
        try await click(through: [.click(CGPoint(x: 653, y: 155)), .click(CGPoint(x: 310, y: 319)), .click(CGPoint(x: 315, y: 488))], stage, library)
        let pane = try await opened(), m = pane.model
        await m.read()
        await stage.wait(1)
        try await stage.shoot("guide-page-found")
        m.hide(true)
        await stage.wait(1)
        try await stage.shoot("guide-page-hide")
        try await files(m, "guide-hide", stage)
        let left = PrivateFinder.find(in: OCR.lines(in: await m.export()!.image()!.image))
        guard left.isEmpty else { throw Scenes.Failure(errorDescription: "\(left.count) private details can still be read in the guide") }
        tell("page web.html")
        try await close(pane, stage)
    }
}
