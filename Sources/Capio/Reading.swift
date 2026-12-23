import AppKit
import CapioCore
import Vision

/// What stands on a picture: its lines, its codes and what is private in them. In points of the picture, top left origin.
struct Reading: Sendable {
    let lines: [TextLine]
    let codes: [ReadCode]
    let details: [PrivateDetail]
    /// It could not be read, or not all of it: that nothing was found means nothing then.
    var failed = false
    static let nothing = Reading(lines: [], codes: [], details: [], failed: true)

    /// Slow (a second for a whole screen): not on the main thread. A full page is read in pieces, or its letters get too small to read.
    static func read(_ image: CGImage, scale: CGFloat, job: ReadJob = ReadJob()) -> Reading {
        let whole = CGSize(width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale)
        guard image.height > tallest else { return read(piece: image, size: whole, from: 0, scale: scale, job: job) }
        var lines: [TextLine] = [], codes: [ReadCode] = [], failed = false
        for top in stride(from: 0, to: image.height, by: piece) {
            // Half a line at the end of a piece is a whole one in the next.
            let r = CGRect(x: 0, y: top, width: image.width, height: min(piece + overlap, image.height - top))
            guard !job.isCancelled, let part = image.cropping(to: r) else { failed = true; break }
            let read = read(piece: part, size: CGSize(width: whole.width, height: r.height / scale), from: CGFloat(top) / scale, scale: scale, job: job)
            failed = failed || read.failed
            lines += read.lines.filter { l in !lines.contains { $0.text == l.text && $0.box.intersects(l.box) } }
            codes += read.codes.filter { c in !codes.contains { $0.text == c.text && $0.box.intersects(c.box) } }
        }
        return Reading(lines: lines, codes: codes, details: distinct(lines), failed: failed)
    }

    private static let tallest = 4_000, piece = 2_400, overlap = 160

    /// A line that was cut in one piece and whole in the next is found twice: the larger one stays.
    private static func distinct(_ lines: [TextLine]) -> [PrivateDetail] {
        PrivateFinder.find(in: lines).reduce(into: []) { out, d in
            guard let i = out.firstIndex(where: { $0.kind == d.kind && $0.box.intersects(d.box) }) else { out.append(d); return }
            if d.box.width > out[i].box.width { out[i] = d }
        }
    }

    private static func read(piece: CGImage, size: CGSize, from top: CGFloat, scale: CGFloat, job: ReadJob) -> Reading {
        let bars = VNDetectBarcodesRequest()
        var failed = false
        let lines = OCR.lines(in: piece, with: [bars], job: job, failed: { failed = true }).map { $0.mapped(scale: size, offset: CGPoint(x: 0, y: top)) }
        let square: Set<VNBarcodeSymbology> = [.qr, .microQR, .aztec, .dataMatrix]
        let codes = (bars.results ?? []).compactMap { bar -> ReadCode? in
            guard let text = bar.payloadStringValue, !text.isEmpty else { return nil }
            let b = bar.boundingBox
            return ReadCode(text, CGRect(x: b.minX * size.width, y: (1 - b.maxY) * size.height + top, width: b.width * size.width, height: b.height * size.height), isSquare: square.contains(bar.symbology))
        }
        return Reading(lines: lines, codes: codes, details: PrivateFinder.find(in: lines), failed: failed)
    }
}

/// A reading that can be called off: Vision stops halfway.
final class ReadJob: @unchecked Sendable {
    private let lock = NSLock()
    private var running: [VNRequest] = []
    private var isOff = false

    var isCancelled: Bool { lock.withLock { isOff } }
    /// False when it was called off before it began.
    func begin(_ requests: [VNRequest]) -> Bool { lock.withLock { running = isOff ? [] : requests; return !isOff } }
    func cancel() { lock.withLock { isOff = true; running.forEach { $0.cancel() } } }
}

/// Reads one picture, once, off the main thread, for whoever asks.
@MainActor
final class PictureReader {
    /// Nil until it is read.
    private(set) var result: Reading?
    private var task: Task<Reading, Never>?
    private var job = ReadJob()
    var onRead: (() -> Void)?
    var isStarted: Bool { task != nil }

    func start(_ image: CGImage, scale: CGFloat) {
        guard task == nil else { return }
        let job = ReadJob()
        self.job = job
        let task = Task.detached(priority: .userInitiated) { Reading.read(image, scale: scale, job: job) }
        self.task = task
        Task { [weak self] in
            let read = await task.value
            guard let self, !job.isCancelled else { return }
            result = read
            onRead?()
        }
    }

    /// What it says, when it is there. Failed when nobody started it.
    func value() async -> Reading { await task?.value ?? .nothing }

    /// Nobody waits for it any more.
    func drop() {
        job.cancel()
        onRead = nil
    }

    /// Another picture came in its place.
    func reset() {
        job.cancel()
        task = nil
        result = nil
    }
}
