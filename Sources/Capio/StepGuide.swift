import AppKit
import CapioCore

/// You click through something once, and every click becomes a step: a picture with a number and an arrow.
@MainActor
enum StepGuide {
    private static var run: StepRun?
    private(set) static var pane: StepPane?
    /// Done with clicking, the last pictures are being put away.
    private static var isOpening = false

    /// Watching your clicks.
    static var isRunning: Bool { run != nil }
    /// Watching, or a guide is open that is not saved.
    static var isBusy: Bool { run != nil || isOpening || pane?.model.hasUnsaved == true }
    static var current: StepRun? { run }

    static func start(library: Library) {
        guard run == nil, !isOpening else { return }
        let screen = NSScreen.screens.first { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) } ?? NSScreen.main
        guard let screen else { return }
        let next = StepRun(on: screen)
        next.onEnd = { model in
            run = nil
            guard let model else { return }
            isOpening = true
            Task {
                let guide = await model.value
                isOpening = false
                if let guide { open(guide, library: library) }
            }
        }
        run = next
        next.start()
    }

    /// Done with clicking: the guide opens.
    static func finish() { run?.finish() }

    static func open(_ model: StepModel, library: Library) {
        let next = StepPane(model, library: library)
        next.onClosed = { if pane === next { pane = nil } }
        pane = next
        next.open()
    }

    /// Closes it before something else starts. False when there is a guide that is not saved: then it asks first.
    static func leave() -> Bool {
        if let run { return run.leave() }
        guard !isOpening else { return false }
        return pane?.leave() ?? true
    }
}

/// From the shortcut to Done: watches the clicks and puts a picture with each.
@MainActor
final class StepRun {
    /// A click whose picture may still be on its way.
    private final class Mark {
        let id = UUID()
        var press: StepPress
        let place: NSPoint
        var step: Task<GuideStep?, Never>?
        init(_ press: StepPress, at place: NSPoint) { self.press = press; self.place = place }
    }

    let bar: StepBar
    private let watch = StepWatch(), sparks = StepSparks()
    private var marks: [Mark] = []
    private var labels: [UUID: Task<TextLine?, Never>] = [:]
    private var clicks: Any?
    private var escape: CountdownKeys?
    /// With the guide that is being put together, or nil when there is none.
    var onEnd: (Task<StepModel?, Never>?) -> Void = { _ in }

    init(on screen: NSScreen) { bar = StepBar(on: screen) }

    var count: Int { marks.count }

    func start() {
        let m = bar.model
        m.onUndo = { [weak self] in self?.undo() }
        m.onPause = { [weak self] in self?.pause() }
        m.onDone = { [weak self] in self?.finish() }
        m.onDiscard = { [weak self] in self?.end(nil) }
        m.onBack = { [weak self] in self?.bar.model.set(.watching) }
        watch.onLost = { [weak self] in
            Toast.shared.showError("The step guide stopped", detail: "Capio could not see the screen any more. The steps so far are kept.")
            self?.finish()
        }
        bar.show()
        listen(true)
        Task { [weak self] in await self?.look() }
    }

    private func look() async {
        do { try await watch.start() } catch {
            log.error("the step guide did not start: \(error.localizedDescription)")
            Toast.shared.showError("Could not start the step guide", detail: error.localizedDescription)
            end(nil)
            return
        }
        guard clicks == nil, StepGuide.current === self else { return }
        bar.model.set(.watching)
        // Clicks in other apps; those in Capio's own windows do not come here. Needs no permission.
        clicks = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] e in
            MainActor.assumeIsolated { self?.clicked(e) }
        }
    }

    /// Esc, also while another app has the keyboard. Paused, that app gets it back.
    private func listen(_ on: Bool) {
        escape?.release()
        escape = on ? CountdownKeys(escape: { [weak self] in self?.escaped() }) : nil
    }

    private func escaped() {
        if bar.model.stage == .asking { bar.model.set(.watching) } else if marks.isEmpty { end(nil) } else { bar.model.set(.asking) }
    }

    // MARK: clicks

    private func clicked(_ e: NSEvent) {
        guard !bar.model.isPaused, bar.model.stage == .watching else { return }
        let place = e.window?.convertPoint(toScreen: e.locationInWindow) ?? e.locationInWindow
        guard ClearWindow.icon()?.contains(place) != true, let screen = NSScreen.screens.first(where: { NSMouseInRect(place, $0.frame, false) }) else { return }
        let press: StepPress = e.type == .rightMouseDown || e.modifierFlags.contains(.control) ? .right : .click
        // The second click of a double click, and a third, belong to the first.
        if e.clickCount > 1, press == .click, let last = marks.last, last.press != .right, hypot(last.place.x - place.x, last.place.y - place.y) < 12 { last.press = .double; return }
        let top = NSScreen.screens.first?.frame.maxY ?? 0, p = CGPoint(x: place.x, y: top - place.y), windows = Self.windows()
        guard let bounds = screen.displayID.map(CGDisplayBounds) else { return }
        // An event that was made by a program can have no time.
        let now = ProcessInfo.processInfo.systemUptime, time = abs(now - e.timestamp) < 2 ? e.timestamp : now
        add(press, at: p, place: place, area: StepArea.find(at: p, windows: windows, screen: bounds), time: time, screen: screen)
    }

    private func add(_ press: StepPress, at p: CGPoint, place: NSPoint, area: (rect: CGRect, window: CGRect?, app: Int?), time: TimeInterval, screen: NSScreen) {
        let mark = Mark(press, at: place)
        marks.append(mark)
        bar.model.set(count: marks.count)
        sparks.pop(marks.count, at: place, on: screen)
        let click = CGPoint(x: p.x - area.rect.minX, y: p.y - area.rect.minY), window = area.window.map { $0.offsetBy(dx: -area.rect.minX, dy: -area.rect.minY) }
        let app = area.app.map { pid in (pid, NSRunningApplication(processIdentifier: pid_t(pid))) }
        let source = app.map { SourceApp(name: $0.1?.localizedName ?? "", id: $0.1?.bundleIdentifier, pid: pid_t($0.0)) }
        mark.step = Task { [weak self, watch] in
            guard let shot = await watch.picture(of: area.rect, before: time) else {
                self?.lost(mark)
                return nil
            }
            self?.took(shot, mark, click)
            let (kept, busy) = await Task.detached(priority: .userInitiated) { (StepShot(shot.image, scale: shot.scale), StepArrow.busy(in: shot.image, scale: shot.scale, at: click)) }.value
            if kept == nil { self?.lost(mark) }
            return kept.map { GuideStep(id: mark.id, press: mark.press, shot: $0, click: click, window: window, app: source, busy: busy) }
        }
    }

    /// The picture is there: a small one goes to the bar, and the words at the click are read.
    private func took(_ shot: (image: CGImage, scale: CGFloat), _ mark: Mark, _ click: CGPoint) {
        guard marks.contains(where: { $0 === mark }) else { return }
        labels[mark.id] = Task.detached(priority: .userInitiated) { Self.label(in: shot.image, scale: shot.scale, at: click) }
        Task { [weak self] in
            // Close round the click, so there is something to see on something this small.
            let part = StepCrop.part(of: CGSize(width: CGFloat(shot.image.width) / shot.scale, height: CGFloat(shot.image.height) / shot.scale), at: click, whole: false)
            let small = await Task.detached(priority: .userInitiated) { shot.image.cropping(to: SelectionMath.pixelRect(part, scale: shot.scale)).map { Exporter.small($0, width: 280) } }.value
            if let small { self?.fly(small, mark) }
        }
    }

    private func fly(_ small: CGImage, _ mark: Mark) {
        guard marks.contains(where: { $0 === mark }) else { return }
        sparks.fly(small, from: mark.place, to: bar.model.landing.rect) { [weak self] in
            guard let self, marks.contains(where: { $0 === mark }) else { return }
            bar.model.land(small, id: mark.id)
        }
    }

    /// The words at the click, from a piece round it: that reads in a moment, a whole screen does not.
    nonisolated private static func label(in image: CGImage, scale: CGFloat, at click: CGPoint) -> TextLine? {
        let all = CGRect(x: 0, y: 0, width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale)
        let piece = CGRect(x: click.x - 260, y: click.y - 60, width: 520, height: 120).intersection(all)
        guard !piece.isEmpty, let cut = image.cropping(to: SelectionMath.pixelRect(piece, scale: scale)) else { return nil }
        return StepLabel.at(click, in: OCR.lines(in: cut).map { $0.mapped(scale: piece.size, offset: piece.origin) })
    }

    private func lost(_ mark: Mark) {
        log.error("no picture for a step")
        guard bar.model.stage != .ending, marks.contains(where: { $0 === mark }) else { return } // told at the end, or taken back
        undo(mark)
        Self.tell(missing: 1)
    }

    private static func tell(missing n: Int) {
        Toast.shared.showError(n == 1 ? "One step is missing" : "\(n) steps are missing", detail: "Capio had no picture of the screen at \(n == 1 ? "that click. It is" : "those clicks. They are") not in the guide.")
    }

    /// Every window on the screen, front to back, menus and bars too. Not those of Capio: a click in one of those does not
    /// come here, and the number that pops up lies over the whole screen.
    private static func windows() -> [StepWindow] {
        guard let info = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] else { return [] }
        return info.compactMap { w in
            guard !Scenes.isPlaying || Scenes.belongs(w), let layer = w[kCGWindowLayer as String] as? Int, let owner = w[kCGWindowOwnerPID as String] as? Int, owner != Int(getpid()), (w[kCGWindowAlpha as String] as? Double ?? 1) > 0.05,
                  let d = w[kCGWindowBounds as String] as? NSDictionary, let r = CGRect(dictionaryRepresentation: d), r.width > 8, r.height > 8 else { return nil }
            return StepWindow(app: owner, layer: layer, frame: r)
        }
    }

    // MARK: the bar

    private func undo() {
        if let last = marks.last { undo(last) }
    }

    private func undo(_ mark: Mark) {
        marks.removeAll { $0 === mark }
        mark.step?.cancel()
        labels[mark.id] = nil
        bar.model.remove(mark.id)
        bar.model.set(count: marks.count)
    }

    private func pause() {
        let on = !bar.model.isPaused
        bar.model.set(paused: on)
        listen(!on)
    }

    // MARK: the end

    /// With steps the page opens, without it is just over.
    func finish() {
        guard bar.model.stage != .ending else { return }
        guard !marks.isEmpty else { end(nil); return }
        bar.model.set(.ending)
        let marks = marks, labels = labels
        end(Task {
            var steps: [GuideStep] = [], words: [UUID: TextLine] = [:]
            for m in marks {
                guard var s = await m.step?.value else { continue }
                s.press = m.press // a double click is only known at its second click
                steps.append(s)
                words[m.id] = await labels[m.id]?.value
            }
            if steps.count < marks.count { Self.tell(missing: marks.count - steps.count) }
            return steps.isEmpty ? nil : StepModel(Guide(steps: steps), labels: words)
        })
    }

    private func end(_ guide: Task<StepModel?, Never>?) {
        if let clicks { NSEvent.removeMonitor(clicks) }
        clicks = nil
        listen(false)
        if guide == nil { marks.forEach { $0.step?.cancel() } }
        // The pictures that are still on their way come out of the streams first.
        Task { [watch] in _ = await guide?.value; watch.stop() }
        bar.hide()
        sparks.close()
        onEnd(guide)
    }

    /// Capio quits or something else starts. False when there are steps: then it asks.
    func leave() -> Bool {
        guard !marks.isEmpty else { end(nil); return true }
        bar.model.set(.asking)
        return false
    }
}
