import AppKit
import CapioCore
import ImageIO
import UniformTypeIdentifiers
import Vision

enum Exporter {
    /// Crops the frozen picture to the selection and burns the drawings and the covers in, at full pixel size.
    static func render(_ image: CGImage, selection s: CGRect, scale: CGFloat, annotations: [Annotation], covers: [PrivateDetail] = [], style: CoverChoice = Prefs.covers) -> CGImage? {
        let px = SelectionMath.pixelRect(s, scale: scale)
        guard px.width >= 1, px.height >= 1, let base = image.cropping(to: px) else { return nil }
        guard let ctx = CGContext(data: nil, width: base.width, height: base.height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: image.colorSpace ?? CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        let size = CGSize(width: base.width, height: base.height)
        ctx.draw(base, in: CGRect(origin: .zero, size: size))
        guard !annotations.isEmpty || !covers.isEmpty else { return ctx.makeImage() }
        ctx.translateBy(x: 0, y: size.height)
        ctx.scaleBy(x: 1, y: -1)
        ctx.scaleBy(x: size.width / s.width, y: size.height / s.height)
        ctx.translateBy(x: -s.minX, y: -s.minY)
        ctx.clip(to: s)
        AnnotationRenderer.draw(annotations, over: { Covers.draw(covers, style: style, in: $0) }, in: ctx)
        return ctx.makeImage()
    }

    /// The picture with everything private covered, for one that is saved at once, and whether it could be read. Slow: not on the main thread.
    static func covered(_ image: CGImage, scale: CGFloat) -> (image: CGImage, isRead: Bool)? {
        let read = Reading.read(image, scale: scale)
        guard !read.details.isEmpty else { return (image, !read.failed) }
        return render(image, selection: CGRect(x: 0, y: 0, width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale), scale: scale, annotations: [], covers: read.details).map { ($0, !read.failed) }
    }

    /// PNG with the Retina density set, so previews show it at its real size.
    static func png(_ image: CGImage, scale: CGFloat) -> Data? {
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil) else { return nil }
        let dpi = 72 * scale
        CGImageDestinationAddImage(dest, image, [kCGImagePropertyDPIWidth: dpi, kCGImagePropertyDPIHeight: dpi] as CFDictionary)
        return CGImageDestinationFinalize(dest) ? data as Data : nil
    }

    /// PNG or JPEG, as chosen in Settings.
    static func data(_ image: CGImage, scale: CGFloat, format: ImageFormat) -> Data? {
        guard let quality = format.jpegQuality else { return png(image, scale: scale) }
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
        let dpi = 72 * scale
        CGImageDestinationAddImage(dest, image, [kCGImagePropertyDPIWidth: dpi, kCGImagePropertyDPIHeight: dpi,
                                                 kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
        return CGImageDestinationFinalize(dest) ? data as Data : nil
    }

    /// One pixel a point: a Retina capture scaled down by its display scale. Other captures stay as they are.
    static func sized(_ image: CGImage, scale: CGFloat, size: ImageSize) -> (image: CGImage, scale: CGFloat) {
        guard size == .normal, scale > 1 else { return (image, scale) }
        let small = GIFMaker.scaleDown(image, maxWidth: Int((CGFloat(image.width) / scale).rounded()))
        // Scaling can fail; the full picture then keeps its own scale.
        return small.width < image.width ? (small, 1) : (image, scale)
    }

    /// The scale a saved picture was written with (its density over 72), so a Normal one is not shown at half size.
    static func scale(of source: CGImageSource) -> CGFloat? {
        let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        guard let dpi = (props?[kCGImagePropertyDPIWidth] as? NSNumber)?.doubleValue, dpi >= 72 else { return nil }
        return CGFloat(dpi / 72)
    }

    static func nsImage(_ image: CGImage, scale: CGFloat) -> NSImage {
        NSImage(cgImage: image, size: NSSize(width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale))
    }
}

extension Exporter {
    /// A small one for the card, see through where the picture is.
    static func small(_ image: CGImage, width: Int) -> CGImage {
        guard image.width > width else { return image }
        let h = max(1, Int((Double(image.height) * Double(width) / Double(image.width)).rounded()))
        guard let ctx = CGContext(data: nil, width: width, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return image }
        ctx.interpolationQuality = .high
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: width, height: h))
        return ctx.makeImage() ?? image
    }
}

enum OCR {
    /// Scenes: as if macOS can not read any picture.
    nonisolated(unsafe) static var isDemoFailing = false

    /// The lines of text with a box for every word: 0 to 1, top left origin. Slow (about a second for a whole screen): not on the main thread.
    /// `others` look at the same picture along the way; `job` can call it off.
    static func lines(in image: CGImage, with others: [VNRequest] = [], job: ReadJob = ReadJob(), failed: () -> Void = {}) -> [TextLine] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.automaticallyDetectsLanguage = true
        request.usesLanguageCorrection = false // an address or a key is not a word to put right
        guard !isDemoFailing, job.begin([request] + others) else { failed(); return [] }
        do { try VNImageRequestHandler(cgImage: image).perform([request] + others) } catch {
            if !job.isCancelled { log.error("reading the words failed: \(error.localizedDescription)") }
            failed()
            return []
        }
        return (request.results ?? []).compactMap { $0.topCandidates(1).first }.compactMap { line in
            let words = line.string.split(whereSeparator: \.isWhitespace).compactMap { part -> TextWord? in
                guard let b = try? line.boundingBox(for: part.startIndex..<part.endIndex)?.boundingBox else { return nil }
                return TextWord(String(part), CGRect(x: b.minX, y: 1 - b.maxY, width: b.width, height: b.height))
            }
            return words.isEmpty ? nil : TextLine(words)
        }
    }

    static func text(in image: CGImage) -> String {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = true
        request.automaticallyDetectsLanguage = true
        do { try VNImageRequestHandler(cgImage: image).perform([request]) } catch {
            log.error("text recognition failed: \(error.localizedDescription)")
            return ""
        }
        return (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
    }
}

/// Captures on disk, the history index, and the trip to Amfora.
@MainActor
final class Library: ObservableObject {
    @Published private(set) var records: [CaptureRecord]
    private let store: HistoryStore

    init() {
        store = HistoryStore(indexURL: Prefs.historyURL)
        records = store.records
        if let aside = store.setAside { log.error("history was unreadable, moved to \(aside.path)") }
        stampLegacyLinks()
    }

    /// Links made before 0.5 get their week from now, instead of all being taken down at the first start.
    private func stampLegacyLinks() {
        let now = Date()
        let old = store.records.filter { $0.link != nil && $0.uploadedAt == nil }
        guard !old.isEmpty else { return }
        commit { for r in old { try store.replace(r.stampingLegacyLink(now)) } }
    }

    /// Screenshots on their way to the folder, and captures whose link goes offline before they go.
    private var saves = 0, deletes = 0
    var isSaving: Bool { saves > 0 || !work.trimming.isEmpty }
    var isDeleting: Bool { deletes > 0 }
    /// Not the moment for a restart.
    var isBusy: Bool { isSaving || isDeleting || !work.uploading.isEmpty }

    func url(for r: CaptureRecord) -> URL { Prefs.folder.appendingPathComponent(r.fileName) }
    func exists(_ r: CaptureRecord) -> Bool { FileManager.default.fileExists(atPath: url(for: r).path) }

    /// `app`: what it is a picture of; without one that is what was under the place it was taken. `card`: show it at the top
    /// right. `then` gets the record with a small picture, before the card comes. `isRead` false: what is private in it had to be
    /// covered and could not be found, so it goes into the folder and nowhere else. `turn`: from when it was taken.
    func saveScreenshot(_ image: CGImage, scale: CGFloat, app: SourceApp? = nil, card: Bool = true, isRead: Bool = true, turn: CopyTurn? = nil, then: ((CaptureRecord, NSImage) -> Void)? = nil) {
        let app = app ?? Flight.source ?? ScreenGrabber.app(under: nil)
        let folder = Prefs.folder
        let format = Prefs.imageFormat
        let size = Prefs.imageSize
        let now = Date()
        saves += 1
        Task {
            defer { saves -= 1 }
            // Encoding a 5K picture takes a moment: off the main thread, so the screen does not stall.
            let result: Result<(Data, String, CGImage, CGFloat, CGImage), Error> = await Task.detached(priority: .userInitiated) {
                Result {
                    let out = Exporter.sized(image, scale: scale, size: size)
                    guard let data = Exporter.data(out.image, scale: out.scale, format: format) else {
                        throw ScreenRecorder.Failure(errorDescription: "The picture could not be made.")
                    }
                    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                    let name = CaptureNaming.fileName(kind: .screenshot, ext: format.fileExtension, date: now) {
                        FileManager.default.fileExists(atPath: folder.appendingPathComponent($0).path)
                    }
                    try data.write(to: folder.appendingPathComponent(name), options: .atomic)
                    return (data, name, out.image, out.scale, Exporter.small(out.image, width: 600)) // the card is 300 points wide
                }
            }.value
            switch result {
            case .success(let (data, name, out, outScale, small)):
                saved(data: data, format: format, name: name, image: out, scale: outScale, full: image, small: Exporter.nsImage(small, scale: 1), app: app, date: now, card: card, isRead: isRead, turn: turn, then: then)
            case .failure(let error):
                log.error("could not save the screenshot: \(error.localizedDescription)")
                // Not lost: it can be pasted, also from the clipboard history.
                let data = isRead ? Exporter.data(image, scale: scale, format: .png) : nil
                if let data { Clipboard.copyImage(data: data, format: .png, image: Exporter.nsImage(image, scale: scale)) }
                Toast.shared.showError("Could not save the screenshot", detail: "\(error.localizedDescription) \(data == nil ? "" : "It is on the clipboard, so you can paste it. ")Check the folder in Settings.")
            }
        }
    }

    /// `full` is the capture before any scaling down: text is read from that, more pixels read better.
    private func saved(data: Data, format: ImageFormat, name: String, image: CGImage, scale: CGFloat, full: CGImage, small: NSImage, app: SourceApp?, date now: Date, card: Bool, isRead: Bool, turn: CopyTurn?, then: ((CaptureRecord, NSImage) -> Void)?) {
        let record = CaptureRecord(fileName: name, kind: .screenshot, createdAt: now, bytes: Int64(data.count),
                                   pixelWidth: image.width, pixelHeight: image.height, app: app?.name, appID: app?.id)
        commit { try store.add(record) }
        if isRead { Clipboard.copyImage(data: data, format: format, image: Exporter.nsImage(image, scale: scale), turn: turn) }
        if Prefs.screenshotSound { Sounds.shutter() }
        then?(record, small)
        if !isRead {
            Toast.shared.showError("Private details are not covered", detail: "Capio could not read this picture. It is in your folder, not on the clipboard and without a link. Look before you share it.")
        } else if card { afterSave(record, thumbnail: small) } else { Flight.cancel() }
        recognizeText(record, image: full)
    }

    /// A finished screencast or GIF: into the folder, file on the clipboard (pastes as an attachment), then the link.
    /// False when the folder refused it: it is then somewhere safe, and the user knows where.
    @discardableResult
    func saveRecording(from temp: URL, kind: CaptureKind, duration: Double, pixelSize: (Int, Int), app: SourceApp? = nil) -> Bool {
        let app = app ?? ScreenGrabber.app(under: nil)
        let folder = Prefs.folder
        let now = Date()
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let name = CaptureNaming.fileName(kind: kind, date: now) {
                FileManager.default.fileExists(atPath: folder.appendingPathComponent($0).path)
            }
            let dest = folder.appendingPathComponent(name)
            try FileManager.default.moveItem(at: temp, to: dest)
            let bytes = (try? dest.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init) ?? 0
            let record = CaptureRecord(fileName: name, kind: kind, createdAt: now, bytes: bytes,
                                       pixelWidth: pixelSize.0, pixelHeight: pixelSize.1, duration: duration, app: app?.name, appID: app?.id)
            commit { try store.add(record) }
            Clipboard.copyFile(dest)
            finish(record)
            return true
        } catch {
            rescue(temp, title: "Could not save the recording", why: error)
            return false
        }
    }

    /// Out of the temporary folder, which macOS empties, to a place on the same disk, and shown in Finder.
    func rescue(_ file: URL, title: String, why: Error) {
        log.error("\(title): \(why.localizedDescription)")
        let folder = Prefs.historyURL.deletingLastPathComponent().appendingPathComponent("Rescued", isDirectory: true)
        let name = CaptureNaming.fileName(kind: file.pathExtension == "gif" ? .gif : .screencast, date: Date()) {
            FileManager.default.fileExists(atPath: folder.appendingPathComponent($0).path)
        }
        var place = folder.appendingPathComponent(name)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try FileManager.default.moveItem(at: file, to: place)
        } catch { place = file }
        Toast.shared.showError(title, detail: "\(why.localizedDescription) It is in the folder that opens now.")
        if Prefs.dataDir == nil { NSWorkspace.shared.activateFileViewerSelecting([place]) }
    }

    /// The card (or the upload) for a saved screencast or GIF, with its thumbnail.
    func finish(_ record: CaptureRecord) {
        Task {
            let thumb = await Thumbnails.load(url(for: record), kind: record.kind)
            afterSave(record, thumbnail: thumb)
        }
    }

    /// A new capture stays on this Mac, unless "Always create an external link" is on.
    /// One that has a link already keeps it: a second upload would leave the first share online with nothing to end it.
    private func afterSave(_ record: CaptureRecord, thumbnail: NSImage?) {
        if Prefs.uploadEnabled, record.link == nil { upload(record, thumbnail: thumbnail); return }
        Toast.shared.showSaved(title: "\(Self.title(record.kind)) saved", detail: CaptureNaming.savedDetail(record),
                               thumbnail: thumbnail, record: record)
    }

    static func title(_ kind: CaptureKind) -> String { kind.title }

    // MARK: trimming

    /// Captures whose link is being made or whose file is being trimmed. Published, so the overview can turn
    /// Create External Link off while a trim runs.
    @Published private(set) var work = CaptureWork()

    func isTrimming(_ id: UUID) -> Bool { work.isTrimming(id) }

    /// Starts a trim, or says no while the link for this capture is still being made.
    func beginTrim(_ id: UUID) -> Bool { work.beginTrim(id) }

    func endTrim(_ id: UUID) { work.endTrim(id) }

    /// The trimmed video's new size and length in the history; nil when it left the history meanwhile.
    func applyTrim(_ record: CaptureRecord, bytes: Int64, duration: Double) -> CaptureRecord? {
        guard let latest = store.record(id: record.id) else { return nil }
        let next = latest.trimmed(bytes: bytes, duration: duration)
        commit { try store.replace(next) }
        return next
    }

    /// The notice after trimming an older video from the overview. Never uploads: it is not a new capture.
    /// A video with a link hears that the link still shows the old video, with Delete Link right there.
    func showTrimmed(_ record: CaptureRecord) {
        Task {
            let thumb = await Thumbnails.load(url(for: record), kind: record.kind)
            let notice = TrimMath.notice(record)
            if notice.offersDeleteLink {
                Toast.shared.showTrimmedWithLink(title: notice.title, detail: notice.detail, thumbnail: thumb, record: record)
            } else {
                Toast.shared.showSaved(title: notice.title, detail: notice.detail, thumbnail: thumb, record: record)
            }
        }
    }

    /// Makes the external link: upload to Amfora, link on the clipboard. The share ends after a week.
    /// Not while the file is being trimmed: the old video would go up and the link would then sit on the new one.
    func upload(_ record: CaptureRecord, thumbnail: NSImage?) {
        guard !work.isUploading(record.id) else { return }
        guard !work.isTrimming(record.id) else {
            Toast.shared.showInfo("Still trimming", detail: "Create the link once the trimmed video is saved.")
            return
        }
        guard let cfg = Prefs.amfora else {
            Toast.shared.showSaved(title: "\(Self.title(record.kind)) saved",
                                   detail: "\(CaptureNaming.savedDetail(record)). Add your Amfora key in Settings to get a link.",
                                   thumbnail: thumbnail, record: record)
            return
        }
        guard work.beginUpload(record.id) else { return }
        Toast.shared.showUploading(kind: record.kind, thumbnail: thumbnail, record: record)
        let file = url(for: record)
        Task {
            defer { work.endUpload(record.id) }
            let client = AmforaClient(cfg: cfg)
            do {
                let id = record.id
                let up = try await client.upload(file: file, kind: record.kind, viewerLinks: Prefs.viewerLinks) { p in
                    Task { @MainActor in Toast.shared.progress(p, record: id) }
                }
                guard let latest = store.record(id: record.id) else {
                    // Gone from the history while uploading: take the new link down again.
                    try? await client.deleteUpload(fileId: up.fileId, shareId: up.shareId)
                    return
                }
                commit { try store.replace(latest.uploaded(link: up.link, fileId: up.fileId, shareId: up.shareId)) }
                // A newer capture owns the clipboard now; the link stays in the history.
                guard Toast.shared.isShowing(record.id) else { return }
                Clipboard.copyText(up.link)
                Toast.shared.showLink(up.link, record: record)
            } catch {
                log.error("upload failed: \(error.localizedDescription)")
                Toast.shared.showError("Upload failed", detail: "\(error.localizedDescription) The file is still on this Mac.", about: record.id)
            }
        }
    }

    /// The Amfora that holds this link, or nil with the reason shown.
    private func server(for record: CaptureRecord) -> AmforaConfig? {
        guard let cfg = Prefs.amfora else {
            Toast.shared.showError("No Amfora key", detail: "Add your key in Settings first; the link would stay online.")
            return nil
        }
        guard record.linkIsOn(cfg.base) else {
            Toast.shared.showError("Link on another server", detail: "This link was made on another Amfora address than the one in Settings.")
            return nil
        }
        return cfg
    }

    func deleteUpload(_ record: CaptureRecord) {
        guard let current = store.record(id: record.id), current.link != nil, let cfg = server(for: current) else { return }
        deletes += 1
        Task {
            defer { deletes -= 1 }
            do {
                try await AmforaClient(cfg: cfg).deleteUpload(fileId: current.amforaFileId, shareId: current.amforaShareId)
                if let latest = store.record(id: current.id), latest.amforaShareId == current.amforaShareId {
                    commit { try store.replace(latest.withoutUpload()) }
                }
                Toast.shared.showInfo("Link deleted", detail: "The link no longer works. The capture is still on this Mac.")
            } catch {
                Toast.shared.showError("Could not delete the link", detail: error.localizedDescription)
            }
        }
    }

    /// The file to the Trash and out of the history. A link goes first, so nothing is left behind in Amfora.
    func delete(_ record: CaptureRecord) {
        guard !work.isUploading(record.id) else {
            Toast.shared.showInfo("Still making the link", detail: "Delete it again once the link is ready.")
            return
        }
        guard !work.isTrimming(record.id) else {
            Toast.shared.showInfo("Still trimming", detail: "Delete it again once the trimmed video is saved.")
            return
        }
        // The caller may hold an old copy (the toast does): only the history knows whether there is a link now.
        guard let current = store.record(id: record.id) else { return }
        guard current.link != nil else { deleteLocally(current); return }
        guard let cfg = server(for: current) else { return }
        deletes += 1
        Task {
            defer { deletes -= 1 }
            do {
                try await AmforaClient(cfg: cfg).deleteUpload(fileId: current.amforaFileId, shareId: current.amforaShareId)
                guard let latest = store.record(id: current.id) else { return }
                // The link is dead now, even if the Trash refuses the file.
                commit { try store.replace(latest.withoutUpload()) }
                deleteLocally(latest)
            } catch {
                Toast.shared.showError("Could not delete the link", detail: "\(error.localizedDescription) The capture is still here.")
            }
        }
    }

    private var expiring = false

    /// Links live a week: then the share and the file leave Amfora; the capture stays on this Mac.
    /// Quiet; what fails is tried again on the next round. Links on another server are left alone.
    func removeExpiredLinks(now: Date = Date()) {
        let due = HistoryStore.expiredLinks(store.records, now: now).filter { !work.isUploading($0.id) }
        guard !expiring, !due.isEmpty, let cfg = Prefs.amfora else { return }
        expiring = true
        Task {
            defer { expiring = false }
            let client = AmforaClient(cfg: cfg)
            for r in due where r.linkIsOn(cfg.base) {
                do {
                    try await client.deleteUpload(fileId: r.amforaFileId, shareId: r.amforaShareId)
                    // A link made again in the meantime is a new one; leave it.
                    guard let latest = store.record(id: r.id), latest.amforaShareId == r.amforaShareId else { continue }
                    commit { try store.replace(latest.withoutUpload()) }
                } catch {
                    log.error("expired link not removed yet: \(error.localizedDescription)")
                }
            }
        }
    }

    /// Moves the file to the Trash and forgets it.
    private func deleteLocally(_ record: CaptureRecord) {
        do {
            if exists(record) { try FileManager.default.trashItem(at: url(for: record), resultingItemURL: nil) }
            commit { try store.remove(id: record.id) }
            Again.forget(record.id)
        } catch {
            Toast.shared.showError("Could not move it to the Trash", detail: error.localizedDescription)
        }
    }

    private func recognizeText(_ record: CaptureRecord, image: CGImage) {
        Task.detached(priority: .utility) {
            let text = OCR.text(in: image)
            guard !text.isEmpty else { return }
            await MainActor.run {
                guard let latest = self.store.record(id: record.id) else { return }
                self.commit { try self.store.replace(latest.with(ocrText: text)) }
            }
        }
    }

    private func commit(_ change: () throws -> Void) {
        do { try change() } catch {
            log.error("history write failed: \(error.localizedDescription)")
            Toast.shared.showError("Could not update the history", detail: error.localizedDescription)
        }
        records = store.records
    }
}
