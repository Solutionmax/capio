import AppKit
import ApplicationServices
import CapioCore

/// `Capio --clipboard-check <dir>` (with CAPIO_DATA_DIR set): the clipboard history against the real clipboard.
/// A text, a password, a screenshot saved the way a capture is saved, the same text again; then the real list, opened
/// and driven with key presses. `clipboard-check.txt` says what was seen. What was on the clipboard (its text) is put back.
@MainActor
enum ClipboardCheck {
    struct Failure: LocalizedError { let errorDescription: String? }

    static func runIfAsked() -> Bool {
        let args = CommandLine.arguments
        guard let i = args.firstIndex(of: "--clipboard-check"), i + 1 < args.count else { return false }
        guard Prefs.dataDir != nil else {
            log.error("--clipboard-check needs CAPIO_DATA_DIR, so the real history stays untouched")
            exit(2)
        }
        let dir = URL(fileURLWithPath: args[i + 1], isDirectory: true)
        Snapshot.stayAwake()
        Task {
            let pb = NSPasteboard.general
            let before = pb.string(forType: .string)
            var lines: [String] = []
            var failure: String?
            do { try await run(&lines) } catch { failure = error.localizedDescription }
            pb.clearContents()
            if let before { pb.setString(before, forType: .string) }
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try? (lines.joined(separator: "\n") + "\n").write(to: dir.appendingPathComponent("clipboard-check.txt"), atomically: true, encoding: .utf8)
            try? (failure ?? "ok").appending("\n").write(to: dir.appendingPathComponent(failure == nil ? "DONE.txt" : "FAILED.txt"), atomically: true, encoding: .utf8)
            exit(failure == nil ? 0 : 1)
        }
        return true
    }

    private static func run(_ lines: inout [String]) async throws {
        let keeper = ClipboardKeeper.shared
        let pb = NSPasteboard.general
        func expect(_ ok: Bool, _ what: String) throws {
            lines.append("\(ok ? "PASS" : "FAIL") \(what)")
            if !ok { throw Failure(errorDescription: what) }
        }
        func until(_ ready: @autoclosure () -> Bool) async -> Bool {
            for _ in 0..<200 where !ready() { try? await Task.sleep(nanoseconds: 20_000_000) }
            return ready()
        }
        lines.append("macOS \(ProcessInfo.processInfo.operatingSystemVersionString), Accessibility allowed: \(AXIsProcessTrusted())")
        // macOS 15.4 and later can ask before an app reads the clipboard without a paste by the user.
        if #available(macOS 15.4, *) {
            lines.append("clipboard access for this app: \(NSPasteboard.general.accessBehavior.rawValue) (0 default, 1 ask, 2 always allow, 3 always deny)")
        }
        keeper.apply(on: true)

        let text = "Capio clipboard check \(UUID().uuidString)"
        pb.clearContents()
        pb.setString(text, forType: .string)
        try expect(await until(keeper.items.first?.text == text), "a copied text is remembered (from \"\(keeper.items.first?.app ?? "")\")")

        pb.clearContents()
        pb.setString("hunter2 \(UUID().uuidString)", forType: .string)
        pb.setString("", forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType"))
        // Looked at right away: a tool that shares the clipboard (AnyDesk on the test Mac) writes the copy again a moment
        // later without the mark. That second copy must be skipped too.
        keeper.poll()
        let marked = pb.changeCount
        try? await Task.sleep(nanoseconds: 1_500_000_000)
        try expect(keeper.items.count == 1, "a copy marked as a password is skipped\(pb.changeCount == marked ? "" : ", also when another app writes it again without the mark")")

        // A screenshot the way a capture ends: saved by the library, which puts it on the clipboard.
        let library = Library()
        guard let shot = picture() else { throw Failure(errorDescription: "no test picture") }
        library.saveScreenshot(shot, scale: 1)
        try expect(await until(library.records.first != nil), "the screenshot is saved")
        let file = try Data(contentsOf: library.url(for: library.records[0]))
        let type = NSPasteboard.PasteboardType(Prefs.imageFormat == .png ? "public.png" : "public.jpeg")
        try expect(pb.data(forType: type) == file && pb.canReadObject(forClasses: [NSImage.self]),
                   "a saved screenshot is on the clipboard: the file's own bytes (\(type.rawValue), \(file.count) bytes) and a picture")
        try expect(await until(keeper.items.first?.kind == .image), "the screenshot is remembered as a picture")
        let image = keeper.items[0]
        try expect(image.app == "Capio" && image.pixelWidth == shot.width && image.pixelHeight == shot.height,
                   "it is named as Capio's, \(image.pixelWidth) × \(image.pixelHeight)")

        pb.clearContents()
        pb.setString(text, forType: .string)
        try expect(await until(keeper.items.first?.text == text) && keeper.items.count == 2, "the same text again moves up, no second row")

        let folder = Prefs.clipboardURL.deletingLastPathComponent().appendingPathComponent("clipboard")
        let mode = { (path: String) in (try? FileManager.default.attributesOfItem(atPath: path)[.posixPermissions] as? Int) ?? -1 }
        let png = folder.appendingPathComponent(image.image ?? "none").path
        try expect(mode(Prefs.clipboardURL.path) == 0o600 && mode(folder.path) == 0o700 && mode(png) == 0o600,
                   "only the user can read the history (index 600, folder 700, picture 600)")

        // A long text: the list holds its start, a pick gives all of it back.
        let long = text + String(repeating: " lorem ipsum dolor sit amet", count: 400)
        pb.clearContents()
        pb.setString(long, forType: .string)
        try expect(await until(keeper.items.first?.body != nil), "a long text is remembered with its start in the list (\(keeper.items.first?.text.count ?? 0) of \(long.count) characters)")
        let longItem = keeper.items[0]
        let indexBytes = (try? Data(contentsOf: Prefs.clipboardURL).count) ?? -1
        try expect(mode(folder.appendingPathComponent(longItem.body ?? "none").path) == 0o600 && indexBytes < 4_000, "its text is in a file of its own (600); the index is \(indexBytes) bytes")
        pb.clearContents()
        try expect(keeper.write(longItem) && pb.string(forType: .string) == long, "picking it puts the whole text back on the clipboard")
        // A tool that shares the clipboard writes the pick once more: that lands on the row while it is still there.
        try? await Task.sleep(nanoseconds: 1_000_000_000)
        keeper.remove(longItem)
        try expect(keeper.items.count == 2 && !FileManager.default.fileExists(atPath: folder.appendingPathComponent(longItem.body ?? "none").path), "removing it removes its file")

        try expect(keeper.write(image) && pb.data(forType: .png) == (try Data(contentsOf: URL(fileURLWithPath: png))),
                   "picking the picture puts the same PNG back on the clipboard")
        try? await Task.sleep(nanoseconds: 1_000_000_000)
        try expect(keeper.items.count == 2 && keeper.items.first?.text == text, "a picked item is not remembered a second time")

        // The real list: open it, type in the search field, press Return.
        let front = { NSWorkspace.shared.frontmostApplication?.localizedName ?? "none" }
        let (frontBefore, activeBefore) = (front(), NSApp.isActive)
        keeper.togglePanel()
        guard let panel = NSApp.windows.compactMap({ $0 as? ClipboardPanel }).first else { throw Failure(errorDescription: "the list did not open") }
        try expect(await until(panel.isVisible && panel.isKeyWindow), "the list opens and has the keyboard")
        let visible = (NSScreen.screens.first { $0.frame.intersects(panel.frame) } ?? NSScreen.main)?.visibleFrame ?? .zero
        try expect(visible.contains(panel.frame), "the list is on the screen: \(panel.frame) in \(visible)")
        try? await Task.sleep(nanoseconds: 300_000_000)
        lines.append("app in front before the list: \(frontBefore) (Capio active: \(activeBefore)); while it is open: \(front()) (Capio active: \(NSApp.isActive))")
        lines.append("the keyboard is in: \(panel.firstResponder.map { String(describing: Swift.type(of: $0)) } ?? "nothing")")
        press(panel, "c", code: 8)
        try expect(await until(panel.model.query == "c"), "typing goes to the search field (\"\(panel.model.query)\")")
        pb.clearContents()
        press(panel, "\r", code: 36)
        try expect(await until(pb.string(forType: .string) == text), "Return puts the selected text back on the clipboard")
        try expect(await until(!panel.isVisible), "the list closes after a pick")
        try? await Task.sleep(nanoseconds: 300_000_000)
        lines.append("app in front after the pick: \(front()) (Capio active: \(NSApp.isActive))")
        keeper.apply(on: false)
    }

    private static func press(_ panel: NSWindow, _ characters: String, code: UInt16) {
        for type in [NSEvent.EventType.keyDown, .keyUp] {
            guard let event = NSEvent.keyEvent(with: type, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                               windowNumber: panel.windowNumber, context: nil, characters: characters,
                                               charactersIgnoringModifiers: characters, isARepeat: false, keyCode: code) else { continue }
            NSApp.postEvent(event, atStart: false)
        }
    }

    /// 320 × 200, indigo with a white band: stands for a capture.
    private static func picture() -> CGImage? {
        let ctx = CGContext(data: nil, width: 320, height: 200, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        ctx?.setFillColor(Theme.accent.cgColor)
        ctx?.fill(CGRect(x: 0, y: 0, width: 320, height: 200))
        ctx?.setFillColor(.white)
        ctx?.fill(CGRect(x: 40, y: 80, width: 240, height: 40))
        return ctx?.makeImage()
    }
}
