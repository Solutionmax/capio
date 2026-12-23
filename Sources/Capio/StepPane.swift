import AppKit
import CapioCore
import SwiftUI

/// The window with a guide: the page as it will be saved, to put the last words right, and what to do with it.
@MainActor
final class StepPane: NSObject {
    let model: StepModel
    let window: ClearWindow
    private let library: Library
    private var keys: Any?
    var onClosed: () -> Void = {}
    /// Where the page is in the window (top left origin), for the picture that flies off it.
    private let spot = ScreenSpot()
    static let side: CGFloat = 14, head: CGFloat = 54
    private static let tallest: CGFloat = 1_180

    init(_ model: StepModel, library: Library) {
        self.model = model
        self.library = library
        let actions = StepActions()
        window = ClearWindow(title: "Step guide", size: CGSize(width: StepPage.width + 2 * Self.side, height: Self.tallest), radius: 30, lights: true,
                             content: StepPaneView(model: model, actions: actions, spot: spot))
        super.init()
        actions.copy = { [weak self] in self?.copyPicture() }
        actions.picture = { [weak self] in self?.savePicture() }
        actions.pdf = { [weak self] in self?.savePDF() }
        actions.discard = { [weak self] in self?.discard() }
        window.mayClose = { [weak self] in self?.mayClose() ?? true }
        NotificationCenter.default.addObserver(self, selector: #selector(closed), name: NSWindow.willCloseNotification, object: window)
        keys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] e in
            MainActor.assumeIsolated { self?.handle(e) ?? false } ? nil : e
        }
    }

    func open() {
        window.open()
        // Read while the user looks at the page, so the button can say how many there are.
        if Prefs.privateDetails == .hide { model.hide(true) } else if Prefs.privateDetails == .offer { Task { await model.read() } }
    }

    // MARK: closing

    private func mayClose() -> Bool {
        model.endTyping()
        guard model.hasUnsaved, !model.isMaking else { return !model.isMaking }
        window.makeKeyAndOrderFront(nil)
        withAnimation(Theme.spring(0.3)) { model.asks = true }
        return false
    }

    /// False when it has to ask first.
    func leave() -> Bool {
        guard mayClose() else { window.open(); return false }
        window.close()
        return true
    }

    private func discard() {
        window.mayClose = { true }
        window.close()
    }

    @objc private func closed() {
        if let keys { NSEvent.removeMonitor(keys) }
        keys = nil
        NotificationCenter.default.removeObserver(self)
        onClosed()
    }

    // MARK: keys

    private func handle(_ e: NSEvent) -> Bool {
        guard e.window === window else { return false }
        let chars = (e.charactersIgnoringModifiers ?? "").lowercased(), flags = e.modifierFlags.intersection([.command, .option, .control, .shift])
        if model.asks { return answer(e, chars, flags) }
        if flags.contains(.command) { return command(e, chars, flags) }
        guard model.typing == nil, flags.subtracting(.shift).isEmpty else { return false }
        return key(e, chars)
    }

    private func answer(_ e: NSEvent, _ chars: String, _ flags: NSEvent.ModifierFlags) -> Bool {
        if flags == .command, chars == "d" { discard(); return true }
        guard [53, 36, 76].contains(e.keyCode) else { return true }
        withAnimation(Theme.spring(0.3)) { model.asks = false }
        return true
    }

    private func command(_ e: NSEvent, _ chars: String, _ flags: NSEvent.ModifierFlags) -> Bool {
        if chars == "s" { if flags.contains(.shift) { savePDF() } else { savePicture() }; return true }
        guard model.typing == nil else { return false }
        switch (e.keyCode, chars) {
        case (126, _): model.picked.map { model.shift($0, by: -1) }
        case (125, _): model.picked.map { model.shift($0, by: 1) }
        case (_, "c"): copyPicture()
        case (_, "z") where flags == .command: model.undo()
        default: return false
        }
        return true
    }

    private func key(_ e: NSEvent, _ chars: String) -> Bool {
        switch e.keyCode {
        case 53: if model.picked != nil { model.picked = nil } else { window.close() }
        case 126: model.pick(-1)
        case 125: model.pick(1)
        case 36, 76: model.type(model.picked == nil ? .head : .title, in: model.picked)
        case 51, 117: model.picked.map(model.delete)
        default:
            switch chars {
            case "h": model.hide(!model.hides)
            case "n": if let id = model.picked { model.type(.note, in: id) }
            case "w", " ": model.picked.map(model.toggleWhole)
            default: return false
            }
        }
        return true
    }

    // MARK: files

    private func make<T: Sendable>(_ work: @escaping @Sendable (StepExport) -> T?, then: @escaping (T?) -> Void) {
        guard !model.isMaking, !model.guide.steps.isEmpty else { return }
        model.isMaking = true
        Task {
            guard let export = await model.export() else { model.isMaking = false; return } // the model told why
            let out = await Task.detached(priority: .userInitiated) { work(export) }.value
            model.isMaking = false
            then(out)
        }
    }

    /// Too long for one picture: says so, the buttons for it are off already.
    var fits: Bool {
        guard StepPage.scale(height: StepPage.height(model.head, model.guide.steps.indices.map(model.item))) != nil else {
            Toast.shared.showInfo("Too long for one picture", detail: "Save this guide as a PDF, or take out some steps.")
            return false
        }
        return true
    }

    func copyPicture() {
        guard fits else { return }
        let format = Prefs.imageFormat, size = Prefs.imageSize
        make({ export -> (Data, NSImage)? in
            guard let made = export.image() else { return nil }
            let out = Exporter.sized(made.image, scale: made.scale, size: size)
            return Exporter.data(out.image, scale: out.scale, format: format).map { ($0, Exporter.nsImage(out.image, scale: out.scale)) }
        }, then: { [weak self] out in
            guard let (data, image) = out else { self?.failed("Could not copy the guide"); return }
            Clipboard.copyImage(data: data, format: format, image: image)
            self?.model.took(.copied)
        })
    }

    /// Into the history like any screenshot: the card comes, with the link and the rest.
    func savePicture() {
        guard fits else { return }
        make({ $0.image() }, then: { [weak self] out in
            guard let self else { return }
            guard let (image, scale) = out else { failed("Could not save the guide"); return }
            Flight.launch(image, from: spot.rect, radius: 18)
            // Only saved when the file is there: closing asks until then.
            library.saveScreenshot(image, scale: scale, app: model.app) { [weak self] _, _ in self?.model.took(.picture) }
        })
    }

    /// Next to the captures, not in the history: that is about pictures and videos.
    func savePDF() {
        let folder = Prefs.folder
        make({ export -> Result<URL, Error>? in
            guard let data = export.pdf() else { return nil }
            return Result {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let name = StepPage.fileName(export.head, date: Date()) { FileManager.default.fileExists(atPath: folder.appendingPathComponent($0).path) }
                let url = folder.appendingPathComponent(name)
                try data.write(to: url, options: .atomic)
                return url
            }
        }, then: { [weak self] out in
            switch out {
            case .success(let url)?:
                self?.model.took(.pdf)
                if Prefs.dataDir == nil { NSWorkspace.shared.activateFileViewerSelecting([url]) }
            case .failure(let error)?: self?.failed("Could not save the guide", error.localizedDescription)
            case nil: self?.failed("Could not save the guide")
            }
        })
    }

    private func failed(_ title: String, _ why: String = "") {
        log.error("\(title): \(why)")
        Toast.shared.showError(title, detail: "\(why.isEmpty ? "" : why + " ")The guide is still open. Check the folder in Settings, or try the other way to save it.")
    }
}

/// What the buttons do; set once the window is there.
@MainActor
final class StepActions {
    var copy: () -> Void = {}
    var picture: () -> Void = {}
    var pdf: () -> Void = {}
    var discard: () -> Void = {}
}
