import AppKit
import CapioCore
import SwiftUI

/// 1.0 scenes: the settings window, every page light and dark, and the update window in every state.
extension Snapshot {
    /// The real window, one picture per page; it must follow the height of the page and be born at it.
    static func settingsWindow(into dir: URL) async throws {
        defer { Prefs.defaults.set(LookChoice.auto.rawValue, forKey: Prefs.Key.look) }
        // A choice that is not the first one shows more: one app for the sound, and a clipboard history.
        Prefs.defaults.set(SystemAudio.app.rawValue, forKey: Prefs.Key.systemAudio)
        Prefs.defaults.set("com.apple.finder", forKey: Prefs.Key.systemAudioApp)
        var report: [String] = []
        for look in [LookChoice.light, .dark] {
            Prefs.defaults.set(look.rawValue, forKey: Prefs.Key.look)
            let (w, model) = SettingsWindow.make()
            aside(w)
            defer { w.orderOut(nil) }
            var pages: [CGFloat] = [], heights: [CGFloat] = []
            let follow = model.onHeight
            model.onHeight = { pages.append($0); follow?($0) }
            // Once more with room for all of a page that scrolls.
            let (whole, all) = SettingsWindow.make(tallest: 1_400)
            aside(whole)
            defer { whole.orderOut(nil) }
            for tab in [SettingsTab.recording, .shortcuts] {
                all.go(tab)
                try await Task.sleep(nanoseconds: 300_000_000)
                try save(try picture(of: whole), dir, "9-settings-\(look.rawValue)-\(tab.rawValue + 1)-\(tab.title.lowercased())-all")
            }
            model.isSeen = true
            for tab in SettingsTab.allCases {
                model.go(tab)
                let updates = UpdateController.shared
                if tab == .updates { updates.demo(updates.phase, waiting: look == .light ? "1.0.0" : nil) }
                try await Task.sleep(nanoseconds: 300_000_000)
                try save(try picture(of: w), dir, "9-settings-\(look.rawValue)-\(tab.rawValue + 1)-\(tab.title.lowercased())")
                heights.append(w.glassHeight)
            }
            report.append("\(look.rawValue): windows \(heights.map { Int($0) }) pages \(pages.map { Int($0) })")
            guard Set(heights).count > 1, heights.allSatisfy(SettingsWindow.heights.contains) else { throw SnapshotError("settings window does not follow its pages: \(heights)") }
            // Opened straight on Sharing it must already have the height of that page.
            let (direct, _) = SettingsWindow.make(.sharing)
            let born = direct.glassHeight
            aside(direct)
            try await Task.sleep(nanoseconds: 300_000_000)
            direct.orderOut(nil)
            report.append("opened on Sharing: \(Int(born)), then \(Int(direct.glassHeight))")
            guard abs(direct.glassHeight - heights[SettingsTab.sharing.rawValue]) < 2 else { throw SnapshotError("opened on Sharing at \(direct.glassHeight), page is \(heights[SettingsTab.sharing.rawValue])") }
        }
        try keys()
        try report.joined(separator: "\n").write(to: dir.appendingPathComponent("9-settings.txt"), atomically: true, encoding: .utf8)
    }

    /// The keys of an ordinary window work, though the app has no menu bar for them.
    private static func keys() throws {
        let (w, model) = SettingsWindow.make()
        func press(_ key: String, _ code: UInt16) -> Bool {
            guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: w.windowNumber, context: nil,
                                           characters: key, charactersIgnoringModifiers: key, isARepeat: false, keyCode: code) else { return false }
            return w.performKeyEquivalent(with: e)
        }
        aside(w)
        guard press("4", 21), model.tab == .recording else { throw SnapshotError("⌘4 does not open Recording: \(model.tab)") }
        guard press("w", 13), !w.isVisible else { throw SnapshotError("⌘W does not close the settings") }
        aside(w)
        w.cancelOperation(nil)
        guard !w.isVisible else { throw SnapshotError("Esc does not close the settings") }
    }

    static func updateWindow(into dir: URL) async throws {
        let model = UpdateController.shared, few = Self.release(notes: Array(Self.notes.prefix(3))), many = Self.release(notes: Self.notes), one = Self.release(notes: [Self.notes[0]])
        let phases: [(String, UpdateController.Phase)] = [
            ("offer", .available(few)), ("offer-one", .available(one)), ("offer-many", .available(many)), ("load", .downloading(few, 0.46)), ("ready", .ready(few)),
            ("checking", .checking), ("uptodate", .upToDate), ("failed", .failed("Could not check for updates", UpdateFailure.unavailable.localizedDescription)),
        ]
        defer { Prefs.defaults.set(LookChoice.auto.rawValue, forKey: Prefs.Key.look); Theme.applyLook() }
        let w = model.makeWindow()
        aside(w)
        defer { w.orderOut(nil) }
        for look in [LookChoice.light, .dark] {
            Prefs.defaults.set(look.rawValue, forKey: Prefs.Key.look)
            Theme.applyLook()
            for (name, phase) in phases {
                model.demo(phase)
                try await Task.sleep(nanoseconds: 300_000_000)
                try save(try picture(of: w), dir, "11-update-\(look.rawValue)-\(name)")
                guard w.glassHeight > 250, w.glassHeight <= UpdateView.tallest else { throw SnapshotError("update window \(name) is \(w.glassHeight) high") }
            }
        }
    }

    static func release(notes: [String]) -> UpdateInfo {
        UpdateInfo(version: "1.0.0", notes: notes, archive: URL(fileURLWithPath: "/"), signature: "", size: 24_000_000)
    }

    /// As long and as short as they come.
    static let notes = [
        "New: The camera goes where you want. Drag it to a corner, choose a shape.",
        "Everything you copied, back with ⇧⌘V. Search it, pin it, paste it.",
        "Light, dark and your own colour. In Settings, Appearance.",
        "Captures you throw away in Finder leave the overview right away, also when the overview is open, and the link that belongs to them is taken down after you say so, never by itself, as before.",
        "Full page: Capio scrolls and puts it together.",
        "GIFs longer than a minute no longer stutter at the end.",
        "The microphone shows that it hears you. Pick another one while you look.",
        "New: links work with your own server only.",
    ]

    private static func aside(_ w: NSWindow) {
        w.setFrameOrigin(NSPoint(x: -20_000, y: -20_000))
        w.orderFront(nil)
    }

    private static func picture(of w: ClearWindow) throws -> CGImage {
        guard let chrome = w.contentView?.superview, let image = try cache(chrome).cgImage,
              let glass = image.cropping(to: CGRect(x: 0, y: 0, width: image.width, height: Int(w.glassHeight * CGFloat(image.width) / w.frame.width))) else { throw SnapshotError("window has no frame view") }
        return glass
    }
}
