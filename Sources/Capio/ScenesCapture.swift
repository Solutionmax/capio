import AppKit
import AVFoundation
import CapioCore

/// Scenes: the new capture card, full page, trim. On the stage: a shop page that really scrolls, and a chat.
@MainActor
enum CaptureScenes {
    /// The part of the shop page that scrolls, and all of its window (screen points, top left origin).
    private static let page = CGRect(x: 72, y: 126, width: 800, height: 542), window = CGRect(x: 72, y: 78, width: 800, height: 590)

    static func play(_ stage: SceneStage) async throws {
        let mine = ["card", "card-link", "page-half", "page-card", "trim"].filter(stage.wants)
        guard !mine.isEmpty else { return }
        let library = Library()
        stage.point(at: CGPoint(x: 700, y: 820))
        await stage.wait(0.5)
        if stage.wants("card") || stage.wants("card-link") { try await card(stage, library) }
        if stage.wants("page-half") || stage.wants("page-card") { try await fullPage(stage, library) }
        if stage.wants("trim") { try await trim(stage) }
    }

    private static func cocoa(_ r: CGRect, _ stage: SceneStage) -> CGRect {
        CGRect(x: stage.screen.frame.minX + r.minX, y: stage.screen.frame.maxY - r.maxY, width: r.width, height: r.height)
    }

    private static func picture(of r: CGRect, _ stage: SceneStage) async throws -> CGImage {
        guard let shot = try await ScreenGrabber.grabAll().first(where: { $0.screen.displayID == stage.screen.displayID }),
              let image = Exporter.render(shot.image, selection: r, scale: shot.scale, annotations: []) else { throw Scenes.Failure(errorDescription: "no picture of the screen") }
        return image
    }

    private static func card(_ stage: SceneStage, _ library: Library) async throws {
        let image = try await picture(of: window, stage)
        Flight.launch(image, from: cocoa(window, stage), radius: 20)
        library.saveScreenshot(image, scale: stage.screen.backingScaleFactor)
        try await landed(stage)
        if stage.wants("card") { try await stage.shoot("card") }
        if stage.wants("card-link"), let record = Toast.shared.record {
            // Nothing is uploaded for a picture.
            Toast.shared.showUploading(kind: .screenshot, thumbnail: Toast.shared.thumbnail, record: record)
            Toast.shared.showLink("https://files.example.net/v/k3x9m2p7qa", record: record)
            await stage.wait(0.7)
            try await stage.shoot("card-link")
        }
        Toast.shared.hide()
        await stage.wait(0.5)
    }

    private static func landed(_ stage: SceneStage) async throws {
        for _ in 0..<80 where !(Toast.shared.isShown && Toast.shared.isLanded) { await stage.wait(0.1) }
        guard Toast.shared.isShown, Toast.shared.isLanded else { throw Scenes.Failure(errorDescription: "the card did not come") }
        await stage.wait(0.9)
    }

    /// The real loop on the real page.
    private static func fullPage(_ stage: SceneStage, _ library: Library) async throws {
        var isDone = false
        PageCapture.start(on: stage.screen, area: page, library: library) { isDone = true }
        guard let run = PageCapture.current else { throw Scenes.Failure(errorDescription: "full page did not start") }
        for _ in 0..<200 where run.stitcher.parts < 3 && !isDone { await stage.wait(0.03) }
        await stage.wait(0.12)
        if stage.wants("page-half") { try await stage.shoot("page-half") }
        for _ in 0..<300 where !isDone { await stage.wait(0.1) }
        try await landed(stage)
        if stage.wants("page-card") { try await stage.shoot("page-card") }
        Toast.shared.hide()
        await stage.wait(0.5)
    }

    /// Six seconds of the shop window, with a made up sound. Return saves the part between the grips.
    private static func trim(_ stage: SceneStage) async throws {
        let file = Prefs.folder.deletingLastPathComponent().appendingPathComponent("scene.mp4")
        _ = try await Snapshot.writeTestVideo(to: file, over: try await picture(of: window, stage), seconds: 6, isPlain: true)
        var result: TrimStrip.Result?
        let front = NSWorkspace.shared.frontmostApplication?.processIdentifier
        TrimStrip.show(video: file, area: cocoa(window, stage), screen: stage.screen) { result = $0 }
        guard let strip = TrimStrip.current else { throw Scenes.Failure(errorDescription: "no strip") }
        for _ in 0..<60 where strip.model.wave.isEmpty { await stage.wait(0.1) }
        await strip.model.demo(range: TrimRange(start: 1, end: 4.4), playhead: 1.6)
        strip.model.look(at: 1.6)
        await stage.wait(0.8)
        try await stage.shoot("trim")
        guard let key = NSApp.keyWindow, let enter = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: key.windowNumber,
                                                                     context: nil, characters: "\r", charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)
        else { throw Scenes.Failure(errorDescription: "the trim strip does not have the keyboard") }
        guard NSWorkspace.shared.frontmostApplication?.processIdentifier == front else { throw Scenes.Failure(errorDescription: "the trim strip took the front from the app there") }
        NSApp.postEvent(enter, atStart: false)
        for _ in 0..<20 where result == nil { await stage.wait(0.1) }
        guard case .keep(let part?) = result, abs(part.lowerBound - 1) < 0.01, abs(part.upperBound - 4.4) < 0.01, TrimStrip.current == nil
        else { strip.finish(.delete); throw Scenes.Failure(errorDescription: "Return kept \(String(describing: result))") }
        await stage.wait(0.4)
        Flight.cancel()
        try? FileManager.default.removeItem(at: file)
    }
}
