import AppKit
import CapioCore

/// `Capio --page-check <dir> --area x,y,w,h [--by-hand <seconds> [--wheel]]` with CAPIO_DATA_DIR set: a real full page capture of what is on
/// the screen there (points, top left origin of the main screen). Needs Screen Recording, and Accessibility to scroll by
/// itself; with `--by-hand` something else scrolls and it stops after those seconds
/// (`--wheel`: small turns of the wheel, as from a hand on the trackpad). Leaves `page.png` and `page-check.txt`.
@MainActor
enum PageCheck {
    static func runIfAsked() -> Bool {
        guard let path = argument("--page-check") else { return false }
        guard Prefs.dataDir != nil else { log.error("--page-check needs CAPIO_DATA_DIR"); exit(2) }
        let dir = URL(fileURLWithPath: path, isDirectory: true)
        Snapshot.stayAwake()
        Task {
            do {
                try await run(into: dir)
                try "ok\n".write(to: dir.appendingPathComponent("DONE.txt"), atomically: true, encoding: .utf8)
                exit(0)
            } catch {
                log.error("page check failed: \(error.localizedDescription)")
                try? "\(error.localizedDescription)\n".write(to: dir.appendingPathComponent("FAILED.txt"), atomically: true, encoding: .utf8)
                exit(1)
            }
        }
        return true
    }

    private static func run(into dir: URL) async throws {
        let n = (argument("--area") ?? "").split(separator: ",").compactMap { Double($0) }
        guard n.count == 4, let screen = NSScreen.screens.first else { throw RecordCheck.Failure(errorDescription: "--area x,y,w,h") }
        guard ScreenGrabber.hasPermission else { throw RecordCheck.Failure(errorDescription: "no Screen Recording permission for this build") }
        let area = CGRect(x: n[0], y: n[1], width: n[2], height: n[3])
        let byHand = argument("--by-hand").flatMap(Double.init)
        PageRun.isByHand = byHand != nil
        var lines = ["AXIsProcessTrusted \(AXIsProcessTrusted()), CGPreflightPostEventAccess \(CGPreflightPostEventAccess())",
                     "area \(area), scale \(screen.backingScaleFactor), by hand \(byHand != nil)"]
        let library = Library(), pointer = NSEvent.mouseLocation, front = NSWorkspace.shared.frontmostApplication?.localizedName ?? "none"
        let start = Date(), before = residentMB()
        var fronts: [String] = []
        let watch = NSWorkspace.shared.notificationCenter.addObserver(forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main) { n in
            let app = (n.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?.localizedName ?? "none"
            MainActor.assumeIsolated { fronts.append(String(format: "%@ at %.1f s", app, Date().timeIntervalSince(start))) }
        }
        defer { NSWorkspace.shared.notificationCenter.removeObserver(watch) }
        var isDone = false, most = before
        PageCapture.start(on: screen, area: area, library: library) { isDone = true }
        let page = PageCapture.current
        let hand = CommandLine.arguments.contains("--wheel") ? Task {
            try await Task.sleep(for: .seconds(1.5))
            while !Task.isCancelled { await PageScroll.scroll(by: 37, at: CGPoint(x: area.midX, y: area.midY)); try await Task.sleep(for: .milliseconds(90)) }
        } : nil
        defer { hand?.cancel() }
        while !isDone {
            try await Task.sleep(for: .milliseconds(50))
            most = max(most, residentMB())
            if let byHand, Date().timeIntervalSince(start) > byHand { hand?.cancel(); page?.stop() }
            if Date().timeIntervalSince(start) > 120 { throw RecordCheck.Failure(errorDescription: "took longer than two minutes") }
        }
        let took = Date().timeIntervalSince(start)
        for _ in 0..<100 where library.records.isEmpty { try await Task.sleep(for: .milliseconds(100)) }
        try await Task.sleep(for: .seconds(1.5)) // the card has landed
        guard let page, let record = library.records.first else { throw RecordCheck.Failure(errorDescription: "nothing was saved. \(page?.steps ?? [])") }
        let now = NSEvent.mouseLocation
        lines += ["steps: \(Self.short(page.steps))",
                  "parts \(page.stitcher.parts), said \(page.model.title), picture \(record.pixelWidth) x \(record.pixelHeight), \(record.bytes) bytes, app \(record.app ?? "none")",
                  String(format: "took %.1f s, memory %d MB before, %d MB at most", took, before, most),
                  "pointer \(pointer) before, \(now) after",
                  "in front before \(front), after \(NSWorkspace.shared.frontmostApplication?.localizedName ?? "none"), came to the front: \(fronts.isEmpty ? "nobody" : fronts.joined(separator: ", "))",
                  "card shows it: \(Toast.shared.isShowing(record.id) && Toast.shared.isShown && Toast.shared.isLanded)"]
        try (lines.joined(separator: "\n") + "\n").write(to: dir.appendingPathComponent("page-check.txt"), atomically: true, encoding: .utf8)
        try? FileManager.default.removeItem(at: dir.appendingPathComponent("page.png"))
        try FileManager.default.copyItem(at: library.url(for: record), to: dir.appendingPathComponent("page.png"))
    }

    /// The same step many times over is said once.
    private static func short(_ steps: [String]) -> String {
        var out: [(String, Int)] = []
        for s in steps { if out.last?.0 == s { out[out.count - 1].1 += 1 } else { out.append((s, 1)) } }
        return out.map { $0.1 > 1 ? "\($0.1) x \($0.0)" : $0.0 }.joined(separator: ", ")
    }

    private static func residentMB() -> Int {
        var info = task_vm_info_data_t(), count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let ok = withUnsafeMutablePointer(to: &info) { p in
            p.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
        }
        return ok == KERN_SUCCESS ? Int(info.phys_footprint / 1_048_576) : 0
    }

    private static func argument(_ name: String) -> String? {
        let args = CommandLine.arguments
        return args.firstIndex(of: name).flatMap { $0 + 1 < args.count ? args[$0 + 1] : nil }
    }
}
