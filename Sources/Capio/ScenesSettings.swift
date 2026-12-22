import AppKit
import CapioCore

/// Scenes: settings and the update window, in the middle of the screen.
@MainActor
enum SettingsScenes {
    static func play(_ stage: SceneStage) async throws {
        let pages: [(String, SettingsTab, LookChoice)] = [
            ("set-look", .look, .light), ("set-look-dark", .look, .dark), ("set-general", .general, .light), ("set-shots", .screenshots, .light),
            ("set-recording", .recording, .light), ("set-recording-dark", .recording, .dark), ("set-clipboard", .clipboard, .light), ("set-sharing", .sharing, .light),
            ("set-shortcuts", .shortcuts, .light), ("set-updates", .updates, .light),
        ]
        ClearWindow.icon = { NSRect(origin: stage.cocoa(CGPoint(x: stage.screen.frame.width - 186, y: 32)), size: CGSize(width: 20, height: 32)) }
        defer { Prefs.defaults.set(LookChoice.auto.rawValue, forKey: Prefs.Key.look) }
        stage.point(at: CGPoint(x: 40, y: stage.screen.frame.height - 40))
        for (name, tab, look) in pages where stage.wants(name) {
            Prefs.defaults.set(look.rawValue, forKey: Prefs.Key.look)
            let (window, model) = SettingsWindow.make(tab), feed = CameraFeed(device: nil)
            model.demoCamera = feed

            if tab == .updates { UpdateController.shared.demo(.checking, waiting: "1.0.0") }
            window.open()
            await stage.wait(0.9)
            if tab == .recording, let person = BarScenes.drawPerson() {
                feed.look(blurred: true, mirrored: true) // only frames that went through the blur can be drawn ones
                feed.show(person)
            }
            await stage.wait(0.5)
            try await stage.shoot(name)
            window.close()
            await stage.wait(0.4)
        }
        try await update(stage)
    }

    private static func update(_ stage: SceneStage) async throws {
        let model = UpdateController.shared, info = Snapshot.release(notes: Array(Snapshot.notes.prefix(3)))
        let steps: [(String, UpdateController.Phase)] = [("update-offer", .available(info)), ("update-load", .downloading(info, 0.46)), ("update-ready", .ready(info))]
        guard steps.contains(where: { stage.wants($0.0) }) else { return }
        Prefs.defaults.set(LookChoice.light.rawValue, forKey: Prefs.Key.look)
        for (name, phase) in steps where stage.wants(name) {
            model.demo(phase)
            model.makeWindow().open()
            await stage.wait(1.4)
            try await stage.shoot(name)
        }
        model.demo(.checking)
        model.close()
    }
}
