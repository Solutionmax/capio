import AVFoundation
import CapioCore

/// Writes a recording with its zoom. Through a reader and a writer: `AVAssetExportSession` makes 30 frames a second of a 4K video that
/// has 60. The picture is written like the recording was; the sound is copied as it is.
enum ZoomExport {
    /// `range` nil keeps all of it.
    static func write(_ url: URL, range: TrimRange?, zoom: VideoZoom, to out: URL) async throws {
        let asset = AVURLAsset(url: url), composition = try await zoom.composition(for: asset), rate = zoom.rate
        let tracks = try await asset.loadTracks(withMediaType: .video), sound = try await asset.loadTracks(withMediaType: .audio).first
        let span = try await span(range, in: asset, rate: rate)

        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = span
        let frames = AVAssetReaderVideoCompositionOutput(videoTracks: tracks, videoSettings: nil)
        frames.videoComposition = composition
        frames.alwaysCopiesSampleData = false
        reader.add(frames)

        let writer = try AVAssetWriter(outputURL: out, fileType: .mp4)
        writer.shouldOptimizeForNetworkUse = true
        let size = composition.renderSize
        var settings = ScreenRecorder.videoSettings(width: Int(size.width), height: Int(size.height), rate: rate)
        if let primaries = composition.colorPrimaries, let transfer = composition.colorTransferFunction, let matrix = composition.colorYCbCrMatrix {
            settings[AVVideoColorPropertiesKey] = [AVVideoColorPrimariesKey: primaries, AVVideoTransferFunctionKey: transfer, AVVideoYCbCrMatrixKey: matrix]
        }
        let picture = AVAssetWriterInput(mediaType: .video, outputSettings: settings)
        picture.expectsMediaDataInRealTime = false
        writer.add(picture)
        var pairs: [Pair] = [Pair(output: frames, input: picture)]
        if let sound, let format = try await sound.load(.formatDescriptions).first {
            let packets = AVAssetReaderTrackOutput(track: sound, outputSettings: nil), copy = AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: format)
            copy.expectsMediaDataInRealTime = false
            reader.add(packets)
            writer.add(copy)
            pairs.append(Pair(output: packets, input: copy))
        }
        guard reader.startReading() else { throw reader.error ?? VideoTrimmer.Failure("The recording could not be read.") }
        guard writer.startWriting() else { throw writer.error ?? VideoTrimmer.Failure("The video could not be written.") }
        writer.startSession(atSourceTime: span.start)
        await withTaskGroup(of: Void.self) { group in
            for pair in pairs { group.addTask { await pair.run(into: writer) } }
        }
        guard reader.status == .completed, writer.status == .writing else {
            reader.cancelReading()
            let error = writer.error ?? reader.error
            writer.cancelWriting()
            throw error ?? VideoTrimmer.Failure("The recording could not be read to the end.")
        }
        writer.endSession(atSourceTime: span.end)
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? VideoTrimmer.Failure("The video could not be finished.") }
    }

    /// Starts on a frame of the zoom: else the first one is there for a shorter time than the others.
    private static func span(_ range: TrimRange?, in asset: AVAsset, rate: Int) async throws -> CMTimeRange {
        let whole = try await asset.load(.duration)
        guard let range else { return CMTimeRange(start: .zero, duration: whole) }
        let start = CMTime(value: CMTimeValue((range.start * Double(rate)).rounded()), timescale: CMTimeScale(rate))
        return CMTimeRange(start: start, end: min(start + CMTime(seconds: range.length, preferredTimescale: 600), whole))
    }

    /// One track, from the reader to the writer. Each of them only ever on its own queue.
    private struct Pair: @unchecked Sendable {
        let output: AVAssetReaderOutput
        let input: AVAssetWriterInput

        func run(into writer: AVAssetWriter) async {
            let queue = DispatchQueue(label: "net.solutionmax.capio.zoom")
            await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
                var isDone = false
                // A writer that failed (the disk is full) asks for nothing any more.
                let watch = DispatchSource.makeTimerSource(queue: queue)
                let end = {
                    guard !isDone else { return }
                    isDone = true
                    watch.cancel()
                    done.resume()
                }
                watch.schedule(deadline: .now() + 1, repeating: 1)
                watch.setEventHandler { if writer.status != .writing { end() } }
                watch.resume()
                input.requestMediaDataWhenReady(on: queue) {
                    while !isDone, input.isReadyForMoreMediaData {
                        if let sample = output.copyNextSampleBuffer(), input.append(sample) { continue }
                        input.markAsFinished()
                        end()
                    }
                }
            }
        }
    }
}
