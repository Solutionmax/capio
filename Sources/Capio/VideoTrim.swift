import AVFoundation
import CapioCore

/// Cuts a screencast without encoding it again: the frames and the sound are copied as they are,
/// so an hour of video is done in seconds and loses nothing. Only a zoom needs new frames.
enum VideoTrimmer {
    struct Result: Sendable {
        let bytes: Int64
        let duration: Double
    }

    struct Failure: LocalizedError {
        let errorDescription: String?
        init(_ what: String) { errorDescription = what }
    }

    /// Cuts `url` to `range` and puts the result in its place. The cut goes to a scratch folder on the same disk
    /// first and is checked (plays, has a picture, has a length); only then does it replace the file.
    /// On any error the original stays exactly as it was.
    /// `range` nil keeps all of it, for a zoom.
    static func trim(_ url: URL, to range: TrimRange?, zoom: VideoZoom? = nil) async throws -> Result {
        let fm = FileManager.default
        let scratch = try fm.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: url, create: true)
        defer { try? fm.removeItem(at: scratch) }
        let cut = scratch.appendingPathComponent(url.lastPathComponent)
        if let zoom { try await ZoomExport.write(url, range: range, zoom: zoom, to: cut) } else if let range { try await export(url, range: range, to: cut) }
        let result = try await check(cut)
        if let range, abs(result.duration - range.length) > 0.5 {
            log.info("trim asked \(range.length) s, got \(result.duration) s")
        }
        _ = try fm.replaceItemAt(url, withItemAt: cut)
        return result
    }

    /// Passthrough export of the time range, written as MP4 with the index at the front (starts faster online).
    static func export(_ url: URL, range: TrimRange, to out: URL) async throws {
        let asset = AVURLAsset(url: url)
        guard let session = AVAssetExportSession(asset: asset, presetName: AVAssetExportPresetPassthrough) else {
            throw Failure("This video cannot be trimmed.")
        }
        session.timeRange = CMTimeRange(start: CMTime(seconds: range.start, preferredTimescale: 600),
                                        end: CMTime(seconds: range.end, preferredTimescale: 600))
        session.shouldOptimizeForNetworkUse = true
        try await session.export(to: out, as: .mp4)
    }

    /// The cut must open, play and show a picture before it may replace anything.
    static func check(_ url: URL) async throws -> Result {
        let asset = AVURLAsset(url: url)
        let (duration, playable) = try await asset.load(.duration, .isPlayable)
        let video = try await asset.loadTracks(withMediaType: .video)
        let bytes = Int64(try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0)
        guard playable, !video.isEmpty, duration.seconds > 0, bytes > 0 else {
            throw Failure("The trimmed video did not come out right.")
        }
        return Result(bytes: bytes, duration: duration.seconds)
    }
}
