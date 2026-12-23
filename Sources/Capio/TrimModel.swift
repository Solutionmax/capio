import AppKit
import AVFoundation
import CapioCore

/// The film strip and what it plays: the player, the frames, the grips and the numbers. In the strip after a recording and in the
/// Trim Video window.
@MainActor
final class TrimModel: ObservableObject {
    enum Grab { case start, end, playhead }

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
    /// How loud it is over the whole length, 0 to 1; empty without sound.
    @Published private(set) var wave: [Float] = []
    /// The frame under the playhead, behind the player: what an off screen picture of the window shows.
    @Published private(set) var still: NSImage?
    @Published private(set) var aspect: CGFloat
    /// Off for the snapshot run, where a player layer draws nothing.
    @Published var showsPlayer = true
    /// Goes back to the start grip at the end grip, instead of stopping there.
    var loops = false
    /// The way to the clicks; nil when there is none to choose.
    let zoom: VideoZoom?
    @Published private(set) var isZoomed: Bool

    private let asset: AVURLAsset
    private var observer: Any?
    private var stillTask: Task<Void, Never>?
    /// How the picture is made with the zoom on: the same for the player, the frames and the file.
    private var composition: AVVideoComposition?
    private var zoomTask: Task<Void, Never>?
    /// Where the pointer took hold of a handle, so the handle does not jump to the pointer.
    private var grabOffset: Double = 0

    /// Thumbnails across a strip of this many points; more is not needed to find a spot.
    static let stripWidth: CGFloat = 820
    static let stripHeight: CGFloat = 42

    init(url: URL, record: CaptureRecord? = nil, zoom: VideoZoom? = nil) {
        self.url = url
        self.zoom = zoom
        isZoomed = zoom?.isOn ?? false
        asset = AVURLAsset(url: url)
        player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
        player.actionAtItemEnd = .pause
        bytes = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init) ?? record?.bytes ?? 0
        let length = record?.duration ?? 0
        duration = length
        range = .whole(length)
        aspect = record.flatMap { $0.pixelWidth > 0 && $0.pixelHeight > 0 ? CGFloat($0.pixelWidth) / CGFloat($0.pixelHeight) : nil } ?? 16 / 9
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
        if let zoom {
            do { composition = try await zoom.composition(for: asset, isPlaying: true) } catch { log.error("trim: no zoom to show: \(error.localizedDescription)") }
            player.currentItem?.videoComposition = isZoomed ? composition : nil
        }
        await makeStill(at: 0)
        await makeFrames()
        let url = url
        wave = await Task.detached(priority: .utility) { await SoundWave.read(url, count: 107) }.value
    }

    /// The switch: at once in the picture and in the strip, and remembered for the next recording.
    func set(zoom on: Bool) {
        guard let zoom, on != isZoomed else { return }
        zoom.isOn = on
        isZoomed = on
        Prefs.defaults.set(on, forKey: Prefs.Key.autoZoom)
        player.currentItem?.videoComposition = on ? composition : nil
        if !isPlaying { look(at: playhead) }
        zoomTask?.cancel()
        if composition != nil { zoomTask = Task { await makeFrames() } } // else it is still being made, and the frames come after it
    }

    private func makeFrames() async {
        let zoomed = isZoomed
        let gen = AVAssetImageGenerator(asset: asset)
        gen.appliesPreferredTrackTransform = true
        gen.videoComposition = isZoomed ? composition : nil
        gen.maximumSize = CGSize(width: 320, height: 320)
        let tolerance = CMTime(seconds: 0.5, preferredTimescale: 600)
        gen.requestedTimeToleranceBefore = tolerance
        gen.requestedTimeToleranceAfter = tolerance
        let count = min(max(Int((Self.stripWidth / (Self.stripHeight * aspect)).rounded(.up)), 4), 24)
        var out: [NSImage] = []
        for i in 0..<count {
            let t = CMTime(seconds: (Double(i) + 0.5) / Double(count) * duration, preferredTimescale: 600)
            guard let cg = try? await gen.image(at: t).image else { continue }
            guard !Task.isCancelled, zoomed == isZoomed else { return } // the switch makes its own
            out.append(NSImage(cgImage: cg, size: .zero))
        }
        frames = out
    }

    private func makeStill(at t: Double) async {
        let gen = AVAssetImageGenerator(asset: asset)
        gen.appliesPreferredTrackTransform = true
        gen.videoComposition = isZoomed ? composition : nil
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
        if loops, t >= range.end - 0.02 || player.rate == 0 {
            look(at: range.start)
            player.play()
            return
        }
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

    /// Plays from the start without a sound: right after a recording nobody asked for noise. The play button gives the sound.
    func preview() {
        player.isMuted = true
        togglePlay()
    }

    func pressPlay() {
        player.isMuted = false
        togglePlay()
    }

    /// A step along, for the arrow keys.
    func step(_ seconds: Double) {
        if isPlaying { pause() }
        look(at: playhead + seconds)
    }

    /// The part that stays begins or ends where the playhead is (keys I and O).
    func cutHere(start: Bool) {
        range = start ? TrimMath.moveStart(range, to: playhead, duration: duration) : TrimMath.moveEnd(range, to: playhead, duration: duration)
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
        if isPlaying { pause() }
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
        zoomTask?.cancel()
        if let observer { player.removeTimeObserver(observer) }
        observer = nil
        player.replaceCurrentItem(with: nil)
    }
}

/// The sound of a video as a row of bars.
enum SoundWave {
    /// The loudest moment in each of `count` equal pieces, 0 to 1. Empty when there is no sound to read.
    static func read(_ url: URL, count: Int) async -> [Float] {
        let asset = AVURLAsset(url: url)
        guard let track = try? await asset.loadTracks(withMediaType: .audio).first, let seconds = try? await asset.load(.duration).seconds,
              seconds > 0, let reader = try? AVAssetReader(asset: asset) else { return [] }
        let rate = 8_000.0
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { return [] }
        reader.add(output)
        guard reader.startReading() else { return [] }
        var peaks = [Float](repeating: 0, count: count), at = 0
        let each = max(1, Int(seconds * rate / Double(count)))
        while let buffer = output.copyNextSampleBuffer(), !Task.isCancelled {
            guard let block = CMSampleBufferGetDataBuffer(buffer) else { continue }
            var length = 0, start: UnsafeMutablePointer<Int8>?
            guard CMBlockBufferGetDataPointer(block, atOffset: 0, lengthAtOffsetOut: nil, totalLengthOut: &length, dataPointerOut: &start) == noErr, let start else { continue }
            start.withMemoryRebound(to: Int16.self, capacity: length / 2) { p in
                for i in 0..<(length / 2) { let k = min((at + i) / each, count - 1); peaks[k] = max(peaks[k], Float(abs(Int(p[i]))) / 32_768) }
            }
            at += length / 2
        }
        // Speech sits low on a straight scale.
        return peaks.contains { $0 > 0.002 } ? peaks.map { min(1, $0.squareRoot() * 1.15) } : []
    }
}
