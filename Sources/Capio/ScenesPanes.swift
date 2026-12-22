import AppKit
import CapioCore

/// Scenes: the overview, a search in it, a picture in the large view, and the clipboard list.
@MainActor
enum PaneScenes {
    /// The Capio icon in the menu bar of the stage, from the top left.
    private static let icon = CGRect(x: 1250, y: 4, width: 28, height: 24)

    static func play(_ stage: SceneStage) async throws {
        let names = ["shelf", "shelf-find", "look", "shelf-dark", "shelf-find-dark", "look-dark", "shelf-check"]
        let library = names.contains(where: stage.wants) ? try await captures(stage) : nil
        for look in [LookChoice.light, .dark] {
            Prefs.defaults.set(look.rawValue, forKey: Prefs.Key.look)
            if let library { try await shelf(stage, library, look == .dark ? "-dark" : "") }
            try await clips(stage, look == .dark ? "-dark" : "")
        }
        // Last: it leaves hundreds of captures behind.
        if let library, stage.wants("shelf-check") { try await PanesCheck.run(stage, library: library, icon: place(stage)) }
    }

    private static func place(_ stage: SceneStage) -> CGRect { CGRect(origin: stage.cocoa(CGPoint(x: icon.minX, y: icon.maxY)), size: icon.size) }

    private static func captures(_ stage: SceneStage) async throws -> Library {
        guard let shot = try await ScreenGrabber.grabAll().first(where: { $0.screen.displayID == stage.screen.displayID }) else {
            throw Scenes.Failure(errorDescription: "no picture of the screen")
        }
        return try await DemoCaptures.fill(from: shot.image, scale: shot.scale)
    }

    private static func shelf(_ stage: SceneStage, _ library: Library, _ end: String) async throws {
        guard ["shelf", "shelf-find", "look"].contains(where: { stage.wants($0 + end) }) else { return }
        let shelf = Shelf(library: library, actions: ShelfActions())
        // On the second card, away from it until the sheet is there.
        stage.point(at: CGPoint(x: 720, y: 700))
        shelf.open(from: place(stage), on: stage.screen)
        await stage.wait(1.6)
        if stage.wants("shelf" + end) {
            stage.point(at: CGPoint(x: 430, y: 240))
            await stage.wait(1)
            try await stage.shoot("shelf" + end)
            stage.point(at: CGPoint(x: 720, y: 700))
        }
        if stage.wants("shelf-find" + end) {
            shelf.model.query = "basket"
            await stage.wait(3)
            try await stage.shoot("shelf-find" + end)
            shelf.model.query = ""
            await stage.wait(0.6)
        }
        if stage.wants("look" + end) { try await look(stage, shelf, name: "look" + end) }
        shelf.close()
        await stage.wait(0.6)
    }

    private static func look(_ stage: SceneStage, _ shelf: Shelf, name: String) async throws {
        guard let r = shelf.model.plan.cards.first?.record else { return }
        shelf.model.look(r)
        await stage.wait(1.4)
        guard let look = Look.current, let p = look.picture else { throw Scenes.Failure(errorDescription: "no large view") }
        look.model.tools.pick(.number)
        p.demo([
            Annotation(tool: .rectangle, color: Palette.indigo, points: [CGPoint(x: p.size.width * 0.03, y: p.size.height * 0.8), CGPoint(x: p.size.width * 0.34, y: p.size.height * 0.98)]),
            Annotation(tool: .number, color: Palette.indigo, points: [CGPoint(x: p.size.width * 0.34, y: p.size.height * 0.8)], number: 1),
        ])
        await stage.wait(0.5)
        try await stage.shoot(name)
        p.demo([])
        look.cancel()
        await stage.wait(0.8)
    }

    private static func clips(_ stage: SceneStage, _ end: String) async throws {
        guard ["clip-image", "clip-code"].contains(where: { stage.wants($0 + end) }) else { return }
        guard let shot = try await ScreenGrabber.grabAll().first(where: { $0.screen.displayID == stage.screen.displayID }),
              let shop = shot.image.cropping(to: CGRect(x: 98, y: 182, width: 748, height: 291).applying(CGAffineTransform(scaleX: shot.scale, y: shot.scale))) else {
            throw Scenes.Failure(errorDescription: "no picture of the screen")
        }
        let now = Date(), code = ".buy {\n  background: #12323A;\n  border-radius: 24px;\n  color: #fff;\n}"
        func text(_ s: String, _ app: String, _ id: String, _ minutes: Double, pinned: Bool = false) -> ClipItem {
            ClipItem(kind: .text, text: s, app: app, appID: id, date: now.addingTimeInterval(-minutes * 60), pinned: pinned, bytes: s.utf8.count, digest: s)
        }
        let model = ClipPanelModel(items: ClipRules.ordered([
            text("The new Costa page goes live at noon. Can you send me a picture?", "Messages", "com.apple.MobileSMS", 3),
            text("#E4572E", "Safari", "com.apple.Safari", 10),
            text("https://velonorte.test/costa-3", "Safari", "com.apple.Safari", 17),
            ClipItem(kind: .image, image: "shop.png", app: "Safari", appID: "com.apple.Safari", date: now.addingTimeInterval(-1_800), pixelWidth: shop.width, pixelHeight: shop.height, bytes: 1, digest: "shop"),
            text(code, "Terminal", "com.apple.Terminal", 44),
            text("Kind regards,\nAna\nVelo Norte", "Mail", "com.apple.mail", 2_000, pinned: true),
            text("Calle de la Luna 14, 03001 Alicante", "Maps", "com.apple.Maps", 1_600),
            text("Frame S, M, L. Delivery in 4 days, test ride free for an hour.", "Notes", "com.apple.Notes", 1_700),
        ]), days: 30)
        let picture = NSImage(cgImage: shop, size: NSSize(width: shop.width, height: shop.height))
        model.picture = { $0.kind == .image ? picture : nil }
        stage.point(at: CGPoint(x: 1300, y: 860))
        let list = ClipboardPanel(model: model)
        list.show(on: stage.screen)
        defer { list.close() }
        for (scene, look) in [("clip-image" + end, ClipLook.image), ("clip-code" + end, .code)] where stage.wants(scene) {
            model.selection = model.shown.firstIndex { $0.look == look } ?? 0
            await stage.wait(1.2)
            try await stage.shoot(scene)
        }
    }
}
