import AppKit
import CapioCore
import PDFKit

/// Scene: what the bar does besides counting, copying and both ways to save, and a guide of a large window that is too long
/// for one picture.
@MainActor
enum GuideSaveScene {
    static func play(_ stage: SceneStage, _ library: Library) async throws {
        try await bar(stage, library)
        let pane = try await GuideScenes.opened()
        await stage.wait(1)
        try await save(pane, stage, library)
        try await long(stage, library)
    }

    /// The page and its files alone, for a Mac where a question of macOS lies over the stage.
    static func withoutClicks(_ stage: SceneStage) async throws {
        let library = Library()
        GuideScenes.tell("page order.html")
        await stage.wait(1.2)
        let clicks = [CGPoint(x: 653, y: 155), CGPoint(x: 310, y: 319), CGPoint(x: 315, y: 488)]
        StepGuide.open(StepModel(Guide(steps: try await steps(at: clicks, stage))), library: library)
        let pane = try await GuideScenes.opened()
        await stage.wait(1)
        try await save(pane, stage, library)
        GuideScenes.tell("page web.html")
    }

    /// Steps of the whole screen as it is now, through the streams the guide looks with.
    private static func steps(at clicks: [CGPoint], _ stage: SceneStage) async throws -> [GuideStep] {
        let watch = StepWatch()
        try await watch.start()
        await stage.wait(0.6)
        let taken = await watch.picture(of: stage.screen.displayID.map(CGDisplayBounds) ?? .zero, before: ProcessInfo.processInfo.systemUptime)
        watch.stop()
        guard let screen = taken, let shot = StepShot(screen.image, scale: screen.scale) else { throw Scenes.Failure(errorDescription: "no picture of the screen") }
        return clicks.map { GuideStep(id: UUID(), press: .click, shot: shot, click: $0, window: nil, app: nil, busy: StepArrow.busy(in: screen.image, scale: screen.scale, at: $0)) }
    }

    private static func expect(_ ok: Bool, _ what: String) throws { if !ok { throw Scenes.Failure(errorDescription: what) } }

    /// Take one out, pause, continue, and Esc that only asks when there is something to lose.
    private static func bar(_ stage: SceneStage, _ library: Library) async throws {
        stage.point(at: CGPoint(x: 940, y: 780))
        StepGuide.start(library: library)
        guard let run = StepGuide.current else { throw Scenes.Failure(errorDescription: "the guide did not start") }
        let m = run.bar.model
        try expect(await GuideScenes.until { m.stage == .watching }, "the guide does not watch")
        await stage.wait(0.5)
        for p in [CGPoint(x: 672, y: 155), CGPoint(x: 594, y: 420)] { try await GuideScenes.post(.click(p), stage); await stage.wait(1.1) }
        try expect(run.count == 2, "two clicks made \(run.count) steps")
        m.onUndo()
        await stage.wait(0.4)
        try expect(run.count == 1 && m.count == 1 && m.pictures.count == 1, "undo left \(run.count) steps")
        m.onPause()
        try await GuideScenes.post(.click(CGPoint(x: 594, y: 420)), stage)
        await stage.wait(1.1)
        try expect(run.count == 1, "a click while it was paused made a step")
        try await stage.shoot("guide-bar-paused")
        m.onPause()
        try await GuideScenes.post(.click(CGPoint(x: 594, y: 420)), stage)
        await stage.wait(1.1)
        try expect(run.count == 2, "after the pause there are \(run.count) steps")
        try expect(!StepGuide.leave() && m.stage == .asking && StepGuide.isRunning, "it went away without asking")
        m.onBack()
        StepGuide.finish()
    }

    private static func save(_ pane: StepPane, _ stage: SceneStage, _ library: Library) async throws {
        let m = pane.model, before = library.records.count
        m.type(.head, in: nil)
        m.typed("Put a bike in your cart")
        m.endTyping()
        try await unread(pane, stage)
        // What is covered in the pictures is not in the name of the file either.
        m.hide(true)
        if let email = await covered(m) {
            m.type(.head, in: nil)
            m.typed("Mail \(email)")
            pane.savePDF()
            let masked = Prefs.folder.appendingPathComponent("Mail Email.pdf")
            let named = await GuideScenes.until { FileManager.default.fileExists(atPath: masked.path) }
            let all = (try? FileManager.default.contentsOfDirectory(atPath: Prefs.folder.path)) ?? []
            try expect(named && !all.contains { $0.contains("@") }, "the PDF has a private detail in its name: \(all)")
        }
        m.hide(false)
        m.type(.head, in: nil)
        m.typed("Put a bike in your cart")
        m.endTyping()
        let general = NSPasteboard.general.changeCount
        pane.copyPicture()
        try expect(await GuideScenes.until { !m.hasUnsaved }, "copied, and still asks")
        let copied = Clipboard.board.data(forType: .png).flatMap { NSBitmapImageRep(data: $0) }
        try expect(copied?.pixelsWide == 1720, "the guide is not on the clipboard")
        pane.savePicture()
        await stage.wait(0.9)
        try await stage.shoot("guide-save-picture")
        try expect(await GuideScenes.until { library.records.count == before + 1 }, "the guide is not in the history")
        guard let r = library.records.first else { return }
        try expect(!m.hasUnsaved, "saved, and still asks")
        m.shift(m.guide.steps[0].id, by: 1)
        try expect(m.hasUnsaved, "changed after it was saved, and does not ask")
        pane.savePDF()
        let place = Prefs.folder.appendingPathComponent("Put a bike in your cart.pdf")
        try expect(await GuideScenes.until { FileManager.default.fileExists(atPath: place.path) && !m.hasUnsaved }, "no PDF in the folder")
        try expect(library.records.count == before + 1, "the PDF is in the history")
        try expect(NSPasteboard.general.changeCount == general, "the clipboard of this Mac changed")
        try stage.note("copied: \(copied?.pixelsWide ?? 0) x \(copied?.pixelsHigh ?? 0), history: \(r.kind) \(r.pixelWidth) x \(r.pixelHeight), pdf: \(PDFDocument(url: place)?.pageCount ?? 0) page", "guide-save-files")
        try expect(StepGuide.leave(), "it did not close")
        try expect(await GuideScenes.until { StepGuide.pane == nil }, "the page is still there")
        await stage.wait(0.6)
    }

    private static func covered(_ m: StepModel) async -> String? {
        await m.read()
        return m.guide.steps.lazy.flatMap { m.covered($0.id) }.first { $0.kind == .email }?.text
    }

    /// A step that can not be read is not one without private details: no file as long as it has to hide them.
    private static func unread(_ pane: StepPane, _ stage: SceneStage) async throws {
        let m = pane.model
        OCR.isDemoFailing = true
        await m.forgetRead()
        m.hide(true)
        try expect(await GuideScenes.until { m.isUnread }, "it does not say that it could not read a step")
        await stage.wait(0.7)
        try await stage.shoot("guide-unread")
        try expect(await m.export() == nil && m.hasUnsaved, "it made a file with private details in it")
        OCR.isDemoFailing = false
        try expect(await m.export() != nil && !m.isUnread, "it does not try again")
        m.hide(false)
        Toast.shared.hide()
        await stage.wait(0.5)
    }

    private static func long(_ stage: SceneStage, _ library: Library) async throws {
        let steps = try await steps(at: Array(repeating: CGPoint(x: 594, y: 420), count: 60), stage)
        let m = StepModel(Guide(steps: steps))
        StepGuide.open(m, library: library)
        let pane = try await GuideScenes.opened()
        await stage.wait(1.2)
        try await stage.shoot("guide-large-close")
        m.toggleWhole(steps[0].id)
        await stage.wait(0.8)
        try await stage.shoot("guide-large-whole")
        try expect(!pane.fits, "sixty steps fit in one picture")
        await stage.wait(0.6)
        try await stage.shoot("guide-too-long")
        let from = Date(), pdf = await m.export()?.pdf()
        try stage.note("60 steps: \(pdf.flatMap(PDFDocument.init)?.pageCount ?? 0) pages, \((pdf?.count ?? 0) / 1024) kB, \(String(format: "%.1f", Date().timeIntervalSince(from))) s", "guide-large-files")
        m.took(.pdf)
        try expect(StepGuide.leave(), "it did not close")
        await stage.wait(0.6)
    }
}
