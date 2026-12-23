import AppKit
import Carbon.HIToolbox
import CapioCore
import Combine
import SwiftUI

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    /// Read once no other Capio runs: that one may still write to the history.
    private lazy var library = Library()
    private lazy var capture = CaptureController(library: library)
    private var statusItem: NSStatusItem!
    private var menuIcon: MenuBarIcon?
    private lazy var shelf = Shelf(library: library, actions: shelfActions())
    private var updateWaits: AnyCancellable?

    func applicationDidFinishLaunching(_ notification: Notification) {
        if Snapshot.runIfAsked() || Scenes.runIfAsked() || RecordCheck.runIfAsked() || PageCheck.runIfAsked() || ClipboardCheck.runIfAsked() || ZoomCheck.runIfAsked() { return }
        Task {
            await Self.quitOthers()
            start()
        }
    }

    private func start() {
        Prefs.migrate()
        NSApp.mainMenu = Self.editMenu()
        statusItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let button = statusItem.button {
            menuIcon = MenuBarIcon(button: button)
            button.setAccessibilityLabel("Capio")
            button.target = self
            button.action = #selector(statusClicked)
            button.sendAction(on: [.leftMouseUp, .rightMouseUp])
        }
        shelf.onOpen = { [weak self] on in self?.statusItem.button?.highlight(on) }
        ClearWindow.icon = { [weak self] in self?.statusItem.button?.window?.frame }
        updateWaits = UpdateController.shared.$waiting.sink { [weak self] in self?.menuIcon?.hasUpdate = $0 != nil }

        HotKeys.shared.onPress = { [weak self] action in self?.run(action) }
        HotKeys.shared.apply(Prefs.shortcuts)
        ClipboardKeeper.shared.apply()
        capture.onRecordingTick = { [weak self] time in self?.showRecording(time) }

        Toast.shared.actions = cardActions()
        NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didWakeNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.library.removeExpiredLinks() }
        }
        Task { [weak self] in
            // Limit: hourly is plenty for a week long link; Amfora ends the share itself even when this Mac sleeps.
            while let self, !Task.isCancelled {
                self.library.removeExpiredLinks()
                try? await Task.sleep(nanoseconds: 3_600 * 1_000_000_000)
            }
        }
        UpdateController.shared.isBusy = { [weak self] in
            self.map { $0.capture.isBusy || $0.library.isBusy || Look.current?.model.hasUnsaved == true || StepGuide.isBusy } ?? false
        }
        RecordingPreview.isFree = { [weak self] in self?.capture.isBusy == false }
        UpdateController.shared.start()

        if !Prefs.defaults.bool(forKey: "welcomed") {
            Prefs.defaults.set(true, forKey: "welcomed")
            Toast.shared.showInfo("Capio is in your menu bar", detail: "Press ⌃⌘2 and drag to capture an area. Captures stay on this Mac; right click one in the menu for a link.")
        }
    }

    /// Put over a Capio that still runs, there would be two, and both answer every shortcut. The one that was there first
    /// goes, and this one waits for it: it may be saving a recording, or ask about marks that are not saved.
    private static func quitOthers() async {
        guard let id = Bundle.main.bundleIdentifier else { return }
        let me = NSRunningApplication.current
        func isOlder(_ app: NSRunningApplication) -> Bool {
            let (its, mine) = (app.launchDate ?? .distantPast, me.launchDate ?? .distantPast)
            return its == mine ? app.processIdentifier < me.processIdentifier : its < mine
        }
        let others = NSRunningApplication.runningApplications(withBundleIdentifier: id).filter { $0 != me && isOlder($0) }
        for turn in 0..<Int((savingTakes + 2 * serverTakes) * 10) {
            let alive = others.filter { kill($0.processIdentifier, 0) == 0 }
            guard !alive.isEmpty else { return }
            if turn % 30 == 0 { alive.forEach { $0.terminate() } } // again: it stays when it had something to ask
            try? await Task.sleep(for: .milliseconds(100))
        }
        // Two that write the same history lose captures of each other.
        log.error("another Capio does not quit")
        let alert = NSAlert()
        alert.messageText = "Another Capio is still open"
        alert.informativeText = "Quit that one first, then open Capio again."
        NSApp.activate()
        alert.runModal()
        exit(0)
    }

    private var isQuitting = false
    /// Never kept from quitting for longer than this, in seconds: for what is being saved, and for a link that goes offline.
    private static let savingTakes = 300.0, serverTakes = 10.0

    /// First what would be lost: marks that are not saved are asked about, and a recording is saved, all of it.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard !isQuitting else { return .terminateLater }
        guard Look.leave(), StepGuide.leave() else { return .terminateCancel }
        capture.finishForQuit()
        shelf.model.flush() // a delete that still offers Undo is done now
        let start = Date()
        func waits() -> Bool {
            let time = Date().timeIntervalSince(start)
            return ((capture.isSaving || library.isSaving) && time < Self.savingTakes) || (library.isDeleting && time < Self.serverTakes)
        }
        guard waits() else { return .terminateNow }
        isQuitting = true
        Task {
            while waits() { try? await Task.sleep(for: .milliseconds(100)) }
            capture.rescueUnfinished()
            sender.reply(toApplicationShouldTerminate: true)
        }
        return .terminateLater
    }

    func applicationWillTerminate(_ notification: Notification) {
        UpdateController.shared.willTerminate()
    }

    /// An accessory app has no menu bar of its own; without an Edit menu ⌘V, ⌘C and ⌘A do nothing in text fields.
    static func editMenu() -> NSMenu {
        let main = NSMenu()
        let appItem = NSMenuItem()
        appItem.submenu = NSMenu(title: "Capio")
        appItem.submenu?.addItem(withTitle: "Quit Capio", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        main.addItem(appItem)
        let editItem = NSMenuItem()
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        let redo = edit.addItem(withTitle: "Redo", action: Selector(("redo:")), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(.separator())
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = edit
        main.addItem(editItem)
        return main
    }

    /// One entry for the shortcuts and the menu. While a recording runs, every one of them stops it.
    private func run(_ action: ShortcutAction) {
        if action == .clipboard {
            // Not over the selection or the ready step: Return and Esc belong to those.
            if !capture.isBusy || capture.isRecording { ClipboardKeeper.shared.togglePanel() }
            return
        }
        // While it counts your clicks nothing else starts; the same keys end it.
        if StepGuide.isRunning {
            if action == .guide { StepGuide.finish() }
            return
        }
        // Marks that are not saved come first: the large view asks what to do with them.
        guard Look.leave(), StepGuide.leave() else { return }
        shelf.close()
        if !capture.isRecording { Toast.shared.hide(); TextCard.shared.hide() }
        switch action {
        case .area: capture.start(mode: .capture)
        case .quick: capture.start(mode: .capture, quick: true)
        case .window: capture.captureWindow()
        case .screencast: capture.start(mode: .screencast)
        case .gif: capture.start(mode: .gif)
        case .fullPage: capture.start(mode: .fullPage)
        case .text: capture.grabText()
        case .again: capture.sameArea()
        case .guide: if capture.canStart() { StepGuide.start(library: library) }
        case .clipboard: break
        }
    }

    /// While recording the menu bar shows a red dot and the time; a click there stops.
    private func showRecording(_ time: String?) {
        guard let button = statusItem.button else { return }
        if let time {
            statusItem.length = NSStatusItem.variableLength
            button.image = nil
            let title = NSMutableAttributedString(string: "● ", attributes: [.foregroundColor: NSColor.systemRed, .font: NSFont.systemFont(ofSize: 11)])
            title.append(NSAttributedString(string: time, attributes: [.font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .semibold)]))
            button.attributedTitle = title
            button.toolTip = "Click to stop recording"
        } else {
            button.attributedTitle = NSAttributedString()
            menuIcon?.rest()
            button.toolTip = nil
            statusItem.length = NSStatusItem.squareLength
        }
    }

    @objc private func statusClicked() {
        if capture.isRecording { capture.stopRecording(); return }
        if NSApp.currentEvent?.type == .rightMouseUp {
            let menu = NSMenu()
            let shortcuts = Prefs.shortcuts
            for action in ShortcutAction.captures {
                let item = menu.addItem(withTitle: action.menuTitle, action: #selector(menuRun(_:)), keyEquivalent: "")
                item.representedObject = action.rawValue
                // Limit: keys with a name (F5, arrows) run fine but are not shown in the menu.
                // ⌘, and ⌘Q belong to Settings and Quit further down.
                if let s = shortcuts[action], let key = s.label == "Space" ? " " : s.label.count == 1 ? s.label.lowercased() : nil,
                   !(s.modifiers == Shortcut.command && [",", "q"].contains(key)) {
                    item.keyEquivalent = key
                    item.keyEquivalentModifierMask = Self.flags(carbon: s.modifiers)
                }
            }
            menu.addItem(.separator())
            menu.addItem(withTitle: "Open Capio Folder", action: #selector(menuFolder), keyEquivalent: "")
            menu.addItem(withTitle: "Check for Updates…", action: #selector(menuUpdates), keyEquivalent: "")
            menu.addItem(.separator())
            menu.addItem(withTitle: "Settings…", action: #selector(menuSettings), keyEquivalent: ",")
            menu.addItem(withTitle: "Quit Capio", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
            menu.items.forEach { if $0.action != #selector(NSApplication.terminate(_:)) { $0.target = self } }
            statusItem.menu = menu
            statusItem.button?.performClick(nil)
            statusItem.menu = nil
            return
        }
        guard let button = statusItem.button, let window = button.window, let screen = window.screen ?? NSScreen.main else { return }
        shelf.toggle(from: window.convertToScreen(button.convert(button.bounds, to: nil)), on: screen)
    }

    @objc private func menuRun(_ item: NSMenuItem) {
        guard let action = (item.representedObject as? String).flatMap(ShortcutAction.init(rawValue:)) else { return }
        // From the menu the mouse is on the menu bar, not on a window: let the user click the window instead.
        run(action == .window ? .quick : action)
    }

    private static func flags(carbon: Int) -> NSEvent.ModifierFlags {
        let map: [(Int, NSEvent.ModifierFlags)] = [(Shortcut.command, .command), (Shortcut.shift, .shift), (Shortcut.option, .option), (Shortcut.control, .control)]
        return map.reduce(into: []) { if carbon & $1.0 != 0 { $0.insert($1.1) } }
    }
    @objc private func menuFolder() { openFolder() }
    @objc private func menuSettings() { showSettings() }
    @objc private func menuUpdates() { UpdateController.shared.checkNow() }

    /// Opens the settings, on `tab` when the caller needs a specific page.
    func showSettings(_ tab: SettingsTab? = nil) {
        guard Look.leave() else { return }
        shelf.close()
        SettingsWindow.show(tab)
    }

    private func openFolder() {
        try? FileManager.default.createDirectory(at: Prefs.folder, withIntermediateDirectories: true)
        NSWorkspace.shared.open(Prefs.folder)
    }

    private func reveal(_ r: CaptureRecord) {
        NSWorkspace.shared.activateFileViewerSelecting([library.url(for: r)])
    }

    /// The buttons of the card with the newest capture.
    private func cardActions() -> Toast.Actions {
        Toast.Actions(
            link: { [weak self] r in
                guard let self else { return }
                if Prefs.amfora == nil { Toast.shared.hide(); self.showSettings(.sharing); return }
                self.library.upload(r, thumbnail: Toast.shared.thumbnail)
            },
            edit: { [weak self] r in
                guard let self else { return }
                if r.kind == .screencast { TrimWindow.open(r, library: self.library); return }
                // The picture grows out of the card. The card is gone by the time it goes back.
                var place: CGRect? = Toast.shared.pictureRect
                _ = Look.open(r, library: self.library, home: LookHome(place: { defer { place = nil }; return place }, delete: { self.library.delete($0) }))
            },
            pin: { [weak self] r, place in
                guard let self else { return }
                PinWindow.show(self.library.url(for: r), kind: r.kind, from: place)
            },
            delete: { [weak self] r in self?.library.delete(r) },
            deleteLink: { [weak self] r in self?.library.deleteUpload(r) },
            reveal: { [weak self] r in self?.reveal(r) },
            pair: { [weak self] r in
                guard let self, Look.leave() else { return }
                var place: CGRect? = Toast.shared.pictureRect
                self.library.pair(r) { [library = self.library] made in
                    Toast.shared.hide()
                    _ = Look.open(made, library: library, home: LookHome(place: { defer { place = nil }; return place }, delete: { library.delete($0) }))
                }
            }
        )
    }

    private func shelfActions() -> ShelfActions {
        var a = ShelfActions()
        a.open = { [weak self] r in if let u = self?.library.url(for: r) { NSWorkspace.shared.open(u) } }
        a.reveal = { [weak self] r in self?.reveal(r) }
        a.copy = { [weak self] r in self?.copy(r) }
        a.copyFile = { [weak self] r in if let u = self?.library.url(for: r) { Clipboard.copyFile(u) } }
        a.copyLink = { r in if let l = r.link { Clipboard.copyText(l) } }
        a.openLink = { r in if let l = r.link, let u = URL(string: l) { NSWorkspace.shared.open(u) } }
        a.upload = { [weak self] r in
            guard let self else { return }
            if Prefs.amfora == nil { self.showSettings(.sharing); return }
            // The notice comes at the top right, where the overview is; close it so "Link copied" can be seen.
            self.shelf.close()
            self.library.upload(r, thumbnail: NSImage(contentsOf: self.library.url(for: r)))
        }
        a.pin = { [weak self] r in
            guard let self else { return }
            PinWindow.show(self.library.url(for: r), kind: r.kind)
        }
        a.copyText = { r in if let t = r.ocrText, !t.isEmpty { Clipboard.copyText(t) } }
        a.deleteUpload = { [weak self] r in self?.library.deleteUpload(r) }
        a.trim = { [weak self] r in
            guard let self else { return }
            self.shelf.close()
            TrimWindow.open(r, library: self.library)
        }
        a.start = { [weak self] action in self?.run(action) }
        a.openFolder = { [weak self] in self?.openFolder() }
        a.settings = { [weak self] in self?.showSettings() }
        a.update = { [weak self] in
            self?.shelf.close()
            UpdateController.shared.checkNow()
        }
        return a
    }

    /// A picture as a picture, the way it was put on the clipboard when it was made; a recording as its file.
    private func copy(_ r: CaptureRecord) {
        let url = library.url(for: r)
        guard r.kind == .screenshot, let data = try? Data(contentsOf: url), let image = NSImage(data: data) else { Clipboard.copyFile(url); return }
        Clipboard.copyImage(data: data, format: url.pathExtension.lowercased() == "png" ? .png : .jpegHigh, image: image)
    }
}
