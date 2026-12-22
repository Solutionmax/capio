import AppKit
import AVFoundation
import CapioCore
import CoreImage.CIFilterBuiltins
import SwiftUI
import Vision

/// A camera that is on. Its picture goes to every `CameraView` on it: the bubble and the small round one in the bar.
final class CameraFeed: NSObject, @unchecked Sendable {
    let session = AVCaptureSession()
    /// Start, stop and frames in order, so the camera light cannot stay on after the bubble is gone.
    private let queue = DispatchQueue(label: "net.solutionmax.capio.camera")
    @MainActor private let views = NSHashTable<CameraView>.weakObjects()
    @MainActor private(set) var hasPicture = false
    @MainActor var onFirstPicture: (() -> Void)?
    // Only on `queue`.
    private var sawFrame = false
    private var blurs = Prefs.camBlur
    private let blur = RoomBlur()

    /// Without a camera nothing ever comes.
    init(device: AVCaptureDevice?) {
        super.init()
        guard let device, let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input) else { return }
        session.addInput(input)
        // The picture itself is drawn by preview layers. The frames are for a blurred room, and to see that there are any.
        let output = AVCaptureVideoDataOutput()
        output.alwaysDiscardsLateVideoFrames = true
        output.setSampleBufferDelegate(self, queue: queue)
        if session.canAddOutput(output) { session.addOutput(output) }
        queue.async { [session] in session.startRunning() }
    }

    func stop() { queue.async { [session] in session.stopRunning() } }

    @MainActor func add(_ view: CameraView) { views.add(view) }

    /// Blur or mirror was switched.
    @MainActor func look(blurred: Bool, mirrored: Bool) {
        queue.async { self.blurs = blurred }
        views.allObjects.forEach { $0.look(blurred: blurred, mirrored: mirrored) }
    }
}

extension CameraFeed: AVCaptureVideoDataOutputSampleBufferDelegate {
    func captureOutput(_ output: AVCaptureOutput, didOutput sampleBuffer: CMSampleBuffer, from connection: AVCaptureConnection) {
        if !sawFrame {
            sawFrame = true
            DispatchQueue.main.async { self.hasPicture = true; self.onFirstPicture?() }
        }
        guard blurs, let frame = CMSampleBufferGetImageBuffer(sampleBuffer), let image = blur.apply(to: frame) else { return }
        DispatchQueue.main.async { self.show(image) }
    }

    /// Over the plain picture, in every view of this camera.
    @MainActor func show(_ image: CGImage) {
        hasPicture = true
        views.allObjects.forEach { $0.show(image) }
    }
}

/// The room behind you out of focus, you sharp. One frame at a time, on one queue.
final class RoomBlur {
    private let person = VNGeneratePersonSegmentationRequest()
    private let sequence = VNSequenceRequestHandler()
    private let context = CIContext(options: [.cacheIntermediates: false])
    /// The bubble is small: more pixels than this only cost time.
    static let width: CGFloat = 640

    init() {
        person.qualityLevel = .balanced
        person.outputPixelFormat = kCVPixelFormatType_OneComponent8
    }

    /// Nil when no person could be cut out; the plain picture shows then.
    func apply(to frame: CVPixelBuffer) -> CGImage? {
        guard (try? sequence.perform([person], on: frame)) != nil, let cut = person.results?.first?.pixelBuffer else { return nil }
        let full = CIImage(cvPixelBuffer: frame), k = min(1, Self.width / full.extent.width)
        let picture = full.transformed(by: CGAffineTransform(scaleX: k, y: k))
        let mask = CIImage(cvPixelBuffer: cut)
        let filter = CIFilter.blendWithMask()
        filter.inputImage = picture
        filter.backgroundImage = picture.clampedToExtent().applyingGaussianBlur(sigma: Double(picture.extent.width) / 55).cropped(to: picture.extent)
        filter.maskImage = mask.transformed(by: CGAffineTransform(scaleX: picture.extent.width / mask.extent.width, y: picture.extent.height / mask.extent.height))
        guard let out = filter.outputImage else { return nil }
        return context.createCGImage(out, from: picture.extent)
    }
}

/// The live picture of a feed, filling its bounds: a preview layer, and over it the frames with the room blurred.
final class CameraView: NSView {
    private let preview: AVCaptureVideoPreviewLayer
    private let blurred = CALayer()

    init(feed: CameraFeed) {
        preview = AVCaptureVideoPreviewLayer(session: feed.session)
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.backgroundColor = CGColor(gray: 0, alpha: 1)
        preview.videoGravity = .resizeAspectFill
        blurred.contentsGravity = .resizeAspectFill
        layer?.addSublayer(preview)
        layer?.addSublayer(blurred)
        look(blurred: Prefs.camBlur, mirrored: Prefs.camMirror)
        feed.add(self)
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override func layout() {
        super.layout()
        still { [self] in
            preview.frame = bounds
            blurred.bounds = bounds
            blurred.position = CGPoint(x: bounds.midX, y: bounds.midY)
        }
    }

    func look(blurred on: Bool, mirrored: Bool) {
        still { [self] in
            if !on { blurred.contents = nil }
            blurred.isHidden = !on
            blurred.transform = CATransform3DMakeScale(mirrored ? -1 : 1, 1, 1)
        }
        guard let connection = preview.connection, connection.isVideoMirroringSupported else { return }
        connection.automaticallyAdjustsVideoMirroring = false
        connection.isVideoMirrored = mirrored
    }

    func show(_ image: CGImage) { still { [self] in blurred.contents = image } }

    /// Without the quarter second Core Animation takes for every change by itself.
    private func still(_ change: () -> Void) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        change()
        CATransaction.commit()
    }
}

struct CameraPicture: NSViewRepresentable {
    let feed: CameraFeed
    func makeNSView(context: Context) -> CameraView { CameraView(feed: feed) }
    func updateNSView(_ v: CameraView, context: Context) {}
}
