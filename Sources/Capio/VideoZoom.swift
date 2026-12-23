import AVFoundation
import CapioCore
import CoreImage
import CoreImage.CIFilterBuiltins

/// A recording that goes closer to where you clicked. The strip plays it with the same composition the file is made with, so what
/// you see is what you get. The webcam, the rings and the keys are in the picture of the recording, and come along.
@MainActor
final class VideoZoom {
    let path: ZoomPath
    /// Frames a second. The recording has only frames where something changed on the screen; a movement needs all of them.
    let rate: Int
    /// The switch in the strip.
    var isOn: Bool

    init(path: ZoomPath, rate: Int, isOn: Bool) {
        self.path = path
        self.rate = rate
        self.isOn = isOn
    }

    /// What a Mac can zoom in time while it plays, in pixels. A 4K screen at 60 frames a second is more, and then it stutters.
    nonisolated private static let playable: CGFloat = 2560 * 1600

    /// `isPlaying`: to look at in the strip, not for the file. A very large recording is a little smaller then.
    func composition(for asset: AVAsset, isPlaying: Bool = false) async throws -> AVVideoComposition {
        try await Self.composition(for: asset, path: path, rate: rate, most: isPlaying ? Self.playable : .infinity)
    }

    nonisolated private static func composition(for asset: AVAsset, path: ZoomPath, rate: Int, most: CGFloat) async throws -> AVVideoComposition {
        // No colours are converted: the numbers that come in go out, and the file says the same about them as the recording did.
        let context = CIContext(options: [.workingColorSpace: NSNull(), .cacheIntermediates: false])
        let made = try await AVMutableVideoComposition.videoComposition(with: asset, applyingCIFiltersWithHandler: { request in
            let view = path.view(at: request.compositionTime.seconds)
            request.finish(with: show(view, of: request.sourceImage, size: request.renderSize), context: context)
        })
        // Every frame of the movement, also where the recording has none because nothing changed on the screen.
        made.sourceTrackIDForFrameTiming = kCMPersistentTrackID_Invalid
        made.frameDuration = CMTime(value: 1, timescale: CMTimeScale(rate))
        let full = made.renderSize, smaller = (most / (full.width * full.height)).squareRoot()
        if smaller < 1 { made.renderSize = CGSize(width: (full.width * smaller / 2).rounded() * 2, height: (full.height * smaller / 2).rounded() * 2) }
        if let track = try await asset.loadTracks(withMediaType: .video).first, let format = try await track.load(.formatDescriptions).first {
            let tag = { (key: CFString) in CMFormatDescriptionGetExtension(format, extensionKey: key) as? String }
            // All three or none, says AVFoundation.
            if let primaries = tag(kCMFormatDescriptionExtension_ColorPrimaries), let transfer = tag(kCMFormatDescriptionExtension_TransferFunction),
               let matrix = tag(kCMFormatDescriptionExtension_YCbCrMatrix) {
                (made.colorPrimaries, made.colorTransferFunction, made.colorYCbCrMatrix) = (primaries, transfer, matrix)
            }
        }
        return made
    }

    /// The part `view` of a picture (0 to 1, top left origin) as large as `size`.
    nonisolated static func show(_ view: CGRect, of picture: CIImage, size: CGSize) -> CIImage {
        let all = picture.extent
        guard view != ZoomPath.whole || all.size != size else { return picture }
        let x = size.width / (view.width * all.width), y = size.height / (view.height * all.height)
        let filter = CIFilter.lanczosScaleTransform()
        filter.inputImage = picture.clampedToExtent() // the edge goes on outside, so there is no dark line along it
        filter.scale = Float(y)
        filter.aspectRatio = Float(x / y)
        // Core Image counts from the bottom.
        let move = CGAffineTransform(translationX: -(all.minX + view.minX * all.width) * x, y: -(all.minY + (1 - view.maxY) * all.height) * y)
        return (filter.outputImage ?? picture).transformed(by: move).cropped(to: CGRect(origin: .zero, size: size))
    }
}
