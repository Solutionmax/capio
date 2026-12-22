import AppKit
import CapioCore
import SwiftUI

/// Looks for a new Capio when the app starts and once a day, and walks the user through installing it.
@MainActor
final class UpdateController: NSObject, ObservableObject, NSWindowDelegate {
    static let shared = UpdateController()

    enum Phase: Equatable {
        case checking
        case available(UpdateInfo)
        case downloading(UpdateInfo, Double)
        case ready(UpdateInfo)
        case upToDate
        case failed(String, String)
    }

    @Published private(set) var phase: Phase = .checking
    /// The line under the version in Settings.
    @Published private(set) var status = ""
    /// The version that waits, for the menu bar icon, the overview and Settings; nil when there is none or it was skipped.
    @Published private(set) var waiting: String?
    /// True while the user selects an area or records; nothing pops up or restarts then.
    var isBusy: () -> Bool = { false }

    let current = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "development build"
    private let updater = Updater()
    private var window: ClearWindow?
    private var work: Task<Void, Never>?
    private var found: UpdateInfo?
    private var prepared: (info: UpdateInfo, app: URL)?
    private var installOnQuit = false
    private var started = Date()
    private var nextTry = Date.distantPast

    private static let day: TimeInterval = 86_400, retry: TimeInterval = 3_600, tick: UInt64 = 300

    override init() {
        super.init()
        refreshStatus()
    }

    /// Called once at launch: says so after an update, then checks now and every day.
    func start() {
        if CommandLine.arguments.contains("--updated") {
            Toast.shared.showUpdated(version: current)
        }
        Task { [weak self] in
            try? await Task.sleep(nanoseconds: 5 * 1_000_000_000)
            var first = true
            while let self, !Task.isCancelled {
                let due = first || Date().timeIntervalSince(Prefs.lastUpdateCheck ?? .distantPast) >= Self.day
                // Nothing new is looked for while a download runs or a checked update waits to be installed.
                if due, Prefs.autoCheck, Date() >= self.nextTry, self.work == nil, self.prepared == nil, self.window?.isVisible != true, !self.isBusy() {
                    first = false
                    await self.check(manual: false)
                }
                try? await Task.sleep(nanoseconds: Self.tick * 1_000_000_000)
            }
        }
    }

    /// From the menu and Check Now: always answers, also with "up to date" or what went wrong.
    func checkNow() {
        if let prepared { show(.ready(prepared.info)); return }
        // A download is under way, also one that started by itself: show that one.
        if work != nil, case .downloading = phase { show(phase); return }
        show(.checking)
        Task { await check(manual: true) }
    }

    private func check(manual: Bool) async {
        guard let updater else {
            if manual { show(.failed("Could not check for updates", UpdateFailure.notConfigured.localizedDescription)) }
            return
        }
        do {
            let info = try await updater.check()
            Prefs.lastUpdateCheck = Date()
            found = info
            refreshStatus()
            guard let info else {
                if manual { show(.upToDate) }
                return
            }
            if manual { show(.available(info)); return }
            guard Prefs.skippedVersion != info.version else { return }
            if Prefs.autoInstall { download(info, silent: true) } else { show(.available(info)) }
        } catch {
            nextTry = Date().addingTimeInterval(Self.retry)
            log.error("update check failed: \(error.localizedDescription)")
            if manual { show(.failed("Could not check for updates", error.localizedDescription)) }
        }
    }

    // MARK: buttons

    func install() {
        guard case .available(let info) = phase else { return }
        download(info, silent: false)
    }

    func skip() {
        if case .available(let info) = phase {
            Prefs.skippedVersion = info.version
            refreshStatus()
            Toast.shared.showInfo("Version \(UpdateInfo.short(info.version)) skipped", detail: "It stays in Settings, Updates.")
        }
        close()
    }

    func close() {
        window?.close()
    }

    func cancelDownload() {
        work?.cancel()
        work = nil
        window?.close()
    }

    func relaunch() {
        guard let prepared else { return }
        guard !isBusy() else {
            Toast.shared.showInfo("Capio is still busy", detail: "Finish or save what you are doing, then restart. The update stays ready.")
            return
        }
        self.prepared = nil
        do {
            try Updater.scheduleInstall(update: prepared.app, replacing: Bundle.main.bundleURL, pid: ProcessInfo.processInfo.processIdentifier, relaunch: true)
            // Not from inside a task: whatever is still to be saved could then not run before Capio goes.
            RunLoop.main.perform { MainActor.assumeIsolated { NSApp.terminate(nil) } }
        } catch {
            show(.failed("The update could not be installed", error.localizedDescription))
        }
    }

    func installWhenQuitting() {
        installOnQuit = true
        close()
    }

    /// Install on Quit: the swap happens once Capio is gone, and Capio stays closed.
    func willTerminate() {
        guard installOnQuit, let prepared else { return }
        self.prepared = nil
        try? Updater.scheduleInstall(update: prepared.app, replacing: Bundle.main.bundleURL, pid: ProcessInfo.processInfo.processIdentifier, relaunch: false)
    }

    // MARK: download

    private func download(_ info: UpdateInfo, silent: Bool) {
        guard let updater, work == nil, prepared == nil else { return }
        started = Date()
        if silent { phase = .downloading(info, 0) } else { show(.downloading(info, 0)) }
        work = Task { [weak self] in
            do {
                let app = try await updater.prepare(info, bundleIdentifier: Bundle.main.bundleIdentifier ?? "net.solutionmax.capio") { fraction in
                    Task { @MainActor in
                        guard let self, case .downloading(let now, _) = self.phase, now == info else { return }
                        self.phase = .downloading(info, fraction)
                    }
                }
                // Cancelled at the last moment: the download goes, and whoever cancelled already let go of `work`.
                guard let self, !Task.isCancelled else {
                    try? FileManager.default.removeItem(at: app.deletingLastPathComponent().deletingLastPathComponent())
                    return
                }
                self.work = nil
                self.prepared = (info, app)
                self.refreshStatus()
                // By itself only when nobody is looking at the window; otherwise the user picks the moment.
                guard silent, self.window?.isVisible != true else { self.show(.ready(info)); return }
                // Never restart under a selection or a recording.
                while self.isBusy() { try? await Task.sleep(nanoseconds: 5 * 1_000_000_000) }
                // The user may have opened the window meanwhile and chosen Install on Quit.
                guard !self.installOnQuit, self.window?.isVisible != true, self.prepared?.info == info else { return }
                self.relaunch()
            } catch {
                guard let self, !Task.isCancelled else { return }
                self.work = nil
                log.error("update failed: \(error.localizedDescription)")
                if !silent || self.window?.isVisible == true { self.show(.failed("The update could not be installed", error.localizedDescription)) }
            }
        }
    }

    /// "about 4 seconds" from how fast the download went so far; empty until there is something to go on.
    func timeLeft(at fraction: Double) -> String {
        let elapsed = Date().timeIntervalSince(started)
        guard fraction > 0.05, elapsed > 0.5 else { return "" }
        let left = Int((elapsed * (1 - fraction) / fraction).rounded(.up))
        return left >= 90 ? "about \(left / 60) minutes" : "about \(max(left, 1)) second\(left > 1 ? "s" : "")"
    }

    // MARK: window

    private func show(_ next: Phase) {
        phase = next
        refreshStatus()
        makeWindow().open()
    }

    /// The window, not on the screen yet the first time.
    @discardableResult
    func makeWindow() -> ClearWindow {
        if let window { return window }
        let w = ClearWindow(title: "Software Update", size: CGSize(width: UpdateView.width, height: UpdateView.tallest), radius: 34, lights: false,
                            content: UpdateView(model: self) { [weak self] in self?.window?.grow(to: $0) })
        w.delegate = self
        window = w
        w.contentView?.layoutSubtreeIfNeeded() // so it is born at the height of what it says
        return w
    }

    /// Closing during a download is Cancel; everywhere else it is Later.
    func windowWillClose(_ notification: Notification) {
        if case .downloading = phase { work?.cancel(); work = nil }
        refreshStatus()
    }

    private func refreshStatus() {
        waiting = prepared?.info.version ?? found.flatMap { $0.version == Prefs.skippedVersion ? nil : $0.version }
        if let prepared { status = "Version \(UpdateInfo.short(prepared.info.version)) is ready to install"; return }
        if let found { status = "Version \(UpdateInfo.short(found.version)) is there"; return }
        guard updater != nil else { status = "Updates are not set up for this build"; return }
        guard let checked = Prefs.lastUpdateCheck else { status = "Not checked yet"; return }
        let time = checked.formatted(date: .omitted, time: .shortened)
        let day = Calendar.current.isDateInToday(checked) ? "today" : Calendar.current.isDateInYesterday(checked) ? "yesterday" : checked.formatted(date: .abbreviated, time: .omitted)
        status = "You have the newest version. Checked \(day) at \(time)"
    }

    /// Snapshots and scenes: set what the window and Settings show without a check.
    func demo(_ next: Phase, waiting version: String? = nil) {
        phase = next
        refreshStatus()
        guard let version else { return }
        waiting = version
        status = "Version \(UpdateInfo.short(version)) is ready to install"
    }
}
