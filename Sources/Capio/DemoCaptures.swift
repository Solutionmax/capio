import AppKit
import CapioCore

/// A few days of captures cut out of one picture of a screen, for the snapshot run and the scenes. Only ever written to
/// the data folder of such a run (CAPIO_DATA_DIR), never to the user's own captures.
@MainActor
enum DemoCaptures {
    private struct Item {
        let kind: CaptureKind
        let app: (name: String, id: String)?
        /// In points of the screen, top left origin.
        let part: CGRect
        /// Days back, and the time then.
        let day: Int
        let hour: Int
        let minute: Int
        var isPublic = false
        /// Put under itself this many times: a full page.
        var times = 1
    }

    private static let safari = ("Safari", "com.apple.Safari"), messages = ("Messages", "com.apple.MobileSMS"), maps = ("Maps", "com.apple.Maps")
    private static let preview = ("Preview", "com.apple.Preview"), notes = ("Notes", "com.apple.Notes")

    /// The spots fit the stage: the shop window at 72, 78 of 800 × 590 and the chat at 1016, 306 of 352 × 480.
    private static let items: [Item] = [
        Item(kind: .screenshot, app: safari, part: CGRect(x: 72, y: 78, width: 800, height: 590), day: 0, hour: 9, minute: 12, isPublic: true),
        Item(kind: .screencast, app: safari, part: CGRect(x: 98, y: 130, width: 640, height: 360), day: 0, hour: 8, minute: 47),
        Item(kind: .screenshot, app: messages, part: CGRect(x: 1016, y: 306, width: 352, height: 480), day: 0, hour: 8, minute: 31),
        Item(kind: .screenshot, app: preview, part: CGRect(x: 98, y: 480, width: 368, height: 180), day: 1, hour: 17, minute: 20),
        Item(kind: .gif, app: safari, part: CGRect(x: 98, y: 130, width: 480, height: 270), day: 1, hour: 16, minute: 2),
        Item(kind: .screenshot, app: safari, part: CGRect(x: 72, y: 78, width: 800, height: 590), day: 1, hour: 15, minute: 48, times: 4),
        Item(kind: .screenshot, app: nil, part: CGRect(x: 0, y: 0, width: 1440, height: 900), day: 2, hour: 20, minute: 14),
        Item(kind: .screenshot, app: notes, part: CGRect(x: 340, y: 550, width: 260, height: 110), day: 2, hour: 12, minute: 41, isPublic: true),
        Item(kind: .screenshot, app: maps, part: CGRect(x: 400, y: 120, width: 460, height: 340), day: 3, hour: 18, minute: 9),
        Item(kind: .screenshot, app: messages, part: CGRect(x: 1016, y: 500, width: 352, height: 180), day: 9, hour: 10, minute: 12),
    ]

    static func fill(from picture: CGImage, scale: CGFloat) async throws -> Library {
        guard Prefs.dataDir != nil else { throw SnapshotError("demo captures need CAPIO_DATA_DIR") }
        try FileManager.default.createDirectory(at: Prefs.folder, withIntermediateDirectories: true)
        let store = HistoryStore(indexURL: Prefs.historyURL)
        let today = Calendar.current.startOfDay(for: Date())
        for (i, item) in items.enumerated().reversed() {
            guard let day = Calendar.current.date(byAdding: .day, value: -item.day, to: today),
                  let date = Calendar.current.date(bySettingHour: item.hour, minute: item.minute, second: 0, of: day),
                  let part = cut(picture, item, scale) else { throw SnapshotError("demo capture \(i)") }
            try store.add(try await write(part, item, name: "Capio \(i + 1)", date: date, scale: scale))
        }
        return Library()
    }

    private static func write(_ part: CGImage, _ item: Item, name: String, date: Date, scale: CGFloat) async throws -> CaptureRecord {
        let url = Prefs.folder.appendingPathComponent("\(name).\(item.kind.fileExtension)")
        var size = (part.width, part.height), seconds: Double?
        switch item.kind {
        case .screenshot:
            guard let png = Exporter.png(part, scale: scale) else { throw SnapshotError("demo picture") }
            try png.write(to: url)
        case .screencast, .gif:
            let video = item.kind == .gif ? Prefs.folder.appendingPathComponent("temp.mp4") : url
            let made = try await Snapshot.writeTestVideo(to: video, over: part, seconds: 4, isPlain: true)
            size = (made.width, made.height); seconds = made.seconds
            if item.kind == .gif {
                _ = try await GIFMaker.make(from: video, to: url, fps: 5, maxWidth: 480)
                try FileManager.default.removeItem(at: video)
                size = (480, 270)
            }
        }
        let record = CaptureRecord(fileName: url.lastPathComponent, kind: item.kind, createdAt: date, bytes: Snapshot.fileSize(url), pixelWidth: size.0, pixelHeight: size.1,
                                   duration: seconds, ocrText: item.kind == .screenshot ? OCR.text(in: part) : nil, app: item.app?.name, appID: item.app?.id)
        return item.isPublic ? record.uploaded(link: "https://files.example.net/v/k3x9m2p7qa", fileId: "f", shareId: "s", at: Date().addingTimeInterval(-86_400)) : record
    }

    private static func cut(_ picture: CGImage, _ item: Item, _ scale: CGFloat) -> CGImage? {
        let px = item.part.applying(CGAffineTransform(scaleX: scale, y: scale))
        guard let part = picture.cropping(to: px) else { return nil }
        guard item.times > 1 else { return part }
        let h = part.height * item.times
        guard let ctx = CGContext(data: nil, width: part.width, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        for i in 0..<item.times { ctx.draw(part, in: CGRect(x: 0, y: i * part.height, width: part.width, height: part.height)) }
        return ctx.makeImage()
    }
}
