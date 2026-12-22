import AppKit
import CapioCore

/// Scenes: choosing with drawings, the colour panel, setting up a video with the webcam, recording, and the bar out of the way.
@MainActor
enum BarScenes {
    static func play(_ stage: SceneStage) async throws {
        let choosing = ["s2-choose", "ink-panel", "rec-ready", "rec-on", "rec-mini"].filter(stage.wants)
        guard !choosing.isEmpty else { return }
        // Nobody is listened to or filmed for a picture: the levels are made up and the webcam is a drawing.
        Prefs.micChoice = .off
        Prefs.defaults.set(false, forKey: Prefs.Key.camOn)
        Prefs.defaults.set(true, forKey: Prefs.Key.camBlur)
        // The product on the page of the stage.
        let size = stage.screen.frame.size, area = CGRect(x: 86, y: 170, width: 772, height: 316)
        stage.point(at: CGPoint(x: size.width - 40, y: size.height - 120))
        guard let shot = try await ScreenGrabber.grabAll().first(where: { $0.screen.displayID == stage.screen.displayID }) else {
            throw Scenes.Failure(errorDescription: "no picture of the screen")
        }
        let c = Choosing(shots: [shot], mode: .capture), canvas = c.windows[0].canvas, bar = c.bar.model
        c.show()
        defer { c.ready?.shutDown(); c.bar.hide(); c.close(fading: false) }
        canvas.demo(selection: area, annotations: marks)
        bar.tools.pick(.arrow)
        await stage.wait(1)
        if stage.wants("s2-choose") { try await stage.shoot("s2-choose") }

        if stage.wants("ink-panel") {
            bar.tools.set(RGBA(hex: 0xE62274))
            bar.tools.showsColours = true
            await stage.wait(0.9)
            try await stage.shoot("ink-panel")
            bar.tools.showsColours = false
            await stage.wait(0.3)
        }

        guard ["rec-ready", "rec-on", "rec-mini"].contains(where: stage.wants) else { return }
        bar.pick(.screencast)
        guard let step = c.ready, let person = drawPerson() else { throw Scenes.Failure(errorDescription: "no recording to set up") }
        let feed = CameraFeed(device: nil)
        step.show(feed)
        step.model.mic = .systemDefault
        step.model.micLevel = 0.62
        step.model.computer = .all
        step.camera?.hear(0.62)
        step.camera?.demoStrip()
        await stage.wait(0.5)
        feed.show(person)
        await stage.wait(0.5)
        if stage.wants("rec-ready") { try await stage.shoot("rec-ready") }
        try await recording(stage, c, step, area: area, person: person)
    }

    private static func recording(_ stage: SceneStage, _ c: Choosing, _ step: ReadyStep, area: CGRect, person: CGImage) async throws {
        guard stage.wants("rec-on") || stage.wants("rec-mini") else { return }
        let model = RecordingModel(kind: .screencast), bubble = step.takeCamera()
        model.elapsed = 47
        model.hasComputer = true
        model.computerLevel = 0.5
        model.camOn = true
        model.camera = bubble?.feed
        model.demo(level: 0.6, wave: (0..<15).map { 0.2 + 0.7 * abs(sin(Float($0) * 0.8)) })
        c.close(fading: false)
        let edge = RecordingEdge(screen: stage.screen.frame, area: area, radius: 10)
        edge.show()
        bubble?.show(level: .statusBar)
        c.bar.model.recording = model
        c.bar.model.set(stage: .recording)
        defer { edge.orderOut(nil); bubble?.shutDown() }
        await stage.wait(0.6)
        bubble?.feed.show(person)
        await stage.wait(0.4)
        if stage.wants("rec-on") { try await stage.shoot("rec-on") }
        guard stage.wants("rec-mini") else { return }
        c.bar.model.set(mini: true)
        await stage.wait(0.8)
        try await stage.shoot("rec-mini")
    }

    /// Something of everything, in three colours: a box around the button, an arrow to the price and what is up with it.
    private static let marks = [
        Annotation(tool: .rectangle, color: Palette.green, points: [CGPoint(x: 522, y: 388), CGPoint(x: 666, y: 453)]),
        Annotation(tool: .arrow, color: Palette.indigo, points: [CGPoint(x: 742, y: 356), CGPoint(x: 616, y: 323)]),
        Annotation(tool: .text, color: Palette.red, points: [CGPoint(x: 706, y: 372)], text: "New price"),
    ]

    /// Head and shoulders in a room, for a Mac without a camera.
    static func drawPerson() -> CGImage? {
        guard let ctx = CGContext(data: nil, width: 640, height: 480, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue),
              let room = CGGradient(colorsSpace: nil, colors: [RGBA(hex: 0xD9C7AE).cgColor, RGBA(hex: 0x8FA9A6).cgColor] as CFArray, locations: nil) else { return nil }
        ctx.drawLinearGradient(room, start: .zero, end: CGPoint(x: 640, y: 480), options: [])
        ctx.setFillColor(RGBA(hex: 0x2F6F73).cgColor)
        ctx.fillEllipse(in: CGRect(x: 130, y: -190, width: 380, height: 360))
        ctx.setFillColor(RGBA(hex: 0xD99E7B).cgColor)
        ctx.fill(CGRect(x: 283, y: 130, width: 74, height: 70))
        ctx.setFillColor(RGBA(hex: 0x3A2A22).cgColor)
        ctx.fillEllipse(in: CGRect(x: 217, y: 188, width: 206, height: 230))
        ctx.setFillColor(RGBA(hex: 0xE8B18F).cgColor)
        ctx.fillEllipse(in: CGRect(x: 237, y: 168, width: 166, height: 206))
        ctx.setFillColor(RGBA(hex: 0x3A2A22).cgColor)
        for x in [282.0, 344.0] { ctx.fillEllipse(in: CGRect(x: x, y: 268, width: 14, height: 16)) }
        ctx.setStrokeColor(RGBA(hex: 0x9C4A3C).cgColor)
        ctx.setLineWidth(6)
        ctx.setLineCap(.round)
        ctx.addArc(center: CGPoint(x: 320, y: 236), radius: 30, startAngle: .pi * 1.2, endAngle: .pi * 1.8, clockwise: false)
        ctx.strokePath()
        return ctx.makeImage()
    }
}
