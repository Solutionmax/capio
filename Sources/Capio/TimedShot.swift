import AppKit
import CapioCore

/// A screenshot with a timer: the screen goes live and answers to clicks, so a menu can be opened, and at zero the area is
/// taken as it is then. Capio is not the active app meanwhile: macOS closes the menus of an app that is no longer in front.
@MainActor
final class TimedShot {
    let window: OverlayWindow
    private let bar: Bar
    private let seconds: Int
    /// The app that was in front before Capio.
    private let front: NSRunningApplication?
    /// A fresh picture of this screen, or why there is none.
    var onShot: ((Result<FrozenScreen, Error>) -> Void)?
    private var start = Date()
    private var view: CountdownView?
    private var ticker: Ticker?
    private var keys: CountdownKeys?
    private var isTaking = false

    init(seconds: Int, window: OverlayWindow, bar: Bar, front: NSRunningApplication?) {
        self.seconds = seconds
        self.window = window
        self.bar = bar
        self.front = front
    }

    func begin(onEscape: @escaping () -> Void) {
        let view = CountdownView(frame: .zero)
        view.selection = window.canvas.selection ?? .zero
        view.radius = window.canvas.shown.corner
        view.number = seconds
        view.line = Theme.accent
        self.view = view
        window.canvas.isCounting = true
        window.root.countdown = view
        bar.model.set(stage: .counting)
        keys = CountdownKeys(onReturn: { [weak self] in self?.take() }, onEscape: onEscape)
        // The app you came from is in front again, with its menus.
        NSApp.deactivate()
        front?.activate()
        start = Date()
        let ticker = Ticker { [weak self] _ in self?.count() ?? false }
        ticker.run(in: window.root)
        self.ticker = ticker
    }

    private func count() -> Bool {
        guard let view else { return false }
        let gone = Date().timeIntervalSince(start), now = Countdown.state(total: seconds, elapsed: gone)
        if now.done { take(); return false }
        view.show(number: now.number, second: now.progress, all: gone / Double(seconds))
        return true
    }

    /// At zero, or Return and Take now before that.
    func take() {
        guard !isTaking, view != nil else { return }
        isTaking = true
        ticker?.stop()
        keys?.release()
        keys = nil
        let id = window.canvas.frozen.screen.displayID
        Task {
            let shot: Result<FrozenScreen, Error>
            do {
                guard let fresh = try await ScreenGrabber.grabAll().first(where: { $0.screen.displayID == id }) else { throw Gone() }
                shot = .success(fresh)
            } catch { shot = .failure(error) }
            guard view != nil else { return } // stopped while the picture was made
            end()
            onShot?(shot)
        }
    }

    private struct Gone: LocalizedError { var errorDescription: String? { "The screen is no longer there." } }

    /// Nothing counts any more.
    func end() {
        ticker?.stop()
        keys?.release()
        keys = nil
        view = nil
        window.root.countdown = nil
        window.canvas.isCounting = false
    }
}
