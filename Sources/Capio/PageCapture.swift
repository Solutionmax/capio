import AppKit
import CapioCore

/// Full page: scrolls what is under the area and puts the parts together with `PageStitcher`.
@MainActor
enum PageCapture {
    private static var run: PageRun?
    static var isRunning: Bool { run != nil }

    /// `area` in the screen's view points (top left origin). The overlay is already gone. `onEnd` always comes, once.
    static func start(on screen: NSScreen, area: CGRect, library: Library, onEnd: @escaping () -> Void) {
        guard run == nil else { onEnd(); return }
        let r = PageRun(screen: screen, area: area, library: library)
        run = r
        Task {
            await r.go()
            run = nil
            onEnd()
        }
    }

    /// The one that is running (checks and scenes).
    static var current: PageRun? { run }
}

/// One full page capture: look, scroll half an area, look again, until the page ends or the user says so.
@MainActor
final class PageRun {
    private enum Wish { case none, stop, cancel }

    let screen: NSScreen
    /// What is captured, in the screen's view points and on whole pixels.
    let area: CGRect
    let model = PageModel()
    let stitcher: PageStitcher
    private let library: Library
    private let scale: CGFloat
    private let panels: PagePanels
    private var grabber: PageGrabber?
    private var wish = Wish.none
    /// The page is this many points further down than it was at the start, as far as the pictures tell.
    private var offset: CGFloat = 0
    /// Scrolled through an empty part since then, or against the end of the page: that looks the same.
    private var unsure: CGFloat = 0
    /// Scrolled since the last part that is in the picture.
    private var pending: CGFloat = 0
    /// The first part: where the page has to be put back to.
    private var first: CGImage?
    /// How it went, for `--page-check`.
    private(set) var steps: [String] = []
    /// Set by a check: the user (or a test page) does the scrolling, whatever is allowed.
    static var isByHand = false

    /// After this many steps with nothing to see the page is taken to have ended before them.
    private static let mostEmpty = 12
    private static let mostTries = 4

    init(screen: NSScreen, area: CGRect, library: Library) {
        self.screen = screen
        self.library = library
        scale = screen.backingScaleFactor
        let px = SelectionMath.pixelRect(area.intersection(CGRect(origin: .zero, size: screen.frame.size)), scale: scale)
        self.area = CGRect(x: px.minX / scale, y: px.minY / scale, width: px.width / scale, height: px.height / scale)
        stitcher = PageStitcher(margin: min(Int(30 * scale), Int(px.height) / 8))
        panels = PagePanels(screen: screen, area: self.area, model: model)
    }

    /// The area in Cocoa screen coordinates.
    private var place: CGRect { CGRect(x: screen.frame.minX + area.minX, y: screen.frame.maxY - area.maxY, width: area.width, height: area.height) }
    /// The middle of the area in CG global space: where the scroll events go.
    private var middle: CGPoint {
        let b = screen.displayID.map(CGDisplayBounds) ?? .zero
        return CGPoint(x: b.minX + area.midX, y: b.minY + area.midY)
    }

    /// About how far it scrolls at a time.
    private var step: CGFloat { max((area.height / 2).rounded(.down), 20) }
    /// Every row of the page has to come by twice, once without the scroll bar: bars that stand still take from what is seen of it.
    private var turn: CGFloat { max(((area.height - CGFloat(stitcher.still) / scale) / 2).rounded(.down), (step * 0.6).rounded()) }

    func stop() { if wish == .none { wish = .stop } }
    func cancel() { wish = .cancel }

    func go() async {
        let app = ScreenGrabber.app(under: place)
        model.onStop = { [weak self] in self?.stop() }
        model.onCancel = { [weak self] in self?.cancel() }
        model.isByHand = Self.isByHand || !PageScroll.isAllowed
        panels.show()
        var problem: String?
        do {
            let grabber = try await PageGrabber(screen: screen, area: area, scale: scale, hiding: panels.windows)
            self.grabber = grabber
            // Asked before anything moves.
            async let pageEnd = model.isByHand ? nil : PageScroll.pageEnd(at: middle, of: app?.pid ?? 0)
            // The window loses the keyboard to Capio: the ring around a text field and the caret in it go away first, else a bar
            // with one looks different in the parts that follow.
            try? await Task.sleep(for: .seconds(0.3))
            let image = try await grabber.quiet(after: nil)
            first = image
            model.total = await pageEnd.flatMap { end in
                let left = end - (middle.y + area.height / 2)
                return left > -1 ? 1 + Int((left / step).rounded(.up)) : nil
            }
            _ = await add(image, expected: nil)
            if model.isByHand { try await byHand(grabber) }
            if !model.isByHand { try await scrolling(grabber) }
        } catch {
            log.error("full page failed: \(error.localizedDescription)")
            problem = error.localizedDescription
        }
        await end(app: app, problem: problem)
    }

    // MARK: the loop

    /// Capio scrolls: half an area at a time, so every part overlaps the one before it.
    private func scrolling(_ grabber: PageGrabber) async throws {
        var still = 0, empty = 0, tries = 0, before = first
        while wish == .none {
            // A step that did nothing: the page may be late, or at its end. Then only a little, both together have to stay in sight.
            if tries == 0 { await scroll(still == 0 ? turn : (turn / 4).rounded()) }
            let image = try await grabber.quiet(after: before, late: still == 0 ? 0.3 : 1.2)
            guard wish == .none else { return }
            before = image
            let result = await add(image, expected: Int((pending * scale).rounded()))
            steps.append("\(result) after \(Int(pending))")
            if result != .still { still = 0 }
            if result != .empty { empty = 0 }
            switch result {
            case .first: break
            case .added(let px):
                offset += CGFloat(px) / scale // with the empty part before it
                unsure = 0
                pending = 0
                tries = 0
            case .full: return
            case .empty:
                // The stitcher counts these itself; the way back does too.
                empty += 1
                unsure += pending
                pending = 0
                if empty >= Self.mostEmpty { return }
            case .still:
                still += 1
                tries = 0
                if still >= 2 {
                    pending = 0 // the end: those did nothing
                    // The scroll bar is still there. Once it is gone the last rows are looked at again.
                    try? await Task.sleep(for: .seconds(0.75))
                    if wish == .none { _ = await add(try await grabber.grab(), expected: nil) }
                    return
                }
                // A page that loads more when you come to its end gets a moment for it.
                try? await Task.sleep(for: .seconds(0.35))
            case .lost:
                tries += 1
                guard tries <= Self.mostTries else { model.note = "The page changed"; return }
                let back = (pending / 2).rounded()
                await PageScroll.scroll(by: -back, at: middle)
                pending -= back
            }
        }
    }

    private func scroll(_ points: CGFloat) async {
        await PageScroll.scroll(by: points, at: middle)
        pending += points
    }

    /// Without Accessibility the user scrolls and Capio looks along, as often as it can. Ends with Stop, or when Capio may
    /// scroll after all: then it goes on by itself.
    private func byHand(_ grabber: PageGrabber) async throws {
        var lost = 0, still = 0, emptied = 0
        let wheel = PageWheel(over: place)
        defer { wheel.stop() }
        while wish == .none {
            if !Self.isByHand, PageScroll.isAllowed {
                model.isByHand = false
                model.note = nil
                return
            }
            let image = try await grabber.grab()
            let went = Int((wheel.sum * scale).rounded()), before = wheel.sum
            let result = await add(image, expected: went > 0 ? went : nil)
            if result != .still { steps.append("\(result)"); still = 0 }
            switch result {
            case .added(let px):
                offset += CGFloat(px) / scale
                lost = 0
                // The wheel is ahead of the picture: what the picture does not show yet is for the next one. Not without end, there
                // are pages that move less than the wheel says.
                wheel.sum = min(max(wheel.sum - CGFloat(px - emptied) / scale, 0), 120)
                emptied = 0
            case .empty:
                emptied += went
                wheel.sum -= before
                lost = 0
            case .still:
                still += 1
                if still > 4 { wheel.sum -= before } // the end of the page, or it can not scroll
            case .full: return
            case .lost: lost += 1
            default: break
            }
            // One picture halfway a jump means nothing; a page that stays out of reach does.
            model.note = lost > 5 ? "Scroll back a little" : nil
            try? await Task.sleep(for: .milliseconds(lost > 0 || result != .still ? 15 : 60))
        }
    }

    /// Measuring takes a moment on a large screen: not on the main thread.
    private func add(_ image: CGImage, expected: Int?) async -> PageStitcher.Step {
        let stitcher = stitcher, isExact = expected != nil
        let result = await Task.detached(priority: .userInitiated) { stitcher.add(image, expected: expected, isExact: isExact) }.value
        switch result {
        case .first, .added, .full:
            var far = offset
            if case .added(let px) = result { far += CGFloat(px) / scale }
            model.show(stitcher.picture(maxPixelWidth: PageStitcher.previewWidth), part: model.isByHand ? stitcher.parts : 1 + Int((far / step).rounded(.up)))
            panels.sweep()
        default: break
        }
        return result
    }

    // MARK: the end

    private func end(app: SourceApp?, problem: String?) async {
        let isKept = wish != .cancel && stitcher.parts > 0
        let from = panels.stripRect
        let stitcher = stitcher
        if isKept { model.note = nil }
        let hides = Prefs.privateDetails == .hide, scale = scale, turn = Clipboard.turn
        // With Hide at once a page never exists uncovered, not even for the moment that it flies.
        let made = isKept ? await Task.detached(priority: .userInitiated) { () -> (CGImage, CGImage, Bool)? in
            guard !hides, let small = stitcher.picture(maxPixelWidth: PageStitcher.previewWidth) else {
                return stitcher.picture(isLast: true).flatMap { Exporter.covered($0, scale: scale) }.map { ($0.image, Exporter.small($0.image, width: PageStitcher.previewWidth), $0.isRead) }
            }
            return stitcher.picture(isLast: true).map { ($0, small, true) }
        }.value : nil
        panels.hide()
        if let (picture, small, isRead) = made {
            Flight.launch(small, from: from, radius: 12)
            library.saveScreenshot(picture, scale: scale, app: app, isRead: isRead, turn: turn)
        } else if wish != .cancel {
            Toast.shared.showError("Could not take the full page", detail: problem ?? "The picture could not be made.")
        }
        await putBack()
    }

    /// The page goes back to where it was: up by what is sure, then in steps until it shows what it showed at the start.
    private func putBack() async {
        guard !model.isByHand, offset + unsure + pending > 0, let first, let grabber else { return }
        await PageScroll.scroll(by: -offset, at: middle)
        var left = Int((unsure + pending) / step) + 3
        while left > 0 {
            left -= 1
            guard let now = try? await grabber.quiet(after: nil) else { return }
            let off = await Task.detached { PageStitcher.distance(from: first, to: now) }.value
            if off == 0 { return }
            await PageScroll.scroll(by: off.map { -CGFloat($0) / scale } ?? -step, at: middle)
        }
    }
}
