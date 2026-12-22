import AppKit
import AVFoundation
import CapioCore
import ImageIO
import Vision

/// Small pictures of captures, made off the main thread, a few at a time, and only for what is looked at.
enum Thumbnails {
    private static let cache: NSCache<NSString, NSImage> = {
        let c = NSCache<NSString, NSImage>()
        c.totalCostLimit = 160 << 20
        return c
    }()
    /// Reading a 5K picture takes a moment; more than three at once only makes the first one later.
    private static let queue: OperationQueue = {
        let q = OperationQueue()
        q.maxConcurrentOperationCount = 3
        q.qualityOfService = .userInitiated
        return q
    }()
    private static let standard: CGFloat = 480
    private static let longest: CGFloat = 8_000

    /// A file changed (trimmed): the next look makes a new one. Of all of them, that is quick enough and rare.
    static func forget(_ url: URL) { cache.removeAllObjects() }

    /// For a notice: 480 pixels at most.
    static func load(_ url: URL, kind: CaptureKind) async -> NSImage? { await load(url, kind: kind, longSide: standard) }

    /// For a card in the overview: sharp at `width` × `height` points, whatever part of the picture shows.
    static func card(_ r: CaptureRecord, url: URL, width: CGFloat, height: CGFloat) async -> NSImage? {
        await load(url, kind: r.kind, longSide: cardSide(r, width: width, height: height))
    }

    /// The same picture when it is there already, so a card that comes back does not blink.
    static func ready(_ r: CaptureRecord, url: URL, width: CGFloat, height: CGFloat) -> NSImage? {
        cache.object(forKey: key(url, cardSide(r, width: width, height: height)))
    }

    private static func cardSide(_ r: CaptureRecord, width: CGFloat, height: CGFloat) -> CGFloat {
        let w = CGFloat(max(r.pixelWidth, 1)), h = CGFloat(max(r.pixelHeight, 1))
        return min((max(w, h) * min(max(width * 2 / w, height * 2 / h), 1)).rounded(.up), longest)
    }

    private static func key(_ url: URL, _ side: CGFloat) -> NSString { "\(Int(side)) \(url.path)" as NSString }

    private static func load(_ url: URL, kind: CaptureKind, longSide: CGFloat) async -> NSImage? {
        let key = key(url, longSide)
        if let hit = cache.object(forKey: key) { return hit }
        let image = kind == .screencast ? await frame(of: url, longSide: longSide) : await picture(url, longSide: longSide)
        guard let image else { return nil }
        cache.setObject(image, forKey: key, cost: Int(image.size.width * image.size.height) * 4)
        return image
    }

    private static func frame(of url: URL, longSide: CGFloat) async -> NSImage? {
        let gen = AVAssetImageGenerator(asset: AVURLAsset(url: url))
        gen.appliesPreferredTrackTransform = true
        gen.maximumSize = CGSize(width: longSide, height: longSide)
        guard let cg = try? await gen.image(at: .zero).image else { return nil }
        return NSImage(cgImage: cg, size: .zero)
    }

    /// Made new every time. Skipped when what asked for it is out of sight again before its turn comes.
    static func picture(_ url: URL, longSide: CGFloat) async -> NSImage? {
        let work = BlockOperation()
        return await withTaskCancellationHandler {
            await withCheckedContinuation { done in
                let result = Box<NSImage>()
                work.addExecutionBlock {
                    guard !work.isCancelled, let src = CGImageSourceCreateWithURL(url as CFURL, nil),
                          let cg = CGImageSourceCreateThumbnailAtIndex(src, 0, [
                              kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: longSide,
                              kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceShouldCacheImmediately: true,
                          ] as CFDictionary) else { return }
                    result.value = NSImage(cgImage: cg, size: .zero)
                }
                work.completionBlock = { done.resume(returning: result.value) }
                queue.addOperation(work)
            }
        } onCancel: { work.cancel() }
    }

    /// Written by the operation before its completion block reads it.
    private final class Box<T>: @unchecked Sendable { var value: T? }
}

/// Where the words of a picture are, for the marks the search puts over them. Looked up only for the cards in sight.
actor WordFinder {
    static let shared = WordFinder()

    struct Word: Equatable, Sendable {
        let text: String
        /// Part of the picture that was read, 0 to 1, top left origin.
        let box: CGRect
    }

    private var known: [String: [Word]] = [:]

    /// The words in the top part of the picture that has the shape `width` × `height`: more does not show on a card.
    func words(in url: URL, width: CGFloat, height: CGFloat) -> [Word] {
        let key = "\(Int(width)) \(url.path)"
        if let hit = known[key] { return hit }
        guard !Task.isCancelled, let src = CGImageSourceCreateWithURL(url as CFURL, nil), let full = CGImageSourceCreateImageAtIndex(src, 0, nil) else { return [] }
        let shown = min(CGFloat(full.width) * height / width, CGFloat(full.height)).rounded(.up)
        guard let image = full.cropping(to: CGRect(x: 0, y: 0, width: CGFloat(full.width), height: shown)) else { return [] }
        let words = Self.read(image)
        known[key] = words
        return words
    }

    private static func read(_ image: CGImage) -> [Word] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.automaticallyDetectsLanguage = true
        do { try VNImageRequestHandler(cgImage: image).perform([request]) } catch {
            log.error("looking for words failed: \(error.localizedDescription)")
            return []
        }
        return (request.results ?? []).compactMap { $0.topCandidates(1).first }.flatMap { line in
            line.string.split(whereSeparator: \.isWhitespace).compactMap { part -> Word? in
                guard let b = try? line.boundingBox(for: part.startIndex..<part.endIndex)?.boundingBox else { return nil }
                return Word(text: String(part), box: CGRect(x: b.minX, y: 1 - b.maxY, width: b.width, height: b.height))
            }
        }
    }
}
