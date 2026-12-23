import AppKit
import CapioCore

/// Scenes: a screenshot on a background in the large view, what is saved of it, and a window that brings its own shadow.
@MainActor
enum BackgroundScenes {
    static func play(_ stage: SceneStage) async throws {
        guard stage.wants("background") else { return }
        guard let shot = try await ScreenGrabber.grabAll().first(where: { $0.screen.displayID == stage.screen.displayID }),
              let shop = shot.image.cropping(to: CGRect(x: 80, y: 86, width: 784, height: 574).applying(CGAffineTransform(scaleX: shot.scale, y: shot.scale))) else {
            throw Scenes.Failure(errorDescription: "no picture of the screen")
        }
        Prefs.defaults.removeObject(forKey: Prefs.Key.background)
        let library = try await DemoCaptures.fill(from: shot.image, scale: shot.scale)
        stage.point(at: CGPoint(x: 1300, y: 860))
        let look = try await open(shop, shot.scale, library, stage), m = look.model.background, p = look.picture!
        p.demo([
            Annotation(tool: .rectangle, color: Palette.indigo, points: [CGPoint(x: p.size.width * 0.562, y: p.size.height * 0.528), CGPoint(x: p.size.width * 0.744, y: p.size.height * 0.638)]),
            Annotation(tool: .number, color: Palette.indigo, points: [CGPoint(x: p.size.width * 0.744, y: p.size.height * 0.528)], number: 1),
        ])
        m.toggle()
        await stage.wait(1)
        try await stage.shoot("background")
        for fill in [BackgroundFill.morning, .sea, .coral, .sage, .white, .dark, .own] {
            m.pick(fill)
            await stage.wait(0.7)
            try await stage.shoot("background-" + fill.rawValue)
        }
        m.set(space: 0.28, corners: 0.06)
        await stage.wait(0.7)
        try await stage.shoot("background-wide")
        m.set(space: 0.05, corners: 0, shadow: false)
        m.pick(.coral)
        await stage.wait(0.7)
        try await stage.shoot("background-tight")
        m.pick(nil)
        await stage.wait(0.7)
        try await stage.shoot("background-none")
        m.set(space: 0.11, corners: 0.022, shadow: true)
        m.pick(.lavender)
        m.close()
        await stage.wait(0.7)
        try await stage.shoot("background-closed")
        try await save(look, shop, library, stage)
        try await cut(shop, shot.scale, library, stage)
        try await hidden(library, stage)
    }

    private static func open(_ image: CGImage, _ scale: CGFloat, _ library: Library, _ stage: SceneStage) async throws -> Look {
        let before = library.records.count
        library.saveScreenshot(image, scale: scale)
        for _ in 0..<100 where library.records.count == before { await stage.wait(0.05) }
        guard library.records.count == before + 1, let r = library.records.first else { throw Scenes.Failure(errorDescription: "the picture is not in the history") }
        let spot = CGRect(origin: stage.cocoa(CGPoint(x: 1120, y: 860)), size: CGSize(width: 280, height: 200))
        guard Look.open(r, library: library, home: LookHome(place: { spot }, copyPlace: { _ in spot }, delete: { _ in }), on: stage.screen), let look = Look.current else {
            throw Scenes.Failure(errorDescription: "no large view")
        }
        for _ in 0..<100 where look.picture?.image == nil { await stage.wait(0.05) }
        await stage.wait(1)
        guard look.picture?.image != nil else { throw Scenes.Failure(errorDescription: "the picture is not read") }
        return look
    }

    /// Leaving asks, saving makes a second screenshot and leaves the first one alone.
    private static func save(_ look: Look, _ shop: CGImage, _ library: Library, _ stage: SceneStage) async throws {
        guard !Look.leave(), look.model.asks else { throw Scenes.Failure(errorDescription: "it closed without asking") }
        await stage.wait(0.5)
        try await stage.shoot("background-ask")
        look.model.asks = false
        guard let out = await look.exported(), let png = Exporter.png(out, scale: 2) else { throw Scenes.Failure(errorDescription: "no file") }
        try stage.keep(png, "background-export.png")
        look.model.onCopy()
        for _ in 0..<100 where look.model.hasUnsaved { await stage.wait(0.05) }
        guard let copied = Clipboard.board.data(forType: .png).flatMap({ NSBitmapImageRep(data: $0) }), copied.pixelsWide == out.width else { throw Scenes.Failure(errorDescription: "not copied with its background") }
        let before = library.records.count, original = try Data(contentsOf: look.model.url)
        look.model.onDone()
        await stage.wait(0.35)
        try await stage.shoot("background-fly")
        for _ in 0..<100 where library.records.count == before || Look.current != nil { await stage.wait(0.05) }
        guard library.records.count == before + 1, Look.current == nil, let r = library.records.first else { throw Scenes.Failure(errorDescription: "not saved as a new screenshot") }
        guard try Data(contentsOf: look.model.url) == original else { throw Scenes.Failure(errorDescription: "the original changed") }
        try stage.note("picture \(shop.width) x \(shop.height), export \(out.width) x \(out.height), saved \(r.pixelWidth) x \(r.pixelHeight), original unchanged", "background-files")
    }

    /// Private details that are covered stay covered on a background, and the pill goes along with the picture.
    private static func hidden(_ library: Library, _ stage: SceneStage) async throws {
        GuideScenes.tell("page order.html")
        await stage.wait(1.2)
        guard let shot = try await ScreenGrabber.grabAll().first(where: { $0.screen.displayID == stage.screen.displayID }),
              let page = shot.image.cropping(to: CGRect(x: 80, y: 86, width: 784, height: 574).applying(CGAffineTransform(scaleX: shot.scale, y: shot.scale))) else { throw Scenes.Failure(errorDescription: "no picture of the order") }
        GuideScenes.tell("page web.html")
        let look = try await open(page, shot.scale, library, stage), p = look.picture!
        for _ in 0..<200 where look.pill == nil { await stage.wait(0.05) }
        guard look.pill != nil else { throw Scenes.Failure(errorDescription: "nothing private found") }
        p.hidePrivate()
        look.model.background.toggle()
        await stage.wait(1.4)
        try await stage.shoot("background-hidden")
        guard let out = await look.exported(), let png = Exporter.png(out, scale: shot.scale) else { throw Scenes.Failure(errorDescription: "no file") }
        try stage.keep(png, "background-hidden-export.png")
        let left = PrivateFinder.find(in: OCR.lines(in: out))
        guard left.isEmpty else { throw Scenes.Failure(errorDescription: "\(left.count) private details can still be read") }
        look.model.onDiscard()
        await stage.wait(0.8)
    }

    /// A window as Capio takes it: round corners and a shadow of its own on nothing.
    private static func cut(_ shop: CGImage, _ scale: CGFloat, _ library: Library, _ stage: SceneStage) async throws {
        let edge = Int(56 * scale), w = shop.width + 2 * edge, h = shop.height + 2 * edge
        guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return }
        let r = CGRect(x: edge, y: edge, width: shop.width, height: shop.height), path = CGPath(roundedRect: r, cornerWidth: 20 * scale, cornerHeight: 20 * scale, transform: nil)
        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -14 * scale), blur: 38 * scale, color: CGColor(gray: 0, alpha: 0.5))
        ctx.addPath(path)
        ctx.fillPath()
        ctx.restoreGState()
        ctx.addPath(path)
        ctx.clip()
        ctx.draw(shop, in: r)
        guard let image = ctx.makeImage() else { return }
        let look = try await open(image, scale, library, stage)
        look.model.background.toggle()
        await stage.wait(1)
        guard look.model.isCut else { throw Scenes.Failure(errorDescription: "see through edges not seen") }
        try await stage.shoot("background-cut")
        if let out = await look.exported(), let png = Exporter.png(out, scale: scale) { try stage.keep(png, "background-cut-export.png") }
        look.model.onDiscard()
        await stage.wait(0.8)
        guard Look.current == nil else { throw Scenes.Failure(errorDescription: "it did not close") }
    }
}
