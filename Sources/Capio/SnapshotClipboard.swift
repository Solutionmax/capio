import AppKit
import CapioCore
import SwiftUI

/// 0.9.5 scenes: the clipboard list with made up copies, Settings, Clipboard switched on, and the webcam bubble of a
/// camera that gives no picture.
extension Snapshot {
    static func clipboardScenes(desktop: CGImage, into dir: URL) async throws {
        let now = Date()
        func text(_ s: String, _ app: String, _ minutes: Double, pinned: Bool = false) -> ClipItem {
            ClipItem(kind: .text, text: s, app: app, date: now.addingTimeInterval(-minutes * 60), pinned: pinned, bytes: s.utf8.count, digest: s)
        }
        let items = ClipRules.ordered([
            text("Hi Mara, the invoice for November is attached. Let me know if the amount for Casa Lumen looks right to you.", "Mail", 0),
            text("https://share.northwave.example/v/k3f9q2", "Capio", 4),
            ClipItem(kind: .image, image: "demo.png", app: "Capio", date: now.addingTimeInterval(-240), pixelWidth: 1240, pixelHeight: 680, bytes: 149_000, digest: "demo"),
            text("#5B5CF0", "Figma", 16),
            text("swift build -c release && ./snapshot.sh", "Terminal", 33),
            text("Calle de la Luna 14, 03001 Alicante", "Safari", 104, pinned: true),
            text("INV 2043 · Casa Lumen · € 467.50", "Numbers", 182),
        ])
        let model = ClipPanelModel(items: items, days: 30)
        let picture = NSImage(cgImage: desktop, size: NSSize(width: desktop.width, height: desktop.height))
        model.picture = { $0.kind == .image ? picture : nil }
        model.selection = 2
        try save(try await render(ClipPanelView(model: model).padding(24), settle: 0.8), dir, "17-clipboard-panel")
        model.filter = .links
        try save(try await render(ClipPanelView(model: model).padding(24), settle: 0.8), dir, "17-clipboard-panel-links")
        guard model.shown.count == 1, items.first?.pinned == true else { throw SnapshotError("clipboard list: links \(model.shown.count), pinned item not on top") }

        // Settings, Clipboard switched on, from a defaults suite of its own so the real settings stay untouched.
        let suite = "net.solutionmax.capio.snapshot"
        guard let store = UserDefaults(suiteName: suite) else { throw SnapshotError("no defaults suite") }
        store.removePersistentDomain(forName: suite)
        defer { store.removePersistentDomain(forName: suite) }
        store.set(true, forKey: Prefs.Key.clipOn)
        try save(try await render(SettingsPane(tab: .clipboard).defaultAppStorage(store), settle: 1.0), dir, "17-settings-clipboard-on")

        // No camera at all stands for one that sends nothing: after two seconds the bubble says so.
        let bubble = CameraBubble(frame: NSRect(x: -20_000, y: -20_000, width: 150, height: 150), device: nil)
        defer { bubble.shutDown() }
        guard let circle = bubble.contentView else { throw SnapshotError("webcam bubble has no view") }
        let said = { circle.subviews.compactMap { $0 as? NSTextField }.contains { !$0.isHidden && $0.stringValue == "No picture from this camera" } }
        guard !said() else { throw SnapshotError("webcam bubble: the notice shows before the camera had its two seconds") }
        try await Task.sleep(nanoseconds: UInt64((CameraBubble.patience + 0.3) * 1_000_000_000))
        guard said() else { throw SnapshotError("webcam bubble: no notice after two seconds without a picture") }
        circle.layoutSubtreeIfNeeded()
        guard let image = try cache(circle).cgImage else { throw SnapshotError("webcam bubble: no image") }
        try save(image, dir, "17-camera-no-picture")
    }
}
