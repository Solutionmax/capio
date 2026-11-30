import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// The Trim Video window: drag the yellow handles to what stays, Save cuts it without encoding again.
@MainActor
enum TrimWindow {
    private static var windows: [UUID: TrimController] = [:]

    /// `afterRecording`: opened by the scissors after a recording, so the usual notice (or the upload) comes when
    /// the window is done. From the overview the window only trims; closing it just closes.
    static func open(_ record: CaptureRecord, library: Library, afterRecording: Bool = true) {
        guard record.kind == .screencast else {
            if afterRecording { library.finish(record) }
            return
        }
        if let open = windows[record.id] {
            NSApp.activate()
            open.window.makeKeyAndOrderFront(nil)
            return
        }
        guard library.exists(record) else {
            Toast.shared.showError("The video is not there", detail: "It was moved or deleted in Finder.")
            if afterRecording { library.finish(record) }
            return
        }
        let controller = TrimController(record: record, library: library, afterRecording: afterRecording) { windows[record.id] = nil }
        windows[record.id] = controller
        controller.show()
    }
}

/// One Trim Video window and what happens when it closes.
@MainActor
final class TrimController: NSObject, NSWindowDelegate {
    let window: NSWindow
    let model: TrimModel
    private let library: Library
    private let afterRecording: Bool
    private let onGone: () -> Void
    /// The window is done with the capture (kept or saved): closing must not show a second notice.
    private var settled = false

    static let size = NSSize(width: 900, height: 580)

    init(record: CaptureRecord, library: Library, afterRecording: Bool, onGone: @escaping () -> Void = {}) {
        self.library = library
        self.afterRecording = afterRecording
        self.onGone = onGone
        model = TrimModel(record: record, url: library.url(for: record))
        window = NSWindow(contentRect: NSRect(origin: .zero, size: Self.size), styleMask: [.titled, .closable, .miniaturizable, .resizable],
                          backing: .buffered, defer: false)
        super.init()
        window.title = "Trim Video · \(CaptureNaming.title(record))"
        window.isReleasedWhenClosed = false
        window.delegate = self
        let host = NSHostingController(rootView: TrimView(model: model, keepWhole: { [weak self] in self?.keepWhole() },
                                                          save: { [weak self] in self?.save() }))
        host.sizingOptions = [.minSize]
        window.contentViewController = host
        window.setContentSize(Self.size)
        window.center()
    }

    func show() {
        Task { await model.load() }
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    private func keepWhole() {
        settle(with: model.record)
        window.close()
    }

    /// Once per window: after a recording the notice (or the link) for what was kept.
    private func settle(with record: CaptureRecord?, trimmed: Bool = false) {
        guard !settled else { return }
        settled = true
        guard let record else { return }
        if afterRecording { library.finish(record) } else if trimmed { library.showTrimmed(record) }
    }

    /// Save: the cut replaces the file, the history gets the new size and length. Internal for the snapshot run,
    /// which drives the same path as the button.
    func save() {
        guard !model.isSaving else { return }
        let range = TrimMath.clamp(model.range, duration: model.duration)
        guard model.duration > 0, !TrimMath.isWhole(range, duration: model.duration) else { keepWhole(); return }
        let record = model.record
        guard library.exists(record) else {
            Toast.shared.showError("The video is not there", detail: "It was moved or deleted while this window was open.")
            return
        }
        guard library.beginTrim(record.id) else {
            Toast.shared.showInfo("Still making the link", detail: "Trim the video once the link is ready.")
            return
        }
        model.beginSaving()
        Task {
            defer { library.endTrim(record.id) }
            do {
                let result = try await VideoTrimmer.trim(model.url, to: range)
                Thumbnails.forget(model.url)
                let updated = library.applyTrim(record, bytes: result.bytes, duration: result.duration)
                // Done with the file before the notice: after a recording that may start the upload.
                library.endTrim(record.id)
                settle(with: updated, trimmed: true)
                window.close()
            } catch {
                log.error("trim failed: \(error.localizedDescription)")
                model.endSaving()
                Toast.shared.showError("Could not trim the video", detail: "\(error.localizedDescription) The whole video is still there.")
            }
        }
    }

    // MARK: NSWindowDelegate

    /// No closing halfway through a save: the cut is about to replace the file.
    func windowShouldClose(_ sender: NSWindow) -> Bool { !model.isSaving }

    func windowWillClose(_ notification: Notification) {
        settle(with: model.record)
        model.stop()
        onGone()
    }
}

/// What the Trim Video window shows: the player, the filmstrip, the handles and the numbers.
@MainActor
final class TrimModel: ObservableObject {
    enum Grab { case start, end, playhead }

    let record: CaptureRecord
    let url: URL
    let player: AVPlayer
    /// The size on disk before trimming.
    let bytes: Int64
    @Published private(set) var duration: Double
    @Published private(set) var range: TrimRange
    @Published private(set) var playhead: Double = 0
    @Published private(set) var isPlaying = false
    @Published private(set) var isSaving = false
    @Published private(set) var frames: [NSImage] = []
    /// The frame under the playhead, behind the player: what an off screen picture of the window shows.
    @Published private(set) var still: NSImage?
    @Published private(set) var aspect: CGFloat
    /// Off for the snapshot run, where a player layer draws nothing.
    @Published var showsPlayer = true

    private let asset: AVURLAsset
    private var observer: Any?
    private var stillTask: Task<Void, Never>?
    /// Where the pointer took hold of a handle, so the handle does not jump to the pointer.
    private var grabOffset: Double = 0

    /// Thumbnails across a strip of this many points; more is not needed to find a spot.
    static let stripWidth: CGFloat = 820
    static let stripHeight: CGFloat = 58

    init(record: CaptureRecord, url: URL) {
        self.record = record
        self.url = url
        asset = AVURLAsset(url: url)
        player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
        player.actionAtItemEnd = .pause
        bytes = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init) ?? record.bytes
        let length = record.duration ?? 0
        duration = length
        range = .whole(length)
        aspect = record.pixelWidth > 0 && record.pixelHeight > 0 ? CGFloat(record.pixelWidth) / CGFloat(record.pixelHeight) : 16 / 9
        observer = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 30), queue: .main) { [weak self] time in
            MainActor.assumeIsolated { self?.tick(time.seconds) }
        }
    }

    /// The exact length and picture shape from the file, the first frame and the filmstrip.
    func load() async {
        do {
            let exact = try await asset.load(.duration).seconds
            if exact > 0, exact.isFinite {
                duration = exact
                range = .whole(exact)
            }
            if let track = try await asset.loadTracks(withMediaType: .video).first {
                let (natural, transform) = try await track.load(.naturalSize, .preferredTransform)
                let shown = CGRect(origin: .zero, size: natural).applying(transform)
                if shown.width > 0, shown.height > 0 { aspect = abs(shown.width / shown.height) }
            }
        } catch {
            log.error("trim: could not read the video: \(error.localizedDescription)")
        }
        await makeStill(at: 0)
        await makeFrames()
    }

    private func makeFrames() async {
        let gen = AVAssetImageGenerator(asset: asset)
        gen.appliesPreferredTrackTransform = true
        gen.maximumSize = CGSize(width: 320, height: 320)
        let tolerance = CMTime(seconds: 0.5, preferredTimescale: 600)
        gen.requestedTimeToleranceBefore = tolerance
        gen.requestedTimeToleranceAfter = tolerance
        let count = min(max(Int((Self.stripWidth / (Self.stripHeight * aspect)).rounded(.up)), 4), 24)
        var out: [NSImage] = []
        for i in 0..<count {
            let t = CMTime(seconds: (Double(i) + 0.5) / Double(count) * duration, preferredTimescale: 600)
            guard let cg = try? await gen.image(at: t).image else { continue }
            out.append(NSImage(cgImage: cg, size: .zero))
        }
        frames = out
    }

    private func makeStill(at t: Double) async {
        let gen = AVAssetImageGenerator(asset: asset)
        gen.appliesPreferredTrackTransform = true
        gen.maximumSize = CGSize(width: 1800, height: 1800)
        gen.requestedTimeToleranceBefore = .zero
        gen.requestedTimeToleranceAfter = CMTime(value: 1, timescale: 30)
        guard let cg = try? await gen.image(at: CMTime(seconds: t, preferredTimescale: 600)).image, !Task.isCancelled else { return }
        still = NSImage(cgImage: cg, size: .zero)
    }

    // MARK: playing and looking

    func togglePlay() {
        if isPlaying { pause(); return }
        guard !isSaving, duration > 0 else { return }
        let from = TrimMath.playFrom(playhead, range: range)
        if from != playhead { look(at: from) }
        player.play()
        isPlaying = true
    }

    private func pause() {
        player.pause()
        isPlaying = false
    }

    /// Playback stops at the end handle, so what plays is what Save keeps.
    private func tick(_ t: Double) {
        guard isPlaying, t.isFinite else { return }
        playhead = t
        if t >= range.end || player.rate == 0 {
            pause()
            if t >= range.end { look(at: range.end) }
        }
    }

    /// Shows the frame at `t`, paused.
    func look(at t: Double) {
        let time = min(max(t, 0), duration)
        playhead = time
        player.seek(to: CMTime(seconds: time, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
        // The player shows the frame itself; a still is only needed where there is no player (snapshot run).
        guard !showsPlayer else { return }
        stillTask?.cancel()
        stillTask = Task { [weak self] in await self?.makeStill(at: time) }
    }

    // MARK: the strip

    /// What a press at `x` takes hold of: a handle when it is near one (the closer wins), else the playhead.
    func grab(atX x: Double, width: Double) -> Grab {
        let sx = TrimMath.x(of: range.start, width: width, duration: duration)
        let ex = TrimMath.x(of: range.end, width: width, duration: duration)
        let nearStart = x >= sx - 8 && x <= sx + 18, nearEnd = x >= ex - 18 && x <= ex + 8
        if isPlaying { pause() }
        switch (nearStart, nearEnd) {
        case (true, true): return abs(x - sx) <= abs(x - ex) ? hold(.start, at: x, handle: sx) : hold(.end, at: x, handle: ex)
        case (true, false): return hold(.start, at: x, handle: sx)
        case (false, true): return hold(.end, at: x, handle: ex)
        default: grabOffset = 0; return .playhead
        }
    }

    private func hold(_ g: Grab, at x: Double, handle: Double) -> Grab {
        grabOffset = handle - x
        return g
    }

    /// The pointer moved to `x` while holding `g`. A handle shows the frame it is on, so the cut can be chosen by eye.
    func drag(_ g: Grab, toX x: Double, width: Double) {
        let t = TrimMath.time(atX: x + grabOffset, width: width, duration: duration)
        switch g {
        case .start:
            range = TrimMath.moveStart(range, to: t, duration: duration)
            look(at: range.start)
        case .end:
            range = TrimMath.moveEnd(range, to: t, duration: duration)
            look(at: range.end)
        case .playhead:
            look(at: t)
        }
    }

    /// Snapshot run: a known state without the mouse.
    func demo(range r: TrimRange, playhead t: Double) async {
        range = TrimMath.clamp(r, duration: duration)
        playhead = t
        await makeStill(at: t)
    }

    // MARK: saving

    /// Lets go of the file while the cut replaces it.
    func beginSaving() {
        pause()
        isSaving = true
        player.replaceCurrentItem(with: nil)
    }

    func endSaving() {
        isSaving = false
        player.replaceCurrentItem(with: AVPlayerItem(asset: asset))
        look(at: playhead)
    }

    func stop() {
        pause()
        stillTask?.cancel()
        if let observer { player.removeTimeObserver(observer) }
        observer = nil
        player.replaceCurrentItem(with: nil)
    }
}
