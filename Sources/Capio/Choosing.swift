import AppKit
import CapioCore

/// From the shortcut until something is made: an overlay on every screen and one bar. The capture controller starts it
/// and deals with the outcome; the snapshot run and the scenes play with it too.
@MainActor
final class Choosing: CanvasDelegate {
    enum Outcome {
        case cancelled
        /// The selection on this overlay, with what is drawn on it.
        case screenshot(OverlayWindow)
        case fullPage(OverlayWindow, CGRect)
        /// Only the words in the selection, or what a code says.
        case text(OverlayWindow)
        /// It could not be made.
        case failed(Error)
        /// The countdown is over; the bar and the webcam go on into the recording.
        case recording(ReadyStep, CGRect)
    }

    let windows: [OverlayWindow]
    let bar: Bar
    private(set) var ready: ReadyStep?
    var onEnd: ((Outcome) -> Void)?
    /// The overlay with the selection.
    private(set) weak var active: OverlayWindow?
    private let quick: Bool
    /// What stands on the screens: private details, and the words for Text.
    let read: ReadStep
    private var timed: TimedShot?
    /// The app you came from.
    private let front = NSWorkspace.shared.frontmostApplication
    /// What was selected before Full page took the window around it, and that window.
    private var beforePage: (area: CGRect, picked: Bool, page: CGRect)?

    /// `frames`: other places than the screens themselves, for the snapshot run.
    init(shots: [FrozenScreen], mode: CaptureMode, quick: Bool = false, frames: [NSRect]? = nil) {
        self.quick = quick
        let bar = Bar(mode: mode)
        self.bar = bar
        windows = shots.enumerated().map { OverlayWindow(frozen: $0.element, tools: bar.model.tools, frame: frames?[$0.offset]) }
        for w in windows {
            w.canvas.mode = mode
            w.canvas.quick = quick
        }
        read = ReadStep(windows)
        windows.forEach { $0.canvas.delegate = self }
        bar.model.onMode = { [weak self] in self?.switched(to: $0) }
        bar.model.onGo = { [weak self] in self?.go() }
        bar.model.onBack = { [weak self] in self?.back() }
        bar.model.onTimer = { [weak self] in self?.chooseTimer($0) }
        let tools = bar.model.tools
        tools.onTool = { [weak self] _ in self?.active?.canvas.commitText() }
        tools.onColor = { [weak self] in self?.active?.canvas.recolour($0, $1) }
        tools.onUndo = { [weak self] in self?.active?.canvas.undo() }
    }

    func show() {
        NSApp.activate()
        let mouse = NSEvent.mouseLocation
        let key = windows.first { $0.frame.contains(mouse) } ?? windows[0]
        for w in windows {
            w.alphaValue = Theme.isCalm ? 1 : 0
            w.orderFrontRegardless()
        }
        key.makeKeyAndOrderFront(nil)
        key.makeFirstResponder(key.canvas)
        key.canvas.pointer(at: SelectionMath.viewPoint(mouse: mouse, screenFrame: key.frame))
        read.read(key)
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = 0.16
            windows.forEach { $0.animator().alphaValue = 1 }
        }
    }

    /// The same area again: it snaps in from a little outside, and is taken as soon as you have seen where.
    func again(_ area: CGRect, on screen: NSScreen) {
        guard let w = windows.first(where: { $0.canvas.frozen.screen.displayID == screen.displayID }) else { back(); return }
        active = w
        w.canvas.snap(to: area)
        read.read(w)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.42) { [weak self] in if self?.active === w { self?.go() } }
    }

    /// Takes the overlays away. They fade when nothing has to be photographed behind them. The bar stays for whoever goes on with it.
    /// `reading`: of this one is still needed what stands on it.
    func close(fading: Bool, reading: OverlayWindow? = nil) {
        let old = windows
        active = nil
        read.close(keeping: reading)
        old.forEach { $0.canvas.delegate = nil; $0.ignoresMouseEvents = true }
        guard fading, !Theme.isCalm else {
            old.forEach { $0.orderOut(nil) }
            DispatchQueue.main.async { _ = old } // called from inside their own event handling: they live until that has returned
            return
        }
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = 0.18
            old.forEach { $0.animator().alphaValue = 0 }
        }, completionHandler: { MainActor.assumeIsolated { old.forEach { $0.orderOut(nil) } } })
    }

    private func overlay(of canvas: CanvasView) -> OverlayWindow? { windows.first { $0.canvas === canvas } }

    // MARK: canvas

    func canvasDidBegin(_ canvas: CanvasView) {
        for w in windows where w.canvas !== canvas { w.canvas.clearSelection() }
        if let w = overlay(of: canvas), !w.isKeyWindow { w.makeKeyAndOrderFront(nil) }
        bar.model.tools.pick(nil)
        beforePage = nil
    }

    func canvasDidChange(_ canvas: CanvasView) {
        guard let w = overlay(of: canvas) else { return }
        guard let s = canvas.selection, !canvas.isSelecting else {
            if active === w || active == nil { bar.hide(); ready?.stepAside(true) }
            read.follow(w)
            return
        }
        active = w
        read.follow(w)
        guard !quick else { return }
        setUpRecording()
        bar.show(at: s, screen: w.frame, notch: w.notch)
        ready?.stepAside(false)
        ready?.selectionMoved()
    }

    func canvas(_ canvas: CanvasView, pressed key: CanvasView.Key) {
        switch key {
        case .go: go()
        case .back: back()
        case .nextMode, .previousMode:
            if bar.model.isShown { bar.model.pick(bar.model.mode.next(key == .nextMode ? 1 : -1)) }
        case .timer: if bar.model.isShown { bar.model.set(timer: Countdown.next(after: bar.model.timer)) }
        }
    }

    // MARK: what will be made

    private func switched(to mode: CaptureMode) {
        guard let canvas = active?.canvas else { return }
        bar.model.tools.pick(nil)
        windows.forEach { $0.canvas.mode = mode }
        if let old = beforePage, canvas.selection == old.page { canvas.place(old.area, picked: old.picked) }
        beforePage = nil
        setUpRecording(mode)
        if mode == .fullPage, let area = canvas.selection {
            let page = PageFrame.around(area, picked: canvas.picked, windows: canvas.frozen.windows, in: canvas.bounds)
            if page != area {
                beforePage = (area, canvas.picked, page)
                canvas.place(page, picked: true)
            }
        }
        if let w = active { read.read(w); read.follow(w) }
        refocus()
    }

    /// A click in the bar must not take the keyboard from the selection.
    private func refocus() {
        guard let w = active else { return }
        w.makeKey()
        w.makeFirstResponder(w.canvas)
    }

    /// A video or GIF is set up over the live screen, with its sources in the bar; anything else over the frozen picture.
    private func setUpRecording(_ next: CaptureMode? = nil) {
        let mode = next ?? bar.model.mode
        if let ready, ready.kind != mode.kind || ready.window !== active {
            ready.shutDown()
            self.ready = nil
        }
        if mode.isRecorded, ready == nil, let active {
            let step = ReadyStep(kind: mode.kind, window: active, bar: bar)
            step.onCountdown = { [weak self] on in self?.windows.forEach { $0.ignoresMouseEvents = on } }
            step.onGo = { [weak self] in self?.recordingStarts($0) }
            ready = step
            step.begin()
        }
        for w in windows {
            w.root.setLive(ready != nil)
            w.canvas.isLocked = ready != nil && w !== active
        }
    }

    private func recordingStarts(_ step: ReadyStep) {
        guard let area = step.selection else { return }
        onEnd?(.recording(step, area))
    }

    private func go() {
        guard let w = active, let s = w.canvas.selection else { return }
        if let ready { ready.go(); return }
        if let timed { timed.take(); return }
        switch bar.model.mode {
        case .fullPage: onEnd?(.fullPage(w, s))
        case .text: onEnd?(.text(w))
        default: if bar.model.timer > 0 { count(w) } else { onEnd?(.screenshot(w)) }
        }
    }

    // MARK: timer

    private func chooseTimer(_ at: NSPoint) {
        let menu = BarMenu()
        for s in Countdown.choices {
            menu.add(s == 0 ? "No timer" : "\(s) seconds", isOn: s == bar.model.timer) { [weak self] in self?.bar.model.set(timer: s) }
        }
        menu.open(above: at)
        refocus()
    }

    /// The real screen comes back and answers to clicks. What is under a cover may move by then, so covers are looked for again
    /// in the picture that is taken at the end.
    private func count(_ w: OverlayWindow) {
        bar.model.tools.pick(nil)
        w.canvas.commitText()
        read.isPaused = true
        setLive(true)
        let shot = TimedShot(seconds: bar.model.timer, window: w, bar: bar, front: front)
        shot.onShot = { [weak self] made in
            guard let self else { return }
            timed = nil
            switch made {
            case .success(let fresh):
                w.canvas.refreeze(fresh)
                onEnd?(.screenshot(w))
            case .failure(let error): onEnd?(.failed(error))
            }
        }
        timed = shot
        shot.begin { [weak self] in self?.back() }
    }

    private func setLive(_ on: Bool) {
        for w in windows {
            w.root.setLive(on)
            w.ignoresMouseEvents = on
        }
    }

    /// Esc while it counts: back to the selection, with the picture as it was.
    private func stopTimer(_ shot: TimedShot) {
        timed = nil
        shot.end()
        setLive(false)
        bar.model.set(stage: .choosing)
        read.isPaused = false
        NSApp.activate()
        read.follow(shot.window)
        refocus()
    }

    /// Esc: out of the countdown, else out of everything.
    private func back() {
        if let ready, ready.isCounting { ready.stopCountdown(); return }
        if let timed { stopTimer(timed); return }
        ready?.shutDown()
        ready = nil
        onEnd?(.cancelled)
    }
}
