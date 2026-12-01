import AVFoundation
import CapioCore

/// After Stop: the picture copied as it is, plus the microphone and the computer's sound mixed into one AAC track.
/// Browsers play only the first sound track of a video, so two tracks would lose a voice in the viewer.
enum AudioMerge {
    struct Failure: LocalizedError { let errorDescription: String? }

    static let pcm: [String: Any] = [
        AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 2,
        AVLinearPCMBitDepthKey: 32, AVLinearPCMIsFloatKey: true, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
    ]

    /// Writes `output`: the video of `video` without re-encoding, and every sound file in `sounds` in one track.
    /// The sound files start where the video starts (the recorder gives them the same start time).
    static func merge(video: URL, sounds: [URL], into output: URL) async throws {
        let videoAsset = AVURLAsset(url: video)
        guard let picture = try await videoAsset.loadTracks(withMediaType: .video).first else {
            throw Failure(errorDescription: "The recording has no picture.")
        }
        // The picture sets the length: its last frame can stand longer than one frame (a still screen at the end).
        let pictureEnd = try await picture.load(.timeRange).end
        let mix = AVMutableComposition()
        // A track only holds its asset weakly: the assets must live until the mix is written.
        let soundAssets = sounds.map { AVURLAsset(url: $0) }
        defer { withExtendedLifetime(soundAssets) {} }
        var levels: [AVMutableAudioMixInputParameters] = []
        for asset in soundAssets {
            guard let source = try await asset.loadTracks(withMediaType: .audio).first,
                  let track = mix.addMutableTrack(withMediaType: .audio, preferredTrackID: kCMPersistentTrackID_Invalid) else { continue }
            let range = try await source.load(.timeRange)
            try track.insertTimeRange(range, of: source, at: range.start)
            guard isMicrophone(asset.url) else { continue }
            let gain = microphoneGain(asset, track: source)
            guard gain > 1 else { continue }
            let level = AVMutableAudioMixInputParameters(track: track)
            level.setVolume(gain, at: .zero)
            levels.append(level)
        }
        let soundTracks = mix.tracks(withMediaType: .audio)
        guard !soundTracks.isEmpty else { throw Failure(errorDescription: "The sound files are empty.") }

        try? FileManager.default.removeItem(at: output)
        let writer = try AVAssetWriter(outputURL: output, fileType: .mp4)
        let videoIn = AVAssetWriterInput(mediaType: .video, outputSettings: nil, sourceFormatHint: try await picture.load(.formatDescriptions).first)
        videoIn.transform = try await picture.load(.preferredTransform)
        let audioIn = AVAssetWriterInput(mediaType: .audio, outputSettings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 2, AVEncoderBitRateKey: Quality.mixBitRate,
        ])
        guard writer.canAdd(videoIn), writer.canAdd(audioIn) else { throw Failure(errorDescription: "The video could not be set up for the sound.") }
        writer.add(videoIn)
        writer.add(audioIn)

        let videoReader = try AVAssetReader(asset: videoAsset)
        let videoOut = AVAssetReaderTrackOutput(track: picture, outputSettings: nil)
        videoOut.alwaysCopiesSampleData = false
        videoReader.add(videoOut)
        let soundReader = try AVAssetReader(asset: mix)
        let soundOut = AVAssetReaderAudioMixOutput(audioTracks: soundTracks, audioSettings: pcm)
        soundOut.alwaysCopiesSampleData = false
        if !levels.isEmpty {
            let audioMix = AVMutableAudioMix()
            audioMix.inputParameters = levels
            soundOut.audioMix = audioMix
        }
        soundReader.add(soundOut)
        guard videoReader.startReading(), soundReader.startReading() else {
            throw videoReader.error ?? soundReader.error ?? Failure(errorDescription: "The recording could not be read.")
        }
        guard writer.startWriting() else { throw writer.error ?? Failure(errorDescription: "The video could not be written.") }
        // Readers give times on the movie's own timeline, which starts at zero for picture and sound alike.
        writer.startSession(atSourceTime: .zero)

        let job = CopyJob(writer: writer, pairs: [(videoOut, videoIn), (soundOut, audioIn)])
        await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
            DispatchQueue.global(qos: .userInitiated).async { job.run(); done.resume() }
        }

        guard videoReader.status == .completed, soundReader.status == .completed, writer.status == .writing else {
            let error = writer.error ?? videoReader.error ?? soundReader.error
            writer.cancelWriting()
            try? FileManager.default.removeItem(at: output)
            throw error ?? Failure(errorDescription: "The sound could not be mixed.")
        }
        writer.endSession(atSourceTime: pictureEnd)
        await writer.finishWriting()
        guard writer.status == .completed else {
            try? FileManager.default.removeItem(at: output)
            throw writer.error ?? Failure(errorDescription: "The video with sound could not be finished.")
        }
    }

    /// The recorder names the microphone's file like this (see `ScreenRecorder.start`).
    static let microphoneSuffix = "-mic.m4a"

    static func isMicrophone(_ url: URL) -> Bool { url.lastPathComponent.hasSuffix(microphoneSuffix) }

    /// How much louder the microphone goes into the mix (see `MicLevel`); 1 when it cannot be read.
    /// Reads the whole file once: about a second for half an hour of sound.
    static func microphoneGain(_ asset: AVAsset, track: AVAssetTrack) -> Float {
        var level = MicLevel(samplesPerSecond: 96_000)
        guard let reader = try? AVAssetReader(asset: asset) else { return 1 }
        let out = AVAssetReaderTrackOutput(track: track, outputSettings: pcm)
        out.alwaysCopiesSampleData = false
        reader.add(out)
        guard reader.startReading() else { return 1 }
        var chunk: [Float] = []
        while let sb = out.copyNextSampleBuffer() {
            guard let block = CMSampleBufferGetDataBuffer(sb) else { continue }
            let count = CMBlockBufferGetDataLength(block) / MemoryLayout<Float>.size
            guard count > 0 else { continue }
            if chunk.count < count { chunk = [Float](repeating: 0, count: count) }
            let copied = chunk.withUnsafeMutableBytes {
                CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: count * MemoryLayout<Float>.size, destination: $0.baseAddress!)
            }
            guard copied == kCMBlockBufferNoErr else { continue }
            chunk.withUnsafeBufferPointer { level.add(UnsafeBufferPointer(rebasing: $0[0..<count])) }
        }
        guard reader.status == .completed else {
            log.error("microphone level not read: \(reader.error?.localizedDescription ?? "-")")
            return 1
        }
        log.info("microphone: speech \(level.speech), loud \(level.loud), goes in \(level.gain) times as loud")
        return level.gain
    }

    /// Copies every buffer of each reader output into its writer input, taking turns as the writer is ready for them.
    /// One loop that checks the writer each round, so a failing writer cannot leave a copy waiting forever.
    private final class CopyJob: @unchecked Sendable {
        let writer: AVAssetWriter
        let pairs: [(AVAssetReaderOutput, AVAssetWriterInput)]

        init(writer: AVAssetWriter, pairs: [(AVAssetReaderOutput, AVAssetWriterInput)]) {
            self.writer = writer
            self.pairs = pairs
        }

        func run() {
            var open = Array(repeating: true, count: pairs.count)
            while open.contains(true), writer.status == .writing {
                var moved = false
                for i in pairs.indices where open[i] && pairs[i].1.isReadyForMoreMediaData {
                    guard let next = pairs[i].0.copyNextSampleBuffer() else { pairs[i].1.markAsFinished(); open[i] = false; continue }
                    guard pairs[i].1.append(next) else { return }
                    moved = true
                }
                if !moved { usleep(2_000) }
            }
        }
    }
}
