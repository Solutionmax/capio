import CapioCore
import CoreGraphics
import CryptoKit
import Foundation
import ImageIO

// Assert based self test (XCTest needs full Xcode). `swift run capio-selftest`; exits 1 on the first failure.
var checks = 0
func check(_ ok: @autoclosure () -> Bool, _ what: String, line: Int = #line) {
    checks += 1
    if !ok() { print("FAIL line \(line): \(what)"); exit(1) }
}

// MARK: geometry
let screen = CGRect(x: 0, y: 0, width: 1000, height: 600)
check(SelectionMath.rect(from: CGPoint(x: 300, y: 200), to: CGPoint(x: 100, y: 50), in: screen) == CGRect(x: 100, y: 50, width: 200, height: 150), "drag up-left normalises")
check(SelectionMath.rect(from: CGPoint(x: 900, y: 500), to: CGPoint(x: 1200, y: 900), in: screen) == CGRect(x: 900, y: 500, width: 100, height: 100), "drag clamps to screen")
let sel = CGRect(x: 100, y: 100, width: 200, height: 100)
check(SelectionMath.handle(at: CGPoint(x: 103, y: 98), on: sel) == .topLeft, "corner grip found")
check(SelectionMath.handle(at: CGPoint(x: 200, y: 200), on: sel) == .bottom, "edge grip found")
check(SelectionMath.handle(at: CGPoint(x: 200, y: 150), on: sel) == nil, "inside is no grip")
check(SelectionMath.resize(sel, handle: .right, to: CGPoint(x: 350, y: 999), in: screen) == CGRect(x: 100, y: 100, width: 250, height: 100), "right grip moves only the right edge")
check(SelectionMath.resize(sel, handle: .left, to: CGPoint(x: 400, y: 0), in: screen) == CGRect(x: 300, y: 100, width: 100, height: 100), "dragging past the other edge flips")
check(SelectionMath.move(sel, by: CGVector(dx: 2000, dy: -500), in: screen) == CGRect(x: 800, y: 0, width: 200, height: 100), "move stays on screen")
check(SelectionMath.pixelRect(CGRect(x: 10.3, y: 5.6, width: 100.4, height: 50.2), scale: 2) == CGRect(x: 21, y: 11, width: 200, height: 101), "pixel rect rounds edges, not sizes")
check(!Palette.indigo.isPale && !Palette.red.isPale && !Palette.green.isPale && Palette.yellow.isPale, "a mark has white around it, only under a pale colour it is dark")

// MARK: toast under the menu bar
let macBook = CGRect(x: 0, y: 0, width: 1512, height: 982)
let toastSize = CGSize(width: 408, height: 150)
let barStays = ToastPlacement.frame(size: toastSize, screen: macBook, visible: CGRect(x: 0, y: 0, width: 1512, height: 958), safeTop: 0, menuBar: 24)
check(barStays.maxY - ToastPlacement.cardInset == 982 - 24 - 12, "toast card starts 12 points under a menu bar that stays")
check(barStays.maxX == 1512 - 2, "toast keeps to the right edge")
let barHides = ToastPlacement.frame(size: toastSize, screen: macBook, visible: macBook, safeTop: 0, menuBar: 0)
check(barHides.maxY - ToastPlacement.cardInset == 982 - 24 - 12, "a menu bar that hides itself still counts")
let notch = ToastPlacement.frame(size: toastSize, screen: macBook, visible: macBook, safeTop: 38, menuBar: 24)
check(notch.maxY - ToastPlacement.cardInset == 982 - 38 - 12, "the notch counts as menu bar")
let other = CGRect(x: 1512, y: 200, width: 1920, height: 1080)
let onOther = ToastPlacement.frame(size: toastSize, screen: other, visible: CGRect(x: 1512, y: 200, width: 1920, height: 1055), safeTop: 0, menuBar: 24)
check(onOther.maxY - ToastPlacement.cardInset == 1280 - 25 - 12 && onOther.maxX == 3430, "a second screen uses its own top and right edge")


// MARK: annotations
check(Tool.forKey("O") == .obfuscate && Tool.forKey("b") == .obfuscate && Tool.forKey("x") == nil, "letter shortcuts, blur also under the letter it had before 1.0")
check(!Annotation(tool: .arrow, color: Palette.indigo, points: [.zero, CGPoint(x: 3, y: 3)]).isMeaningful, "a click is no arrow")
check(Annotation(tool: .arrow, color: Palette.indigo, points: [.zero, CGPoint(x: 30, y: 0)]).isMeaningful, "a drag is an arrow")
check(!Annotation(tool: .text, color: Palette.indigo, points: [.zero], text: "  ").isMeaningful, "blank text is dropped")
let arrow = AnnotationRenderer.arrowPath(from: CGPoint(x: 10, y: 10), to: CGPoint(x: 110, y: 10))
check(abs(arrow.boundingBox.maxX - 110) < 0.01 && arrow.boundingBox.minX == 10, "arrow tip ends at the target")
check(abs(arrow.boundingBox.height - 2 * 22 * sin(0.56)) < 0.01, "the head grows with the length, up to a point")
check(abs(AnnotationRenderer.arrowPath(from: .zero, to: CGPoint(x: 900, y: 0)).boundingBox.height - 2 * 24 * sin(0.56)) < 0.01, "a long arrow has no huge head")

func pixel(_ ctx: CGContext, _ x: Int, _ yFromTop: Int) -> (UInt8, UInt8, UInt8, UInt8) {
    let p = ctx.data!.assumingMemoryBound(to: UInt8.self)
    let i = yFromTop * ctx.bytesPerRow + x * 4
    return (p[i], p[i + 1], p[i + 2], p[i + 3])
}
let ctx = CGContext(data: nil, width: 200, height: 100, bitsPerComponent: 8, bytesPerRow: 0,
                    space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
ctx.setFillColor(CGColor(gray: 1, alpha: 1))
ctx.fill(CGRect(x: 0, y: 0, width: 200, height: 100))
ctx.translateBy(x: 0, y: 100)
ctx.scaleBy(x: 1, y: -1)
AnnotationRenderer.draw([
    Annotation(tool: .rectangle, color: Palette.red, points: [CGPoint(x: 10, y: 10), CGPoint(x: 60, y: 40)]),
    Annotation(tool: .highlight, color: Palette.yellow, points: [CGPoint(x: 120, y: 60), CGPoint(x: 190, y: 90)]),
    Annotation(tool: .number, color: Palette.indigo, points: [CGPoint(x: 150, y: 25)], number: 1),
], in: ctx)
let edge = pixel(ctx, 10, 25)
check(edge.0 > 200 && edge.1 < 90, "rectangle edge is red at the top left origin (got \(edge))")
check(pixel(ctx, 35, 25) == (255, 255, 255, 255), "rectangle is not filled")
let hl = pixel(ctx, 150, 75)
check(hl.0 > 230 && hl.2 < 200, "highlight tints yellow (got \(hl))")
let ring = pixel(ctx, 150, 10)
check(ring.0 > 200 && ring.1 > 200, "number has a white ring (got \(ring))")
let dot = pixel(ctx, 142, 25)
check(dot.2 > 200 && dot.0 < 140, "number disc is indigo (got \(dot))")
let digitWhite = (-5...5).contains { dx in (-5...5).contains { dy in let q = pixel(ctx, 150 + dx, 25 + dy); return q.0 > 230 && q.1 > 230 && q.2 > 230 } }
check(digitWhite, "number shows a white digit inside the disc")
check(AnnotationRenderer.textBounds("This amount is wrong", at: CGPoint(x: 5, y: 5)).width > 150, "text has a measurable width")
let textTag = AnnotationRenderer.tagRect("New price", at: CGPoint(x: 50, y: 40))
check(textTag.contains(AnnotationRenderer.textBounds("New price", at: CGPoint(x: 50, y: 40))) && textTag.minX == 39 && textTag.height == 32, "text sits in the middle of its tag")

// MARK: history
let dir = FileManager.default.temporaryDirectory.appendingPathComponent("capio-selftest-\(UUID().uuidString)")
let index = dir.appendingPathComponent("history.json")
let t0 = Date(timeIntervalSince1970: 1_795_000_000)
let older = CaptureRecord(fileName: "Capio a.png", kind: .screenshot, createdAt: t0, bytes: 1000, pixelWidth: 10, pixelHeight: 10, ocrText: "Invoice Nordhaven")
let newer = CaptureRecord(fileName: "Capio b.mp4", kind: .screencast, createdAt: t0.addingTimeInterval(60), bytes: 5000, pixelWidth: 10, pixelHeight: 10, duration: 48)
do {
    let store = HistoryStore(indexURL: index)
    check(store.records.isEmpty, "fresh index is empty")
    try store.add(older)
    try store.add(newer)
    check(store.records.map(\.id) == [newer.id, older.id], "newest first")
    try store.replace(older.uploaded(link: "https://x/e/1", fileId: "1", shareId: "s", at: t0))
    let reread = HistoryStore(indexURL: index)
    check(reread.records.count == 2 && reread.record(id: older.id)?.link == "https://x/e/1", "survives a reload")
    check(reread.record(id: older.id)?.uploadedAt == t0, "the upload time survives a reload")
    check(HistoryStore.filter(reread.records, kind: nil, query: "nordhAVEN").map(\.id) == [older.id], "query searches recognised text")
    check(HistoryStore.filter(reread.records, kind: .screencast, query: "").map(\.id) == [newer.id], "kind filter")
    check(reread.record(id: older.id)?.withoutUpload().link == nil, "forgetting an upload clears the link")
    try reread.remove(id: newer.id)
    check(HistoryStore(indexURL: index).records.map(\.id) == [older.id], "remove persists")
    try Data("{not json".utf8).write(to: index)
    let broken = HistoryStore(indexURL: index)
    check(broken.records.isEmpty && broken.setAside != nil && FileManager.default.fileExists(atPath: broken.setAside!.path), "unreadable index is set aside, not overwritten")
} catch {
    check(false, "history threw \(error)")
}
try? FileManager.default.removeItem(at: dir)

// MARK: links live seven days
let week = CaptureRecord.linkLifetime
check(week == 7 * 86_400, "links live seven days")
let shared = older.uploaded(link: "https://x/v/a", fileId: "f", shareId: "s", at: t0)
check(!shared.linkExpired(now: t0.addingTimeInterval(week - 60)), "a link still works just before the seventh day ends")
check(shared.linkExpired(now: t0.addingTimeInterval(week)), "after seven days the link is due")
check(!older.linkExpired(now: t0.addingTimeInterval(30 * 86_400)), "a capture without a link never expires")
let legacy = CaptureRecord(fileName: "Capio c.gif", kind: .gif, createdAt: t0, bytes: 1, pixelWidth: 1, pixelHeight: 1,
                           link: "https://x/e/2", amforaFileId: "f2", amforaShareId: "s2")
check(legacy.uploadedAt == nil && legacy.linkExpired(now: t0.addingTimeInterval(week + 1)), "a link from before 0.5 counts from the capture date")
check(HistoryStore.expiredLinks([shared, newer, legacy], now: t0.addingTimeInterval(week + 1)).map(\.id) == [older.id, legacy.id], "only due links are picked")
check(shared.withoutUpload().uploadedAt == nil, "removing the link clears the upload time")
check(HistoryStore.filter([shared, newer, legacy], kind: nil, query: "", publicOnly: true).map(\.id) == [shared.id, legacy.id], "the public filter keeps only captures with a link")
check(shared.linkTimeLeft(now: t0.addingTimeInterval(60)) == "7 days left" && shared.linkTimeLeft(now: t0.addingTimeInterval(86_400 + 60)) == "6 days left", "a link counts its days down, rounded up")
check(shared.linkTimeLeft(now: t0.addingTimeInterval(week - 86_400)) == "1 day left" && shared.linkTimeLeft(now: t0.addingTimeInterval(week - 3 * 3_600)) == "3 hours left"
    && shared.linkTimeLeft(now: t0.addingTimeInterval(week - 60)) == "1 hour left", "the last day counts in hours")
check(shared.linkTimeLeft(now: t0.addingTimeInterval(week + 1)) == "Ends soon" && newer.linkTimeLeft(now: t0) == nil, "a due link ends soon, a local capture has no time left")
let stamped = legacy.stampingLegacyLink(t0.addingTimeInterval(30 * 86_400))
check(stamped.uploadedAt == t0.addingTimeInterval(30 * 86_400) && !stamped.linkExpired(now: t0.addingTimeInterval(31 * 86_400)), "a 0.4 link gets its own week once 0.5 starts")
check(shared.stampingLegacyLink(t0.addingTimeInterval(99)).uploadedAt == t0 && older.stampingLegacyLink(t0).uploadedAt == nil, "stamping leaves new links and local captures alone")
check(shared.linkIsOn(URL(string: "https://x")!) && !shared.linkIsOn(URL(string: "https://other.example")!) && !older.linkIsOn(URL(string: "https://x")!), "a link belongs to the server it was made on")
check(AmforaAPI.shareEnd(from: t0) == t0.addingTimeInterval(week), "a new share ends after seven days")
do {
    let legacyDir = FileManager.default.temporaryDirectory.appendingPathComponent("capio-legacy-\(UUID().uuidString)")
    let legacyIndex = legacyDir.appendingPathComponent("history.json")
    try FileManager.default.createDirectory(at: legacyDir, withIntermediateDirectories: true)
    let json = #"{"version":1,"records":[{"id":"6F9619FF-8B86-D011-B42D-00C04FC964FF","fileName":"Capio d.png","kind":"screenshot","createdAt":"2026-11-20T10:00:00Z","bytes":10,"pixelWidth":2,"pixelHeight":2,"link":"https://x/e/3","amforaFileId":"f3","amforaShareId":"s3"}]}"#
    try Data(json.utf8).write(to: legacyIndex)
    let loaded = HistoryStore(indexURL: legacyIndex)
    check(loaded.records.count == 1 && loaded.setAside == nil && loaded.records[0].uploadedAt == nil, "a 0.4 history still loads")
    try? FileManager.default.removeItem(at: legacyDir)
} catch {
    check(false, "legacy history threw \(error)")
}

let name = CaptureNaming.fileName(kind: .screenshot, date: t0, isTaken: { _ in false })
check(name.hasPrefix("Capio ") && name.hasSuffix(".png") && name.contains(" at "), "file name shape: \(name)")
let taken: Set<String> = [name, name.replacingOccurrences(of: ".png", with: " (2).png")]
check(CaptureNaming.fileName(kind: .screenshot, date: t0, isTaken: taken.contains).hasSuffix(" (3).png"), "taken names get a number")
check(CaptureNaming.fileName(kind: .screenshot, ext: ImageFormat.jpegHigh.fileExtension, date: t0, isTaken: { _ in false }).hasSuffix(".jpg"), "a JPEG screenshot is named .jpg")

// MARK: quality
check(Quality.videoPixels(width: 3024, height: 1964, size: .original) == (3024, 1964), "Original keeps the area")
check(Quality.videoPixels(width: 3024, height: 1964, size: .p1080) == (1662, 1080), "1080p scales down to 1080 high, even width")
check(Quality.videoPixels(width: 3024, height: 1964, size: .p720) == (1108, 720), "720p scales down to 720 high")
check(Quality.videoPixels(width: 1048, height: 548, size: .p720) == (1048, 548), "a small area is never enlarged")
check(Quality.videoPixels(width: 1049, height: 549, size: .p1080) == (1048, 548), "odd sides become even")
check(Quality.videoPixels(width: 20, height: 1000, size: .p720) == (16, 720), "a tall narrow area keeps a width the encoder takes")
check(Quality.videoRate(width: 3840, height: 2160, wanted: 60) == 60, "4K records at 60")
check(Quality.videoRate(width: 5120, height: 2880, wanted: 60) == 30 && Quality.videoRate(width: 5120, height: 2880, wanted: 30) == 30, "5K is too large for 60 and records at 30")
check(Quality.videoHint(size: .original, fps: 60, screen: (5120, 2880)).contains("records at 30"), "the hint says when 60 is not possible")
check(!Quality.videoHint(size: .p1080, fps: 60, screen: (5120, 2880)).contains("records at"), "1080p at 60 fits on any screen")
check(Quality.videoBitRate(width: 1048, height: 548, fps: 30) == 2_000_000, "bit rate has a floor of 2 Mbps")
check(Quality.videoBitRate(width: 3024, height: 1964, fps: 30) == 17_817_408, "three bits a pixel a second")
check(Quality.videoBitRate(width: 3024, height: 1964, fps: 60) == 26_726_112, "60 frames get half as much again")
let mbs = VideoSize.allCases.map { size -> Int in
    let px = Quality.videoPixels(width: 3024, height: 1964, size: size)
    return Quality.megabytesPerMinute(bitRate: Quality.videoBitRate(width: px.width, height: px.height, fps: 30))
}
check(mbs == [134, 40, 18], "megabytes a minute for a full MacBook screen: \(mbs)")
check(Quality.videoHint(size: .p1080, fps: 30, screen: (3024, 1964)).contains("about 40 MB"), "video hint names the megabytes")
check(Quality.gifFactor(width: 800, rate: 15) == 1 && Quality.gifFactor(width: 1200, rate: 20) == 3, "GIF size next to the default")
check(Quality.gifHint(width: 800, rate: 15).hasPrefix("Fine"), "default GIF needs no warning")
check(Quality.gifHint(width: 1200, rate: 20) == "Larger file: about 3 times the size of 800 at 15.", "wide and fast GIF warns: \(Quality.gifHint(width: 1200, rate: 20))")
check(Quality.gifHint(width: 480, rate: 10) == "Smaller file: about 24% of the size of 800 at 15.", "small GIF: \(Quality.gifHint(width: 480, rate: 10))")
check(Quality.defaultGIFWidth == Quality.gifOriginal && Quality.choice(0, from: Quality.gifWidths, fallback: 800) == Quality.gifOriginal
      && Quality.choice(800, from: Quality.gifWidths, fallback: 0) == 800, "GIF width: never chosen means Original, a chosen 800 stays")
check(Quality.gifMaxWidth(choice: Quality.gifOriginal, areaPoints: 596.4) == 596 && Quality.gifMaxWidth(choice: 480, areaPoints: 596) == 480
      && Quality.gifMaxWidth(choice: Quality.gifOriginal, areaPoints: 0) == 1
      && Quality.gifMaxWidth(choice: Quality.gifOriginal, areaPoints: 1512) == 1200, "Original GIF is as wide as the area in points up to 1200, a chosen width stays")
check(Quality.gifHint(width: Quality.gifOriginal, rate: 15).hasPrefix("As large as the area"), "Original GIF says what it is")
do {
    // 48 kHz stereo: a soft voice (a 440 Hz tone at 0.03) between silence, then the same with one bang in it.
    func tone(_ amplitude: Float, seconds: Double) -> [Float] {
        (0..<Int(seconds * 48_000)).flatMap { i -> [Float] in
            let v = amplitude * Float(sin(2 * Double.pi * 440 * Double(i) / 48_000))
            return [v, v]
        }
    }
    var soft = MicLevel(samplesPerSecond: 96_000)
    soft.add(tone(0, seconds: 1)); soft.add(tone(0.03, seconds: 2)); soft.add(tone(0, seconds: 1))
    check(abs(soft.speech - 0.0212) < 0.001 && abs(soft.gain - 4.71) < 0.1, "soft microphone: silence does not count, speech goes to the target (\(soft.speech), \(soft.gain))")
    var bang = MicLevel(samplesPerSecond: 96_000)
    bang.add(tone(0.03, seconds: 30)); bang.add([0.95, 0.95]); bang.add(tone(0.03, seconds: 1))
    check(abs(bang.gain - 4.71) < 0.1, "one bang in half a minute does not keep the voice soft (\(bang.gain))")
    var loud = MicLevel(samplesPerSecond: 96_000)
    loud.add(tone(0.5, seconds: 2))
    var whisper = MicLevel(samplesPerSecond: 96_000)
    whisper.add(tone(0.005, seconds: 2))
    var room = MicLevel(samplesPerSecond: 96_000)
    room.add(tone(0.001, seconds: 2))
    check(loud.gain == 1 && whisper.gain == MicLevel.maxGain && room.gain == 1, "a loud voice is left alone, a whisper gets the most, room noise nothing")
    check(MicLevel.gain(speech: 0.05, loud: 0.6) < 1.5 && MicLevel.gain(speech: 0.05, loud: 0.6) >= 1, "loud moments hold the gain back: \(MicLevel.gain(speech: 0.05, loud: 0.6))")
}
check(Quality.choice(12, from: Quality.gifRates, fallback: Quality.defaultGIFRate) == 15 && Quality.choice(20, from: Quality.gifRates, fallback: 15) == 20, "a stale stored number falls back")
check(ImageFormat.png.jpegQuality == nil && ImageFormat.jpegHigh.jpegQuality! > ImageFormat.jpegMedium.jpegQuality!, "JPEG High is better than Medium")
check(Quality.imageHint(format: .png, size: .normal).contains("quarter"), "Normal size says what it costs")
check(Quality.mime(fileExtension: "JPG") == "image/jpeg" && Quality.mime(fileExtension: "png") == "image/png" && Quality.mime(fileExtension: "mp4") == "video/mp4", "content type follows the file")
check(CaptureNaming.duration(48) == "0:48" && CaptureNaming.duration(3723) == "1:02:03", "durations")
var utc = Calendar(identifier: .gregorian)
utc.timeZone = TimeZone(identifier: "UTC")!
let noon = Date(timeIntervalSince1970: 1_795_262_400) // Sat 21 Nov 2026 12:00 UTC
check(CaptureNaming.when(noon.addingTimeInterval(-4_680), now: noon, calendar: utc) == "Today 10:42", "tile date: today")
check(CaptureNaming.when(noon.addingTimeInterval(-86_400 + 15_600), now: noon, calendar: utc) == "Yesterday 16:20", "tile date: yesterday")
check(CaptureNaming.when(noon.addingTimeInterval(-2 * 86_400), now: noon, calendar: utc) == "Thu 19 Nov", "tile date: this year")
check(CaptureNaming.when(noon.addingTimeInterval(-400 * 86_400), now: noon, calendar: utc) == "17 Oct 2025", "tile date: another year")

// MARK: amfora
check(AmforaConfig(address: "files.example.net", key: "amf_x")?.base.absoluteString == "https://files.example.net", "bare host gets https")
check(AmforaConfig(address: "https://files.example.net/some/page?q=1", key: "amf_x")?.base.absoluteString == "https://files.example.net", "path and query dropped")
check(AmforaConfig(address: "http://files.example.net", key: "amf_x") == nil, "plain http refused on the internet")
check(AmforaConfig(address: "http://192.168.1.20:5487", key: "amf_x") != nil, "plain http fine on the LAN")
check(AmforaConfig(address: "http://172.20.0.5", key: "amf_x") != nil, "172.16/12 is LAN")
check(AmforaConfig(address: "http://10.evil.com", key: "amf_x") == nil, "a name that starts like a LAN address is not LAN")
check(AmforaConfig(address: "http://192.168.example.org", key: "amf_x") == nil, "192.168.<name> is not LAN")
check(AmforaConfig(address: "http://172.32.0.1", key: "amf_x") == nil, "172.32 is not private")
check(AmforaConfig(address: "files.example.net", key: " ") == nil, "empty key refused")
check(AmforaConfig(address: "files.example.net", key: "amf_a\nX-Evil: 1") == nil, "key with a line break refused")
let cfg = AmforaConfig(address: "files.example.net", key: "amf_secret")!
let pre = AmforaAPI.presign(cfg, stem: "abc123", ext: "png", size: 2048)
check(pre.httpMethod == "GET" && pre.url?.absoluteString == "https://files.example.net/api/v1/files/presigned-url?filename=abc123&extension=png&size=2048", "presign request: \(pre.url!)")
check(pre.value(forHTTPHeaderField: "Authorization") == "Bearer amf_secret", "key sent as bearer")
let reg = AmforaAPI.register(cfg, name: "Capio a.png", ext: "png", size: 12, objectName: "u/1-x.png")
let regBody = try! JSONSerialization.jsonObject(with: reg.httpBody!) as! [String: Any]
check(reg.httpMethod == "POST" && regBody["objectName"] as? String == "u/1-x.png" && regBody["size"] as? Int == 12, "register body")
let sh = AmforaAPI.share(cfg, fileId: "f1", name: "n", expiration: nil)
let shBody = try! JSONSerialization.jsonObject(with: sh.httpBody!) as! [String: Any]
check(shBody["files"] as? [String] == ["f1"] && shBody["expiration"] == nil, "share body without end date")
check(AmforaAPI.alias(cfg, shareId: "s1", alias: "ab").url?.path == "/api/v1/shares/s1/alias", "alias path")
check(AmforaAPI.deleteFile(cfg, id: "f1").httpMethod == "DELETE" && AmforaAPI.deleteFile(cfg, id: "f1").httpBody == nil, "delete has no body")
check(AmforaAPI.link(cfg, kind: .screenshot, fileId: "f1", alias: "al") == "https://files.example.net/e/f1", "picture links inline")
check(AmforaAPI.link(cfg, kind: .screenshot, fileId: "f1", alias: "al", viewer: true) == "https://files.example.net/v/al"
    && AmforaAPI.link(cfg, kind: .screencast, fileId: "f1", alias: "al", viewer: true) == "https://files.example.net/v/al", "with the viewer every capture links to /v/")
check(AmforaAPI.link(cfg, kind: .screencast, fileId: "f1", alias: "al") == "https://files.example.net/s/al", "video links to the share page")
let tok = AmforaAPI.token(10)
check(tok.count == 10 && tok.allSatisfy { $0.isLetter || $0.isNumber }, "alias token is alphanumeric")
check(AmforaAPI.message(from: Data(#"{"error":"Alias already in use"}"#.utf8)) == "Alias already in use", "error text read")


// MARK: shortcuts
let ctrlCmd = Shortcut.control | Shortcut.command
let two = Shortcut(keyCode: 19, modifiers: ctrlCmd, label: "2")
check(two.display == "⌃⌘2" && Shortcut(keyCode: 1, modifiers: Shortcut.option | Shortcut.shift, label: "S").display == "⌥⇧S", "shortcut reads as macOS writes it")
check(two.isValid && !Shortcut(keyCode: 1, modifiers: Shortcut.shift, label: "S").isValid && !Shortcut(keyCode: 1, modifiers: 0, label: "S").isValid, "a shortcut needs ⌘, ⌃ or ⌥")
check(Shortcut(stored: two.stored) == two && Shortcut(stored: "43,256,,") == Shortcut(keyCode: 43, modifiers: Shortcut.command, label: ","), "shortcut survives preferences, comma key too")
check(Shortcut(stored: "x,1,2") == nil && Shortcut(stored: "19,0,2") == nil && Shortcut(stored: "999,256,2") == nil && Shortcut(stored: "") == nil, "unreadable shortcut is refused")
check(Shortcut.label(keyCode: 49, characters: " ") == "Space" && Shortcut.label(keyCode: 96, characters: "\u{F708}") == "F5" && Shortcut.label(keyCode: 1, characters: "s") == "S", "key labels")
check(Shortcut.label(keyCode: 117, characters: "\u{F728}") == "⌦" && Shortcut.label(keyCode: 116, characters: "\u{F72C}") == "Page Up", "keys without a character have a name")
check(Shortcut.label(keyCode: 200, characters: "\u{F72C}") == "" && !Shortcut(keyCode: 200, modifiers: ctrlCmd, label: "").isValid, "a key without a name is no shortcut")
check(Shortcut.carbon(cocoaFlags: (1 << 20) | (1 << 18)) == ctrlCmd && Shortcut.carbon(cocoaFlags: (1 << 16) | (1 << 19)) == Shortcut.option, "Cocoa flags to Carbon, caps lock ignored")
check(Set(ShortcutAction.allCases.map(\.id)).count == ShortcutAction.allCases.count && Set(ShortcutAction.allCases.map { $0.standard.keyCode }).count == ShortcutAction.allCases.count, "every action has standard keys of its own")
check(ShortcutAction.captures.map(\.id) == [1, 2, 3, 9, 7, 8, 10, 4, 5] && !ShortcutAction.captures.contains(.clipboard) && ShortcutAction.clipboard.standard.display == "⇧⌘V",
      "the capture actions keep their numbers; the clipboard list is ⇧⌘V and not in the menu")
let std = ShortcutSet.standard
check(ShortcutSet(stored: [:]) == std && ShortcutSet(stored: std.stored) == std && std[.area] == two, "no preferences means the standard keys")
check(std.owner(of: two, besides: .quick) == .area && std.owner(of: two, besides: .area) == nil, "double shortcut is found, not against itself")
let custom = std.setting(Shortcut(keyCode: 1, modifiers: Shortcut.option | Shortcut.shift, label: "S"), for: .area).setting(nil, for: .gif)
check(ShortcutSet(stored: custom.stored) == custom && custom[.gif] == nil && custom[.area]?.display == "⌥⇧S" && std[.gif] != nil, "changed and removed shortcuts survive, the original set is untouched")
check(ShortcutSet(stored: ["area": "garbage"])[.area] == two, "garbage falls back to the standard keys")
let clash = ShortcutSet(stored: ["window": ShortcutAction.area.standard.stored])
check(clash[.window] == two && clash[.area] == nil && clash[.quick] == ShortcutAction.quick.standard, "a standard key that is taken is not given twice")
check(SelectionMath.viewPoint(mouse: CGPoint(x: 1500, y: 100), screenFrame: CGRect(x: 1440, y: -200, width: 1000, height: 600)) == CGPoint(x: 60, y: 300), "mouse to view point on a second display")
let wins = [CGRect(x: 100, y: 100, width: 300, height: 200), CGRect(x: 0, y: 50, width: 900, height: 700)]
check(SelectionMath.pick(windows: wins, at: CGPoint(x: 150, y: 150), in: screen) == wins[0], "click takes the front window")
check(SelectionMath.pick(windows: wins, at: CGPoint(x: 50, y: 400), in: screen) == CGRect(x: 0, y: 50, width: 900, height: 550), "window is cut to the screen")
check(SelectionMath.pick(windows: wins, at: CGPoint(x: 950, y: 10), in: screen) == screen, "no window means the whole screen")

// MARK: updates
check(Updater.isNewer("0.7.1", than: "0.7.0") && !Updater.isNewer("0.7.0", than: "0.7.0") && !Updater.isNewer("0.6.9", than: "0.7.0"), "update: only a higher version counts")
check(Updater.isNewer("0.10.0", than: "0.9.9"), "update: versions compare as numbers")
check(Updater.isNewer("0.7.0", than: "0.7.0-beta.2") && Updater.isNewer("0.7.0-beta.2", than: "0.7.0-beta.1") && !Updater.isNewer("0.7.0-beta.9", than: "0.7.0"), "update: a release beats its betas")
check(Updater.allowed(URL(string: "https://github.com/x")!) && Updater.allowed(URL(string: "http://192.168.1.5/f")!), "update: https anywhere, http at home")
check(!Updater.allowed(URL(string: "http://example.org/f")!) && !Updater.allowed(URL(string: "http://192.168.example.org/f")!) && !Updater.allowed(URL(fileURLWithPath: "/tmp/f")), "update: no plain http outside, no files")
let feedText = #"{"version":"0.7.1","notes":["One","Two"],"url":"https://github.com/Solutionmax/capio/releases/download/v0.7.1/Capio-0.7.1.zip","signature":"c2ln","size":2100000}"#
let feedInfo = Updater.parse(Data(feedText.utf8))
check(feedInfo?.version == "0.7.1" && feedInfo?.notes == ["One", "Two"] && feedInfo?.size == 2_100_000 && feedInfo?.archive.lastPathComponent == "Capio-0.7.1.zip", "update: feed read")
check(Updater.parse(Data(feedText.replacingOccurrences(of: "https://github.com", with: "http://evil.example").utf8)) == nil, "update: feed with a plain http download refused")
check(Updater.parse(Data(feedText.replacingOccurrences(of: "\"signature\"", with: "\"sig\"").utf8)) == nil, "update: feed without a signature refused")
check(Updater.parse(Data("<html>not found</html>".utf8)) == nil && Updater.parse(Data(count: 300_000)) == nil, "update: a page or a huge answer is no feed")
let releaseKey = Curve25519.Signing.PrivateKey(), otherKey = Curve25519.Signing.PrivateKey()
let archive = Data("the zip".utf8)
let goodSignature = try! releaseKey.signature(for: archive).base64EncodedString()
check(Updater.verify(archive, signature: goodSignature + "\n", key: releaseKey.publicKey), "update: archive signed with the release key passes")
check(!Updater.verify(archive + Data([0]), signature: goodSignature, key: releaseKey.publicKey), "update: a changed archive fails")
check(!Updater.verify(archive, signature: goodSignature, key: otherKey.publicKey), "update: another key fails")
check(!Updater.verify(archive, signature: "bm9wZQ==", key: releaseKey.publicKey) && !Updater.verify(archive, signature: "", key: releaseKey.publicKey), "update: something that is no signature fails")
let keyText = releaseKey.publicKey.rawRepresentation.base64EncodedString()
let nextPlist: [String: Any] = ["CFBundleIdentifier": "net.solutionmax.capio", "CFBundleShortVersionString": "0.7.1",
                                "CapioUpdateFeed": "https://example.org/capio-update.json", "CapioUpdatePublicKey": keyText]
func accepted(_ change: (inout [String: Any]) -> Void = { _ in }, current: String = "0.7.0") -> String? {
    var plist = nextPlist
    change(&plist)
    return Updater.accepts(plist as NSDictionary, bundleIdentifier: "net.solutionmax.capio", newerThan: current, key: releaseKey.publicKey)
}
check(accepted() == "0.7.1", "update: Capio's own newer app accepted")
check(accepted(current: "0.7.1") == nil && accepted(current: "0.8.0") == nil, "update: same or older version refused")
check(accepted { $0["CFBundleIdentifier"] = "com.example.other" } == nil, "update: another app refused")
check(accepted { $0["CapioUpdatePublicKey"] = otherKey.publicKey.rawRepresentation.base64EncodedString() } == nil, "update: an app that trusts another key refused")
check(accepted { $0["CapioUpdateFeed"] = nil } == nil, "update: an app without a feed refused")

// The system's own Calculator stands in for a signed app: it meets its own requirement and not Capio's.
let calculator = URL(fileURLWithPath: "/System/Applications/Calculator.app")
if let own = Updater.requirement(ofApp: calculator) {
    check(Updater.signed(calculator, satisfying: own), "update: an app meets its own signing requirement")
    check(!Updater.signed(calculator, satisfying: #"identifier "net.solutionmax.capio""#), "update: an app signed as something else refused")
    check(!Updater.signed(URL(fileURLWithPath: "/tmp"), satisfying: own), "update: a folder that is no app refused")
} else { check(false, "update: no signing requirement read from Calculator") }

// The install script, for real, on folders of its own.
do {
    let fm = FileManager.default
    let root = fm.temporaryDirectory.appendingPathComponent("capio-selftest-\(UUID().uuidString)")
    defer { try? fm.removeItem(at: root) }
    let target = root.appendingPathComponent("Capio (1).app"), staged = Updater.staged(for: target)
    let old = URL(fileURLWithPath: target.path + ".capio-old")
    func bundle(_ url: URL, mark: String) throws {
        try fm.createDirectory(at: url.appendingPathComponent("Contents"), withIntermediateDirectories: true)
        try (["CFBundleExecutable": "Capio"] as NSDictionary).write(to: url.appendingPathComponent("Contents/Info.plist"))
        try mark.write(to: url.appendingPathComponent("mark"), atomically: true, encoding: .utf8)
    }
    func mark() -> String? { try? String(contentsOf: target.appendingPathComponent("mark"), encoding: .utf8) }
    func leftovers() -> [String] { ((try? fm.contentsOfDirectory(atPath: root.path)) ?? []).filter { $0 != target.lastPathComponent }.sorted() }
    func install(relaunch: Bool) {
        let gone = Process()
        gone.executableURL = URL(fileURLWithPath: "/usr/bin/true")
        try! gone.run(); gone.waitUntilExit()
        let script = Updater.installScript(replacing: target, pid: gone.processIdentifier, relaunch: relaunch, open: "/usr/bin/true",
                                           settle: 1, lock: root.appendingPathComponent("lock").path)
        let sh = Process()
        sh.executableURL = URL(fileURLWithPath: "/bin/sh"); sh.arguments = ["-c", script]
        try! sh.run(); sh.waitUntilExit()
    }
    try bundle(target, mark: "old")
    try bundle(staged, mark: "new")
    install(relaunch: false)
    check(mark() == "new", "update: install on quit puts the new app in place")
    check(leftovers().isEmpty, "update: old copy, staged copy and lock are gone afterwards: \(leftovers())")
    // Nothing starts here (open is /usr/bin/true), so the relaunch never shows up and the working copy must come back.
    try bundle(staged, mark: "broken")
    install(relaunch: true)
    check(mark() == "new" && leftovers().isEmpty, "update: an app that does not start is rolled back: \(leftovers())")
    // The staged copy vanished (cleaned up, disk trouble): the running app stays as it is.
    install(relaunch: false)
    check(mark() == "new" && leftovers().isEmpty, "update: without a staged copy nothing is touched")
    // A run that was killed between the two renames left only the old copy: the next run puts it back.
    try fm.moveItem(at: target, to: old)
    install(relaunch: false)
    check(mark() == "new" && leftovers().isEmpty, "update: an old copy without an app is put back")
    // Another install holds the lock: this one steps aside and leaves the app alone.
    try fm.createDirectory(at: root.appendingPathComponent("lock"), withIntermediateDirectories: true)
    try bundle(staged, mark: "second")
    install(relaunch: false)
    check(mark() == "new" && fm.fileExists(atPath: staged.path), "update: a second install waits its turn")
} catch { check(false, "update: install test could not set up: \(error)") }

// MARK: 0.8.0 window shadow
do {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let clear = CGContext(data: nil, width: 2, height: 2, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!.makeImage()!
    let flat = Flatten.onWhite(clear)!
    var px = [UInt8](repeating: 0, count: 16)
    let read = CGContext(data: &px, width: 2, height: 2, bitsPerComponent: 8, bytesPerRow: 8, space: space,
                         bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    read.draw(flat, in: CGRect(x: 0, y: 0, width: 2, height: 2))
    check(flat.alphaInfo == .noneSkipLast && px[0] == 255 && px[1] == 255 && px[2] == 255, "a see through shadow becomes white for JPEG")

    // A 100 x 60 white window at 2x gets the macOS margins, keeps its pixels, and casts its shadow downwards.
    let win = CGContext(data: nil, width: 200, height: 120, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    win.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
    win.fill(CGRect(x: 0, y: 0, width: 200, height: 120))
    let shadowed = WindowShadow.add(to: win.makeImage()!, scale: 2)!
    check(shadowed.width == 200 + 224 && shadowed.height == 120 + 216, "window shadow adds the measured margins")
    var all = [UInt8](repeating: 0, count: shadowed.width * shadowed.height * 4)
    let back = CGContext(data: &all, width: shadowed.width, height: shadowed.height, bitsPerComponent: 8, bytesPerRow: shadowed.width * 4,
                         space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    back.draw(shadowed, in: CGRect(x: 0, y: 0, width: shadowed.width, height: shadowed.height))
    // Rows in `all` run top down: row 0 is the top edge.
    func alpha(_ x: Int, _ y: Int) -> UInt8 { all[(y * shadowed.width + x) * 4 + 3] }
    let cx = shadowed.width / 2
    check(alpha(0, 0) == 0 && alpha(cx, 72 + 60) == 255, "corner stays see through, the window itself stays solid")
    check(alpha(cx, 72 + 120 + 20) > alpha(cx, 72 - 20), "the shadow falls below the window, not above")

    // A clicked window keeps its drawings but takes the window's own see through corners.
    let shape = CGContext(data: nil, width: 20, height: 20, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    shape.setFillColor(CGColor(red: 0, green: 0, blue: 0, alpha: 1))
    shape.fill(CGRect(x: 2, y: 2, width: 16, height: 16))
    let red = CGContext(data: nil, width: 20, height: 20, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    red.setFillColor(CGColor(red: 1, green: 0, blue: 0, alpha: 1))
    red.fill(CGRect(x: 0, y: 0, width: 20, height: 20))
    let cut = WindowShadow.cutCorners(red.makeImage()!, like: shape.makeImage()!)!
    var cp = [UInt8](repeating: 0, count: 20 * 20 * 4)
    CGContext(data: &cp, width: 20, height: 20, bitsPerComponent: 8, bytesPerRow: 80, space: space,
              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!.draw(cut, in: CGRect(x: 0, y: 0, width: 20, height: 20))
    check(cp[3] == 0 && cp[(10 * 20 + 10) * 4] == 255 && cp[(10 * 20 + 10) * 4 + 3] == 255, "corners cut like the window, the picture stays inside")
    check(WindowShadow.cutCorners(red.makeImage()!, like: clear) == nil, "a shape of another size never cuts the picture")
}

print("capio-selftest: \(checks) checks passed")

// MARK: live upload (optional): `capio-selftest --amfora <address>` with the key on stdin.
// Uploads a small PNG, checks the link serves it, deletes the upload and checks the link is gone.
if let i = CommandLine.arguments.firstIndex(of: "--amfora"), i + 1 < CommandLine.arguments.count {
    let key = readLine(strippingNewline: true) ?? ""
    guard let live = AmforaConfig(address: CommandLine.arguments[i + 1], key: key) else { print("FAIL: bad address or key"); exit(1) }
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("Capio live test \(Int(Date().timeIntervalSince1970)).png")
    let dest = CGImageDestinationCreateWithURL(file as CFURL, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, ctx.makeImage()!, nil)
    check(CGImageDestinationFinalize(dest), "test PNG written")
    let done = DispatchSemaphore(value: 0)
    Task {
        defer { done.signal() }
        do {
            let client = AmforaClient(cfg: live)
            print("account: \(try await client.whoAmI())")
            let last = ProgressBox()
            let up = try await client.upload(file: file, kind: .screenshot) { p in last.value = p }
            print("link: \(up.link) (progress reached \(Int(last.value * 100))%)")
            let (body, response) = try await URLSession.shared.data(from: URL(string: up.link)!)
            let http = response as! HTTPURLResponse
            check(http.statusCode == 200, "link answers 200 (got \(http.statusCode))")
            check(http.value(forHTTPHeaderField: "Content-Type")?.hasPrefix("image/png") == true, "link serves a PNG inline (got \(http.value(forHTTPHeaderField: "Content-Type") ?? "-"))")
            check(body.count == (try? Data(contentsOf: file))?.count, "served bytes match the upload")
            var shareReq = URLRequest(url: live.base.appendingPathComponent("api/v1/shares/\(up.shareId)"))
            shareReq.setValue("Bearer \(live.key)", forHTTPHeaderField: "Authorization")
            let shareData = try await URLSession.shared.data(for: shareReq).0
            let share = (try JSONSerialization.jsonObject(with: shareData) as? [String: Any])?["share"] as? [String: Any]
            let iso = ISO8601DateFormatter()
            iso.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            let end = (share?["expiration"] as? String).flatMap { iso.date(from: $0) ?? ISO8601DateFormatter().date(from: $0) }
            check(end.map { abs($0.timeIntervalSinceNow - CaptureRecord.linkLifetime) < 300 } == true,
                  "the share ends in seven days (got \(share?["expiration"] ?? "nothing"))")
            try await client.deleteUpload(fileId: up.fileId, shareId: up.shareId)
            let fresh = URLRequest(url: URL(string: up.link)!, cachePolicy: .reloadIgnoringLocalAndRemoteCacheData)
            let after = try await URLSession.shared.data(for: fresh).1 as! HTTPURLResponse
            check(after.statusCode >= 400, "link is gone after delete (got \(after.statusCode))")
            try await client.deleteUpload(fileId: up.fileId, shareId: up.shareId)
            print("second delete is quiet")
        } catch {
            check(false, "live upload threw: \(error.localizedDescription)")
        }
    }
    done.wait()
    try? FileManager.default.removeItem(at: file)
    print("capio-selftest live: \(checks) checks passed")
}

final class ProgressBox: @unchecked Sendable { var value = 0.0 }

// MARK: 0.8.0 editing
do {
    // Trim range: inside the video, at least a second, the handles stop at each other.
    let video = 768.0 // 12:48
    check(TrimMath.clamp(TrimRange(start: -3, end: 900), duration: video) == TrimRange(start: 0, end: video), "trim: ends are kept inside the video")
    check(TrimMath.clamp(TrimRange(start: 500, end: 500.25), duration: video) == TrimRange(start: 499.25, end: 500.25), "trim: a too short range keeps one second, the start gives way")
    check(TrimMath.clamp(TrimRange(start: 0, end: 0.3), duration: video) == TrimRange(start: 0, end: 1), "trim: a range at the very start grows to one second")
    check(TrimMath.clamp(TrimRange(start: 0.2, end: 0.4), duration: 0.6) == TrimRange(start: 0, end: 0.6), "trim: a video under a second stays whole")
    let mid = TrimRange(start: 4, end: 751)
    check(TrimMath.moveStart(mid, to: 800, duration: video) == TrimRange(start: 750, end: 751), "trim: the start handle stops a second before the end")
    check(TrimMath.moveStart(mid, to: -10, duration: video) == TrimRange(start: 0, end: 751), "trim: the start handle stops at the beginning")
    check(TrimMath.moveEnd(mid, to: 2, duration: video) == TrimRange(start: 4, end: 5), "trim: the end handle stops a second after the start")
    check(TrimMath.moveEnd(mid, to: 9_999, duration: video) == TrimRange(start: 4, end: video), "trim: the end handle stops at the end")
    check(TrimMath.minimum(duration: video) == TrimMath.minLength && TrimMath.minLength == 1, "trim: the minimum length is one second")
    check(TrimMath.isWhole(TrimRange(start: 0.02, end: video - 0.01), duration: video), "trim: a hair from the edges is the whole video")
    check(!TrimMath.isWhole(mid, duration: video), "trim: four seconds off is a trim")
    // Size in proportion: the mockup's 201 MB video, 12:27 of 12:48 kept.
    let was: Int64 = 201_000_000
    let estimate = TrimMath.estimatedBytes(was, range: mid, duration: video)
    check(estimate == Int64((201_000_000.0 * 747 / 768).rounded()), "trim: new size in proportion to what stays (got \(estimate))")
    check(TrimMath.estimatedBytes(was, range: .whole(video), duration: video) == was, "trim: the whole video keeps its size")
    check(TrimMath.estimatedBytes(was, range: mid, duration: 0) == was, "trim: no length known, no guess")
    let parts = TrimMath.lengthParts(mid, bytes: was, duration: video)
    check(parts.length == "12:27" && parts.size == CaptureNaming.size(estimate) && parts.was == CaptureNaming.size(was),
          "trim: Length 12:27 · new size (was old size), got \(parts)")
    // The filmstrip: a point is a time and back; outside the strip is an end.
    check(TrimMath.time(atX: 410, width: 820, duration: video) == 384, "trim: the middle of the strip is the middle of the video")
    check(TrimMath.time(atX: -40, width: 820, duration: video) == 0 && TrimMath.time(atX: 900, width: 820, duration: video) == video, "trim: past the strip is an end")
    check(TrimMath.x(of: 192, width: 820, duration: video) == 205, "trim: a time sits where it should in the strip")
    check(TrimMath.time(atX: 10, width: 0, duration: video) == 0 && TrimMath.x(of: 5, width: 820, duration: 0) == 0, "trim: an empty strip or video gives zero, not a crash")
    check(TrimMath.playFrom(100, range: mid) == 100 && TrimMath.playFrom(2, range: mid) == 4 && TrimMath.playFrom(751, range: mid) == 4,
          "trim: play starts at the playhead, or at the start handle when outside or at the end")
    // Durations as the window and the tiles show them.
    check(CaptureNaming.duration(4) == "0:04" && CaptureNaming.duration(768) == "12:48" && CaptureNaming.duration(751) == "12:31", "duration: 0:04, 12:48, 12:31")
    check(CaptureNaming.duration(4.4) == "0:04" && CaptureNaming.duration(59.6) == "1:00" && CaptureNaming.duration(3_723) == "1:02:03", "duration: rounds to the second, hours when needed")
    // Totals for the footer: only what the tab shows.
    let t = Date(timeIntervalSince1970: 1_796_000_000)
    let shot = CaptureRecord(fileName: "a.png", kind: .screenshot, createdAt: t, bytes: 1_200_000, pixelWidth: 1, pixelHeight: 1)
    let cast = CaptureRecord(fileName: "b.mp4", kind: .screencast, createdAt: t, bytes: 196_000_000, pixelWidth: 1, pixelHeight: 1, duration: 747)
    let gif = CaptureRecord(fileName: "c.gif", kind: .gif, createdAt: t, bytes: 3_400_000, pixelWidth: 1, pixelHeight: 1)
    let all = [shot, cast, gif]
    check(HistoryStore.totalBytes(all) == 200_600_000, "footer: total of all captures")
    check(HistoryStore.totalBytes(HistoryStore.filter(all, kind: .screencast, query: "")) == 196_000_000, "footer: total of the Screencasts tab only")
    check(HistoryStore.totalBytes([]) == 0, "footer: an empty tab weighs nothing")
    // Notices.
    check(CaptureNaming.savedDetail(shot) == "On this Mac · \(CaptureNaming.size(1_200_000)) · copied to the clipboard", "notice: screenshot size and clipboard")
    check(CaptureNaming.savedDetail(cast) == "On this Mac · \(CaptureNaming.size(196_000_000)) · 12:27", "notice: screencast size and length")
    check(CaptureNaming.savedDetail(gif) == "On this Mac · \(CaptureNaming.size(3_400_000))", "notice: a GIF without a known length shows only its size")
    check(CaptureNaming.uploadProgress(0.64, bytes: 196_000_000) == "64% of \(CaptureNaming.size(196_000_000))", "upload: 64% of the size")
    check(CaptureNaming.uploadProgress(1.7, bytes: 10).hasPrefix("100% of"), "upload: never over 100%")
    // Window titles and the trimmed record.
    var utc = Calendar(identifier: .gregorian)
    utc.timeZone = TimeZone(identifier: "UTC")!
    check(CaptureNaming.title(cast, calendar: utc) == "Screencast 30 Nov 00:53", "title: kind, day and time (got \(CaptureNaming.title(cast, calendar: utc)))")
    let linked = cast.uploaded(link: "https://x/e/1", fileId: "f", shareId: "s", at: t)
    let cut = linked.trimmed(bytes: 1_000, duration: 9.5)
    check(cut.id == linked.id && cut.bytes == 1_000 && cut.duration == 9.5 && cut.fileName == linked.fileName, "trimmed: same capture, new size and length")
    check(cut.link == linked.link && cut.amforaShareId == "s" && cut.uploadedAt == t, "trimmed: the link to the old video is left alone")
}

// MARK: 0.8.0 recording
// The estimate in the ready bar: the video bit rate for the area and the settings, plus the one sound track.
check(Quality.recordingMegabytesPerMinute(width: 400, height: 300, size: .original, fps: 30, microphone: false, computer: false) == 15,
      "estimate: a small area records at the 2 Mbps floor, 15 MB a minute")
check(Quality.recordingMegabytesPerMinute(width: 400, height: 300, size: .original, fps: 30, microphone: true, computer: true) == 16,
      "estimate: microphone and computer audio add one 128 kbps track, about 16 MB a minute as in the mockup")
check(Quality.audioBitRate(microphone: true, computer: false) == Quality.micBitRate && Quality.audioBitRate(microphone: false, computer: false) == 0
      && Quality.audioBitRate(microphone: false, computer: true) == Quality.mixBitRate, "estimate: sound is mono 96 kbps, mixed 128 kbps, or nothing")
let retina = Quality.videoPixels(width: 3024, height: 1964, size: .p1080)
check(Quality.recordingMegabytesPerMinute(width: 3024, height: 1964, size: .p1080, fps: 30, microphone: true, computer: false)
      == Quality.megabytesPerMinute(bitRate: Quality.videoBitRate(width: retina.width, height: retina.height, fps: 30) + 96_000),
      "estimate: 1080p scales the area down before the bit rate")
check(Quality.recordingMegabytesPerMinute(width: 5120, height: 2880, size: .original, fps: 60, microphone: false, computer: false)
      == Quality.recordingMegabytesPerMinute(width: 5120, height: 2880, size: .original, fps: 30, microphone: false, computer: false),
      "estimate: a 5K area records at 30 frames, so 60 costs nothing extra")
check(Quality.recordingMegabytesPerMinute(width: 1920, height: 1080, size: .original, fps: 60, microphone: false, computer: false)
      > Quality.recordingMegabytesPerMinute(width: 1920, height: 1080, size: .original, fps: 30, microphone: false, computer: false),
      "estimate: 60 frames cost more than 30 where they fit")

// Countdown: Off, 3, 5, 10, stored as seconds, 3 when nothing is stored.
check(Countdown.value(stored: nil) == 3 && Countdown.value(stored: 7) == 3, "countdown: nothing stored, or a stale number, is 3")
check(Countdown.value(stored: 0) == 0 && Countdown.value(stored: 10) == 10, "countdown: Off and 10 stay")
check(Countdown.choices.map(Countdown.next) == [3, 5, 10, 0], "countdown chip cycles Off, 3, 5, 10 and back to Off")
check(Countdown.next(after: 4) == 3, "countdown chip starts at 3 from a stale number")
check(Countdown.title(0) == "Off" && Countdown.title(10) == "10 s", "countdown chip reads Off or 10 s")
let tick0 = Countdown.state(total: 3, elapsed: 0), tick1 = Countdown.state(total: 3, elapsed: 1.25), tick2 = Countdown.state(total: 3, elapsed: 2.99)
check(tick0.number == 3 && tick0.progress == 0 && !tick0.done, "countdown starts at 3 with an empty ring")
check(tick1.number == 2 && abs(tick1.progress - 0.25) < 1e-9 && !tick1.done, "countdown: after 1.25 s it shows 2, the ring a quarter round")
check(tick2.number == 1 && !tick2.done && Countdown.state(total: 3, elapsed: 3).done, "countdown ends after the last second")

// micDevice: "off", "" or a device ID; before 0.8 the toggle micOn.
check(MicChoice.resolve(stored: nil, legacyMicOn: nil) == .systemDefault, "microphone: a new install records the system default")
check(MicChoice.resolve(stored: nil, legacyMicOn: true) == .systemDefault, "microphone: 0.7 with the microphone on becomes the system default")
check(MicChoice.resolve(stored: nil, legacyMicOn: false) == .off, "microphone: 0.7 with the microphone off stays off")
check(MicChoice.resolve(stored: "off", legacyMicOn: true) == .off && MicChoice.resolve(stored: "", legacyMicOn: false) == .systemDefault,
      "microphone: a stored choice wins over the old toggle")
check(MicChoice.resolve(stored: "AppleUSBAudioEngine:Blue:Yeti:1", legacyMicOn: nil) == .device("AppleUSBAudioEngine:Blue:Yeti:1"), "microphone: a device ID is a device")
check(["off", "", "BuiltInMicrophoneDevice"].allSatisfy { MicChoice(stored: $0).stored == $0 }, "microphone: stored values round trip")
check(!MicChoice.off.isOn && MicChoice.systemDefault.isOn && MicChoice.device("x").isOn, "microphone: only Off is off")

// systemAudio: "off", "all" or "app"; anything else is off.
check(SystemAudio(stored: nil) == .off && SystemAudio(stored: "") == .off && SystemAudio(stored: "loud") == .off, "computer audio: nothing or unknown is off")
check(SystemAudio(stored: "all") == .all && SystemAudio(stored: "app") == .app && SystemAudio(stored: "off") == .off, "computer audio: stored values")
check(SystemAudio.allCases.map(\.title) == ["Off", "All apps", "One app"], "computer audio: the three choices in Settings")

// Size so far in the recording bar.
check(RecordingSize.text(bytes: 0) == "0.0 MB" && RecordingSize.text(bytes: 3_400_000) == "3.4 MB", "size: one decimal under 10 MB")
check(RecordingSize.text(bytes: 201_000_000) == "201 MB" && RecordingSize.text(bytes: 1_400_000_000) == "1.4 GB", "size: whole megabytes, then gigabytes")
check(RecordingSize.text(bytes: 999_600_000) == "1.0 GB" && RecordingSize.text(bytes: 12_400_000_000) == "12 GB", "size: no 1000 MB, whole gigabytes from 10")

// Apps with sound now: a helper process plays for its app.
let playingNow: Set<String> = ["com.google.Chrome.helper", "us.zoom.xos"]
check(SoundMatch.isPlaying("com.google.Chrome", playing: playingNow) && SoundMatch.isPlaying("us.zoom.xos", playing: playingNow),
      "sound: an app plays itself or through its helper")
check(!SoundMatch.isPlaying("com.apple.Safari", playing: playingNow) && !SoundMatch.isPlaying("com.google.Chrome.canary", playing: playingNow)
      && !SoundMatch.isPlaying("", playing: [""]), "sound: other apps, a longer ID or no ID do not play")

// MARK: 0.8.0 editing, review fixes
do {
    let a = UUID(), b = UUID()
    var work = CaptureWork()
    check(work.beginTrim(a) && work.isTrimming(a), "work: a trim starts")
    check(!work.beginUpload(a) && !work.isUploading(a), "work: no link while the video is being trimmed")
    check(!work.beginTrim(a), "work: no second trim of the same video")
    check(work.beginUpload(b) && !work.beginTrim(b), "work: no trim while the link is being made")
    check(work.isBusy(a) && work.isBusy(b), "work: busy captures wait with deleting")
    work.endTrim(a)
    work.endUpload(b)
    check(!work.isBusy(a) && !work.isBusy(b) && work.beginUpload(a), "work: after the trim the link can be made")
    let t = Date(timeIntervalSince1970: 1_796_000_000)
    let cut = CaptureRecord(fileName: "b.mp4", kind: .screencast, createdAt: t, bytes: 196_000_000, pixelWidth: 1, pixelHeight: 1, duration: 747)
    let plain = TrimMath.notice(cut)
    check(plain.title == "Screencast trimmed" && plain.detail == CaptureNaming.savedDetail(cut) && !plain.offersDeleteLink,
          "trim notice: no link, size and length, no Delete Link")
    let shared = TrimMath.notice(cut.uploaded(link: "https://x/e/1", fileId: "f", shareId: "s", at: t))
    check(shared.title == "Screencast trimmed" && shared.detail == "The link still shows the old video." && shared.offersDeleteLink,
          "trim notice: with a link, says the link shows the old video and offers Delete Link")
}


// MARK: 0.8.0 recording, pauses and sound files
import CoreMedia

// Pauses on the host clock: a still screen sends no frames, so the last frame says nothing about when Pause was hit.
let sec = { (s: Double) in CMTime(seconds: s, preferredTimescale: 1_000_000_000) }
var pauses = PauseTimeline()
check(pauses.offset(at: sec(1000)) == .zero && pauses.position(at: sec(1000)) == sec(1000), "pause: nothing paused moves nothing")
pauses.pause(at: sec(1010))
check(pauses.isPaused && pauses.offset(at: sec(1009.99)) == .zero, "pause: a buffer taken just before the pause stays where it was")
check(pauses.offset(at: sec(1010)) == nil && pauses.offset(at: sec(1012)) == nil, "pause: buffers taken while paused are dropped")
check(pauses.position(at: sec(1015)) == sec(1010), "pause: Stop while paused ends where the pause began")
pauses.resume(at: sec(1020))
check(!pauses.isPaused && pauses.offset(at: sec(1020)) == sec(10) && pauses.offset(at: sec(1025)) == sec(10),
      "pause: after ten seconds of pause everything moves back ten seconds")
check(pauses.offset(at: sec(1015)) == nil && pauses.offset(at: sec(1005)) == .zero, "pause: late buffers keep their own place, also after the resume")
check(pauses.position(at: sec(1020)) == sec(1010), "pause: the first sound after the resume follows the last before it, with no gap and no overlap")
pauses.pause(at: sec(1030))
pauses.resume(at: sec(1031))
check(pauses.offset(at: sec(1040)) == sec(11) && pauses.position(at: sec(1030.5)) == sec(1020), "pause: two pauses add up")
pauses.resume(at: sec(1050))
pauses.pause(at: sec(1060))
pauses.pause(at: sec(1070))
check(pauses.position(at: sec(1080)) == sec(1049), "pause: a second Pause while paused changes nothing, and a Resume without a pause neither")

// The sound file follows its source: no conversion for 44.1 kHz stereo, a headset at 16 kHz, or a mono microphone.
check(SoundFormat.aac(sampleRate: 48_000, channels: 1) == (48_000, 1, Quality.micBitRate), "sound file: mono microphone at 48 kHz, 96 kbps")
check(SoundFormat.aac(sampleRate: 44_100, channels: 2) == (44_100, 2, Quality.mixBitRate), "sound file: a 44.1 kHz stereo USB microphone stays as it is")
check(SoundFormat.aac(sampleRate: 16_000, channels: 1) == (16_000, 1, nil), "sound file: a 16 kHz headset keeps its rate, the encoder picks the bit rate")
check(SoundFormat.aac(sampleRate: 96_000, channels: 6).sampleRate == 48_000 && SoundFormat.aac(sampleRate: 96_000, channels: 6).channels == 2,
      "sound file: more than AAC takes comes down to 48 kHz stereo")

// MARK: 0.9.5 camera choice and clipboard history
check(CameraChoice.resolve(stored: "", connected: ["built-in", "usb"], systemDefault: "built-in") == "built-in", "camera: nothing chosen is the system default")
check(CameraChoice.resolve(stored: "usb", connected: ["built-in", "usb"], systemDefault: "built-in") == "usb", "camera: the chosen camera while it is connected")
check(CameraChoice.resolve(stored: "usb", connected: ["built-in"], systemDefault: "built-in") == "built-in", "camera: an unplugged camera falls back to the system default")
check(CameraChoice.resolve(stored: "usb", connected: [], systemDefault: nil) == nil && CameraChoice.resolve(stored: "", connected: ["usb"], systemDefault: nil) == "usb",
      "camera: none without a camera, the only one when macOS names no default")
do {
    let now = Date(timeIntervalSince1970: 1_797_000_000)
    func clip(_ s: String, app: String = "Mail", daysAgo: Double = 0, pinned: Bool = false) -> ClipItem {
        ClipItem(kind: .text, text: s, app: app, date: now.addingTimeInterval(-daysAgo * 86_400), pinned: pinned, bytes: s.utf8.count, digest: ClipRules.digest(Data(s.utf8)))
    }
    let shot = ClipItem(kind: .image, image: "a.png", app: "Capio", date: now.addingTimeInterval(-60), pixelWidth: 1240, pixelHeight: 680, bytes: 149_000, digest: "png")
    check(clip("https://a.example/x?y=1").isLink && clip(" https://a.example/x\n").isLink && clip("http://localhost:3000").isLink, "clipboard: one web address is a link")
    check(!clip("see https://a.example").isLink && !clip("ftp://a.example").isLink && !clip("https://").isLink && !clip("a.example").isLink && !shot.isLink,
          "clipboard: a sentence, another scheme, half an address or a picture is no link")
    check(ClipRules.isSecret(types: ["public.utf8-plain-text", "org.nspasteboard.ConcealedType"]) && ClipRules.isSecret(types: ["org.nspasteboard.TransientType"])
          && ClipRules.isSecret(types: ["org.nspasteboard.AutoGeneratedType"]) && !ClipRules.isSecret(types: ["public.utf8-plain-text", "public.rtf"]),
          "clipboard: copies marked as password, passing or generated are secrets, plain text is not")
    check(ClipRules.keep(stored: nil) == 100 && ClipRules.keep(stored: 7) == 100 && ClipRules.keep(stored: 50) == 50, "clipboard: keep is 100 unless a real choice is stored")
    check(ClipRules.days(stored: nil) == 30 && ClipRules.days(stored: 3) == 30 && ClipRules.days(stored: 0) == 0 && ClipRules.days(stored: 7) == 7, "clipboard: 30 days, and 0 stays for ever")

    let first = ClipRules.adding(clip("one", daysAgo: 2), to: []).items
    let two = ClipRules.adding(clip("two", daysAgo: 1, pinned: true), to: first).items
    let again = ClipRules.adding(clip("two", app: "Notes"), to: ClipRules.adding(clip("three", daysAgo: 0.5), to: two).items)
    check(two.map(\.text) == ["two", "one"] && !ClipRules.adding(clip("x"), to: two).reused, "clipboard: a new copy is added, pinned items first")
    check(again.reused && again.items.count == 3 && again.items[0].text == "two" && again.items[0].id == two[0].id && again.items[0].pinned
          && again.items[0].app == "Mail" && again.items[0].date == now, "clipboard: the same text again moves the old row up, with its pin and the app it first came from")
    check(ClipRules.adding(shot, to: two).items.count == 3 && ClipRules.adding(shot, to: ClipRules.adding(shot, to: two).items).reused, "clipboard: the same picture again is one row")

    let many = [clip("pin", daysAgo: 90, pinned: true), clip("a"), clip("b", daysAgo: 1), clip("c", daysAgo: 2), clip("d", daysAgo: 40)]
    check(ClipRules.trimmed(many, keep: 2, days: 30, now: now).map(\.text) == ["pin", "a", "b"], "clipboard: the newest two stay, and a pinned one whatever its age")
    check(ClipRules.trimmed(many, keep: 100, days: 30, now: now).map(\.text) == ["pin", "a", "b", "c"], "clipboard: older than 30 days goes")
    check(ClipRules.trimmed(many, keep: 100, days: 0, now: now).count == 5 && ClipRules.trimmed(many, keep: 100, days: 1, now: now).map(\.text) == ["pin", "a", "b"],
          "clipboard: for ever keeps everything, one day keeps a day")

    let mixed = [clip("pinned note", pinned: true), clip("Hello Mara"), clip("https://a.example/v/1", app: "Capio"), shot]
    check(ClipRules.filter(mixed, .all, query: "").count == 4 && ClipRules.filter(mixed, .text, query: "").map(\.text) == ["pinned note", "Hello Mara"]
          && ClipRules.filter(mixed, .links, query: "").count == 1 && ClipRules.filter(mixed, .images, query: "") == [shot]
          && ClipRules.filter(mixed, .pinned, query: "").map(\.text) == ["pinned note"], "clipboard: All, Text, Links, Images, Pinned")
    check(ClipRules.filter(mixed, .all, query: "mara").map(\.text) == ["Hello Mara"] && ClipRules.filter(mixed, .all, query: "capio").count == 2
          && ClipRules.filter(mixed, .text, query: "capio").isEmpty, "clipboard: search looks in the text and the app name, inside the chosen tab")
    check(clip("first line\n\n   second line  \n").title == "first line second line" && shot.title == "Image, 1240 × 680", "clipboard: a row shows the text on one line, or the picture's size")
    var utc = Calendar(identifier: .gregorian)
    utc.timeZone = TimeZone(identifier: "UTC")!
    check(clip("x").place(now: now, calendar: utc) == "Mail, 14:40" && shot.place(now: now.addingTimeInterval(86_400), calendar: utc) == "Capio, Yesterday", "clipboard: app and time, the day once it is another one")
    check(ClipRules.footer(count: 42, days: 30) == "42 items, kept for 30 days" && ClipRules.footer(count: 1, days: 1) == "1 item, kept for 1 day" && ClipRules.footer(count: 3, days: 0) == "3 items, kept for ever", "clipboard: the footer")

    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("capio-selftest-clip-\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(at: dir) }
    let index = dir.appendingPathComponent("clipboard.json")
    let store = ClipStore(indexURL: index)
    let mode = { (url: URL) in (try? FileManager.default.attributesOfItem(atPath: url.path)[.posixPermissions] as? Int) ?? -1 }
    do {
        try store.add(clip("kept"), keep: 20, days: 30, now: now)
        try store.add(shot, files: ["a.png": Data([1, 2, 3])], keep: 20, days: 30, now: now)
        check(mode(index) == 0o600 && mode(store.folder) == 0o700 && mode(store.url(for: "a.png")) == 0o600, "clipboard: the history is readable by the user only")
        try store.add(ClipItem(kind: .image, image: "b.png", app: "Preview", date: now.addingTimeInterval(1), bytes: 3, digest: "png"), files: ["b.png": Data([1, 2, 3])], keep: 20, days: 30, now: now)
        check(store.items.count == 2 && store.items[0].image == "a.png" && !FileManager.default.fileExists(atPath: store.url(for: "b.png").path),
              "clipboard: the same picture again writes no second file")
        try store.setPinned(true, id: store.items[1].id)
        check(ClipStore(indexURL: index).items == store.items && store.items[0].text == "kept" && store.items[0].pinned, "clipboard: a pin moves the row up and survives a restart")
        try store.remove(id: store.items[1].id)
        check(store.items.count == 1 && !FileManager.default.fileExists(atPath: store.url(for: "a.png").path), "clipboard: a removed picture leaves the disk")
        try store.add(clip("old", daysAgo: 0), keep: 20, days: 30, now: now)
        try store.trim(keep: 20, days: 1, now: now.addingTimeInterval(3 * 86_400))
        check(store.items.map(\.text) == ["kept"], "clipboard: trimming later drops what is too old, not the pinned one")
        // 0.9.5 review: a long text lives in a file, the index only holds its start.
        let long = "  " + String(repeating: "Dear Mara, about the invoice. ", count: 400)
        guard let made = ClipRules.textItem(long, rich: ("r.rtf", "public.rtf"), app: "Mail", date: now.addingTimeInterval(5)),
              let short = ClipRules.textItem("short", app: "Mail", date: now) else { throw CocoaError(.fileWriteUnknown) }
        check(made.item.text.count == ClipRules.previewLength && made.item.text.hasPrefix("Dear") && made.item.body != nil && made.files[made.item.body ?? ""] == Data(long.utf8)
              && made.item.rich == "r.rtf" && made.item.digest == ClipRules.digest(Data(long.utf8)) && short.item.body == nil && short.item.text == "short" && short.files.isEmpty,
              "clipboard: a long text keeps its first 300 characters in the list and all of it in a file; a short one needs no file")
        check(ClipRules.textItem(String(repeating: "x", count: ClipRules.maxTextBytes + 1), app: "", date: now) == nil && ClipRules.textItem(" \n", app: "", date: now) == nil
              && ClipRules.textItem(String(repeating: "x", count: ClipRules.maxTextBytes), app: "", date: now) != nil, "clipboard: a text over 1 MB, or an empty one, is not remembered")
        try store.add(made.item, files: made.files, keep: 20, days: 0, now: now)
        let indexSize = (try? Data(contentsOf: index).count) ?? 0
        check(store.text(of: store.items[1]) == long && ClipStore(indexURL: index).text(of: store.items[1]) == long && indexSize < 2_000 && mode(store.url(for: made.item.body ?? "")) == 0o600,
              "clipboard: the whole long text comes back from its file, also after a restart, and the index stays small (\(indexSize) bytes)")
        let inode = { (try? FileManager.default.attributesOfItem(atPath: index.path)[.systemFileNumber] as? Int) ?? -1 }
        let before = inode()
        try store.trim(keep: 20, days: 0, now: now)
        check(inode() == before, "clipboard: trimming with nothing to drop does not write the index again")
        try store.trim(keep: 0, days: 0, now: now)
        check(inode() != before && store.items.map(\.text) == ["kept"] && !FileManager.default.fileExists(atPath: store.url(for: made.item.body ?? "x").path),
              "clipboard: trimming that drops a row writes the index and removes its file")
        // Files nobody names: left by a crash, removed at the next start. A folder with wider rights is closed again.
        try store.add(shot, files: ["a.png": Data([1, 2, 3])], keep: 20, days: 0, now: now)
        try Data([9]).write(to: store.url(for: "stray.png"))
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: store.folder.path)
        let restarted = ClipStore(indexURL: index)
        check(!FileManager.default.fileExists(atPath: store.url(for: "stray.png").path) && FileManager.default.fileExists(atPath: store.url(for: "a.png").path) && restarted.items == store.items,
              "clipboard: a start removes files no row names and keeps the others")
        try store.add(ClipItem(kind: .image, image: "c.png", app: "Preview", date: now, bytes: 1, digest: "c"), files: ["c.png": Data([7])], keep: 20, days: 0, now: now)
        check(mode(store.folder) == 0o700, "clipboard: a folder that got wider rights is the user's alone again at the next copy")
        try Data([9]).write(to: store.url(for: "stray.txt"))
        try store.clear()
        let left = (try? FileManager.default.contentsOfDirectory(atPath: store.folder.path)) ?? ["?"]
        check(store.items.isEmpty && ClipStore(indexURL: index).items.isEmpty && left.isEmpty, "clipboard: Clear History takes everything, pinned too, and leaves an empty folder")
        try store.add(shot, files: ["a.png": Data([1, 2, 3])], keep: 20, days: 0, now: now)
        try Data("{".utf8).write(to: index)
        let broken = ClipStore(indexURL: index), picture = store.url(for: "a.png").path
        let survives = broken.items.isEmpty && ClipStore(indexURL: index).items.isEmpty && FileManager.default.fileExists(atPath: picture)
        try broken.clear()
        check(survives && !FileManager.default.fileExists(atPath: picture), "clipboard: an index that cannot be read costs no pictures, until Clear History")
        let secret = (digest: "abc", at: now)
        check(ClipRules.isSecretEcho("abc", of: secret, now: now.addingTimeInterval(1)) && !ClipRules.isSecretEcho("abc", of: secret, now: now.addingTimeInterval(ClipRules.secretEcho + 0.1))
              && !ClipRules.isSecretEcho("other", of: secret, now: now) && !ClipRules.isSecretEcho(nil, of: secret, now: now) && !ClipRules.isSecretEcho("abc", of: nil, now: now),
              "clipboard: a skipped password is skipped again for three seconds, after that the same text is an ordinary copy")
    } catch {
        check(false, "clipboard store: \(error)")
    }
}

// MARK: 1.0.0 look, colours per tool, full page
do {
    check(RGBA(hexText: "#5b5cf0") == Palette.indigo && RGBA(hexText: "fff")?.hexText == "#FFFFFF" && RGBA(hexText: "#12345") == nil && RGBA(hexText: "zzzzzz") == nil,
          "hex: with and without #, short form, nothing else")
    for (name, c) in Palette.all {
        let p = c.hsb
        check(RGBA(h: p.h, s: p.s, b: p.b).hexText == c.hexText, "hue and back: \(name)")
    }
    check(RGBA(hex: 0x808080).hsb.s == 0, "a grey has no saturation")
    // White text on every accent, and the light one on dark glass: readable (WCAG 4.5).
    func linear(_ v: CGFloat) -> CGFloat { v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
    func lum(_ c: RGBA) -> CGFloat { 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b) }
    func contrast(_ a: RGBA, _ b: RGBA) -> CGFloat { (max(lum(a), lum(b)) + 0.05) / (min(lum(a), lum(b)) + 0.05) }
    for a in AccentChoice.allCases {
        check(contrast(a.base, RGBA(hex: 0xFFFFFF)) >= 4.5, "white on \(a.title) reads: \(contrast(a.base, RGBA(hex: 0xFFFFFF)))")
        check(contrast(a.track, RGBA(hex: 0xFFFFFF)) >= 4.5 && contrast(a.lit, RGBA(hex: 0x1B232B)) >= 4.5, "\(a.title): track under white, light on dark glass")
    }
    check(AccentChoice(stored: nil) == .indigo && AccentChoice(stored: "yellow") == .indigo && LookChoice(stored: nil) == .auto && DimChoice(stored: "x") == .normal, "unknown look choices fall back")

    let fresh = ToolInks()
    check(ToolInks.tools.allSatisfy { fresh[$0] == ($0 == .highlight ? Palette.yellow : Palette.indigo) }, "every tool starts indigo, the marker yellow")
    check(ToolInks(legacy: Palette.red)[.text] == Palette.red && ToolInks(legacy: Palette.red)[.highlight] == Palette.red, "the drawing colour from before 1.0 stays")
    let mixed = RGBA(hex: 0x0EA5B7)
    let inks = fresh.setting(mixed, for: .text).remembering(mixed)
    check(inks[.text] == mixed && inks[.arrow] == Palette.indigo && inks.own == [mixed], "one tool changes, the others stay")
    check(ToolInks(stored: inks.stored, own: inks.storedOwn) == inks, "colours survive a restart")
    check(inks.remembering(mixed).own.count == 1 && inks.remembering(Palette.red).own == [mixed], "own colours: no doubles, none of the five")
    check([1, 2, 3, 4].reduce(fresh) { $0.remembering(RGBA(hex: UInt32($1))) }.own.map(\.hexText) == ["#000004", "#000003", "#000002"], "own colours: the last three")
    check(ToolInks.tools.allSatisfy { inks.settingAll(Palette.green)[$0] == Palette.green }, "use for all tools")
    check(fresh.setting(mixed, for: .obfuscate) == fresh, "blur has no colour")

    check(ShortcutSet(stored: [:])[.fullPage]?.label == "6" && ShortcutAction.clipboard.id == 6 && ShortcutAction.fullPage.id == 7, "full page is ⌃⌘6, the other numbers stay")
    let taken = ShortcutSet(stored: ["area": ShortcutAction.fullPage.standard.stored])
    check(taken[.fullPage] == nil && taken[.area]?.label == "6", "someone who already uses ⌃⌘6 keeps it")

    let old = Data(#"{"id":"7C4E5A0E-58A5-4B3B-8E9B-0F0A5D0C1B2A","fileName":"a.png","kind":"screenshot","createdAt":0,"bytes":1,"pixelWidth":10,"pixelHeight":30}"#.utf8)
    let read = try? JSONDecoder().decode(CaptureRecord.self, from: old)
    check(read != nil && read?.app == nil && read?.isLong == true, "a capture from 0.9 has no app and still reads")
    let named = CaptureRecord(fileName: "a", kind: .gif, createdAt: Date(), bytes: 1, pixelWidth: 1, pixelHeight: 1, app: "Safari", appID: "com.apple.Safari")
    check(named.with(ocrText: "x").uploaded(link: "l", fileId: "f", shareId: "s").trimmed(bytes: 2, duration: 1).withoutUpload().app == "Safari", "the app stays with a capture")
}

/// A page with lines of "text", empty bands and a picture, drawn the same every time.
func testPage(width: Int, height: Int) -> CGImage {
    let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    ctx.setFillColor(CGColor(gray: 1, alpha: 1)); ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    var seed: UInt64 = 42
    func next(_ n: Int) -> Int { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Int(seed >> 33) % n }
    var y = 20
    while y < height - 30 {
        if next(9) == 0 { y += 90 + next(140); continue } // an empty band
        ctx.setFillColor(CGColor(gray: CGFloat(next(60)) / 100, alpha: 1))
        var x = 30
        while x < width - 90 { let w = 14 + next(70); ctx.fill(CGRect(x: x, y: height - y - 11, width: w, height: 11)); x += w + 8 }
        y += 24
    }
    return ctx.makeImage()!
}
/// What the screen shows at `offset`: the page, under a bar that stays at the top and over one that stays at the bottom.
func testView(_ page: CGImage, offset: Int, height: Int, head: Int = 0, foot: Int = 0, spot: Int = 0) -> CGImage {
    let ctx = CGContext(data: nil, width: page.width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    ctx.draw(page.cropping(to: CGRect(x: 0, y: offset, width: page.width, height: height))!, in: CGRect(x: 0, y: 0, width: page.width, height: height))
    for (y, h, g) in [(height - head, head, 0.25), (0, foot, 0.4)] where h > 0 {
        ctx.setFillColor(CGColor(gray: g, alpha: 1)); ctx.fill(CGRect(x: 0, y: y, width: page.width, height: h))
        ctx.setFillColor(CGColor(gray: 0.95, alpha: 1)); ctx.fill(CGRect(x: 40, y: y + h / 3, width: 120, height: h / 3))
    }
    if spot > 0 { ctx.setFillColor(CGColor(gray: CGFloat(spot % 10) / 10, alpha: 1)); ctx.fill(CGRect(x: 200, y: height / 2, width: 60, height: 40)) }
    return ctx.makeImage()!
}
func grey(_ i: CGImage) -> [UInt8] {
    var px = [UInt8](repeating: 0, count: i.width * i.height)
    px.withUnsafeMutableBytes { p in
        CGContext(data: p.baseAddress, width: i.width, height: i.height, bitsPerComponent: 8, bytesPerRow: i.width, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)!
            .draw(i, in: CGRect(x: 0, y: 0, width: i.width, height: i.height))
    }
    return px
}
do {
    let page = testPage(width: 640, height: 3000), view = 700
    for (name, head, foot, spot) in [("plain", 0, 0, false), ("bars at the top and the bottom", 60, 44, false), ("something moves in the page", 0, 0, true)] {
        let s = PageStitcher()
        var offset = 0, n = 0
        check(s.add(testView(page, offset: 0, height: view, head: head, foot: foot, spot: spot ? 3 : 0)) == .first, "full page, \(name): first part")
        while offset < 3000 - view {
            let by = min([310, 277, 355, 123][n % 4], 3000 - view - offset)
            offset += by; n += 1
            let step = s.add(testView(page, offset: offset, height: view, head: head, foot: foot, spot: spot ? 3 + n : 0), expected: 320)
            check(step == .added(by), "full page, \(name): part \(n) moved \(by), measured \(step)")
        }
        check(s.add(testView(page, offset: offset, height: view, head: head, foot: foot, spot: spot ? 9 : 0), expected: 320) == .still, "full page, \(name): the end does not move")
        check(s.height == 3000 && s.parts == n + 1, "full page, \(name): as long as the page, got \(s.height)")
        guard let out = s.picture() else { check(false, "full page: a picture"); break }
        check(out.width == 640 && out.height == 3000, "full page, \(name): size of the picture")
        if !spot {
            let got = grey(out), want = grey(page)
            let from = head * 640, to = (3000 - foot) * 640
            let wrong = (from..<to).filter { abs(Int(got[$0]) - Int(want[$0])) > 3 }.count
            check(wrong == 0, "full page, \(name): every pixel of the page is there, \(wrong) are not")
        }
        check(s.picture(maxPixelWidth: 160)?.height == 750 && s.picture(maxPixelWidth: 480)?.height == 2250, "full page: a small one for the preview")
    }
    // A list: every line looks like the next one, only its small number tells them apart. No line is lost or there twice.
    let list: CGImage = {
        let ctx = CGContext(data: nil, width: 640, height: 3600, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        ctx.setFillColor(CGColor(gray: 1, alpha: 1)); ctx.fill(CGRect(x: 0, y: 0, width: 640, height: 3600))
        let digits = [0x7B6F, 0x2C97, 0x73E7, 0x72CF, 0x5BC9, 0x79CF, 0x79EF, 0x7249, 0x7BEF, 0x7BCF]
        for line in 0..<90 {
            let top = 3600 - line * 40
            ctx.setFillColor(CGColor(gray: 0.89, alpha: 1)); ctx.fill(CGRect(x: 10, y: top - 36, width: 560, height: 32))
            ctx.setFillColor(CGColor(gray: 0.15, alpha: 1)); ctx.fill(CGRect(x: 24, y: top - 25, width: 90, height: 11))
            for (place, digit) in [line / 10, line % 10].enumerated() {
                for dot in 0..<15 where digits[digit] >> (14 - dot) & 1 == 1 {
                    ctx.fill(CGRect(x: 120 + place * 12 + dot % 3 * 3, y: top - 16 - dot / 3 * 3, width: 3, height: 3))
                }
            }
        }
        return ctx.makeImage()!
    }()
    for (name, head, foot) in [("a list", 0, 0), ("a list between bars", 60, 44)] {
        for (asked, isExact) in [(300, true), (320, true), (337, true), (240, false), (93, false)] {
            let s = PageStitcher()
            _ = s.add(testView(list, offset: 0, height: view, head: head, foot: foot))
            var offset = 0
            while offset < 3600 - view {
                let by = min(asked, 3600 - view - offset)
                offset += by
                let step = s.add(testView(list, offset: offset, height: view, head: head, foot: foot), expected: isExact ? asked : nil, isExact: isExact)
                check(step == .added(by), "full page, \(name), \(asked): at \(offset) moved \(by), measured \(step)")
            }
            check(s.height == 3600, "full page, \(name), \(asked): height \(s.height) of 3600")
        }
    }
    // The end of a list comes long before the distance that was asked for, or somebody scrolls nearly out of reach.
    for (from, by, asked) in [(3600 - 1440 - 100, 100, 720), (0, 1300, 1300), (0, 60, 900)] {
        let s = PageStitcher()
        _ = s.add(testView(list, offset: from, height: 1440))
        let step = s.add(testView(list, offset: from + by, height: 1440), expected: asked, isExact: true)
        check(step == .added(by), "full page, a list: asked \(asked), moved \(by), measured \(step)")
    }
    // The menu of a manual or a mailbox: it stands still next to the page, and one line in it lights up as the page goes by.
    let menu = testPage(width: 640, height: view).cropping(to: CGRect(x: 30, y: 0, width: 330, height: view))!
    for (name, page) in [("a page", page), ("a list", list)] {
        for (asked, isExact, lights) in [(350, true, false), (320, true, true), (337, true, true), (240, false, false)] {
            func part(_ offset: Int, spins: Bool = false) -> CGImage {
                let ctx = CGContext(data: nil, width: 640, height: view, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
                ctx.draw(testView(page, offset: offset, height: view), in: CGRect(x: 0, y: 0, width: 640, height: view))
                ctx.setFillColor(CGColor(gray: 1, alpha: 1)); ctx.fill(CGRect(x: 240, y: 0, width: 360, height: view))
                ctx.draw(menu, in: CGRect(x: 260, y: 0, width: 330, height: view))
                ctx.setFillColor(CGColor(gray: 0.78, alpha: 1))
                if lights { ctx.fill(CGRect(x: 260, y: view - offset / 90 * 20 - 14, width: 300, height: 14)) }
                if spins { ctx.fill(CGRect(x: 300, y: 330, width: 12, height: 12)) }
                return ctx.makeImage()!
            }
            let s = PageStitcher(), end = page.height - view
            _ = s.add(part(0))
            var offset = 0
            while offset < end {
                let by = min(asked, end - offset)
                offset += by
                let step = s.add(part(offset), expected: isExact ? asked : nil, isExact: isExact)
                check(step == .added(by), "full page, \(name) next to a menu, \(asked): at \(offset) moved \(by), measured \(step)")
            }
            let step = s.add(part(offset, spins: true), expected: isExact ? asked : nil, isExact: isExact)
            check(step == .still && s.height == page.height, "full page, \(name) next to a menu, \(asked): the end, \(step), height \(s.height)")
        }
    }
    // The field at the bottom of a chat with a caret in it, over a list that moves by whole lines: the bar is there once.
    do {
        let s = PageStitcher(), foot = 80
        func part(_ n: Int) -> CGImage {
            let ctx = CGContext(data: nil, width: 640, height: 800, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
            ctx.draw(testView(list, offset: n * 400, height: 800, foot: foot), in: CGRect(x: 0, y: 0, width: 640, height: 800))
            ctx.setFillColor(CGColor(gray: n % 2 == 0 ? 0.4 : 0.98, alpha: 1)); ctx.fill(CGRect(x: 200, y: 20, width: 2, height: 16))
            return ctx.makeImage()!
        }
        _ = s.add(part(0))
        for n in 1...7 { let step = s.add(part(n), expected: 400, isExact: true); check(step == .added(400), "full page, a caret in the bar: part \(n), \(step)") }
        let got = grey(s.picture()!), want = grey(list)
        let wrong = (0..<(3600 - foot)).filter { y in (0..<640).contains { abs(Int(got[y * 640 + $0]) - Int(want[y * 640 + $0])) > 3 } }
        check(s.height == 3600 && wrong.isEmpty, "full page, a caret in the bar: \(wrong.count) rows are not the page, \(wrong.prefix(3))")
    }
    // A page with a part of almost three screens where there is nothing to see: only the asked distance tells how long it is.
    let gappy: CGImage = {
        let ctx = CGContext(data: nil, width: 640, height: 4200, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
        ctx.draw(testPage(width: 640, height: 4200), in: CGRect(x: 0, y: 0, width: 640, height: 4200))
        ctx.setFillColor(CGColor(gray: 1, alpha: 1)); ctx.fill(CGRect(x: 0, y: 4200 - 2850, width: 640, height: 1950))
        return ctx.makeImage()!
    }()
    for (name, head, foot) in [("an empty part", 0, 0), ("an empty part between bars", 60, 44)] {
        let s = PageStitcher()
        var offset = 0, empties = 0
        _ = s.add(testView(gappy, offset: 0, height: view, head: head, foot: foot))
        while offset < 4200 - view {
            let by = min(300, 4200 - view - offset)
            offset += by
            let step = s.add(testView(gappy, offset: offset, height: view, head: head, foot: foot), expected: 300, isExact: true)
            if step == .empty { empties += 1 } else if case .added = step {} else { check(false, "full page, \(name): part at \(offset) is \(step)") }
        }
        check(empties >= 3 && s.height == 4200, "full page, \(name): \(empties) empty steps, height \(s.height) of 4200")
        let got = grey(s.picture()!), want = grey(gappy), from = head * 640, to = (4200 - foot) * 640
        check((from..<to).filter { abs(Int(got[$0]) - Int(want[$0])) > 3 }.isEmpty, "full page, \(name): every pixel is there")
        check(s.add(testView(gappy, offset: offset, height: view, head: head, foot: foot), expected: 300, isExact: true) == .still, "full page, \(name): the end does not move")
    }
    // Scrolled by hand: the trackpad says about how far, a few pixels before or after the picture shows it.
    do {
        let s = PageStitcher()
        _ = s.add(testView(gappy, offset: 0, height: view, head: 60))
        for (n, offset) in stride(from: 100, through: 3500, by: 100).enumerated() {
            let step = s.add(testView(gappy, offset: offset, height: view, head: 60), expected: 100 + [0, 3, -3][n % 3], isExact: true)
            check(step != .lost && step != .still, "full page by hand: part at \(offset) is \(step)")
        }
        let got = grey(s.picture()!), want = grey(gappy), after = 1340 * 640
        check(abs(s.height - 4200) <= 6 && zip(got.suffix(after), want.suffix(after)).allSatisfy { abs(Int($0) - Int($1)) <= 3 }, "full page by hand: height \(s.height), all of the page after the empty part")
        // Nothing says how far: the empty part gets shorter, what comes up after it is there.
        let t = PageStitcher()
        _ = t.add(testView(gappy, offset: 1500, height: view))
        let step = t.add(testView(gappy, offset: 2300, height: view)), end = grey(t.picture()!), last = 140 * 640
        check(step != .lost && zip(end.suffix(last), grey(testView(gappy, offset: 2300, height: view)).suffix(last)).allSatisfy { abs(Int($0) - Int($1)) <= 3 }, "full page by hand: the page goes on after an empty part, \(step)")
    }
    // Round corners of the window at the bottom of every part: not in the middle of the picture.
    do {
        func cornered(_ offset: Int) -> CGImage {
            let ctx = CGContext(data: nil, width: 640, height: view, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
            ctx.addPath(CGPath(roundedRect: CGRect(x: 0, y: 0, width: 640, height: view + 60), cornerWidth: 24, cornerHeight: 24, transform: nil)); ctx.clip()
            ctx.draw(testView(gappy, offset: offset, height: view, head: 60), in: CGRect(x: 0, y: 0, width: 640, height: view))
            return ctx.makeImage()!
        }
        let s = PageStitcher(margin: 30)
        _ = s.add(cornered(0))
        for offset in stride(from: 350, through: 3500, by: 350) { check(![.lost, .still].contains(s.add(cornered(offset), expected: 350, isExact: true)), "full page, round corners: part at \(offset)") }
        let got = grey(s.picture()!), want = grey(gappy)
        check(s.height == 4200 && (60 * 640..<4170 * 640).allSatisfy { abs(Int(got[$0]) - Int(want[$0])) <= 3 }, "full page: round corners only at the very end")
    }
    // The scroll bar that comes up while the page moves: in every part but the first, and gone again at the very end.
    for (name, source, foot) in [("a page", page, 0), ("a page with an empty part", gappy, 0), ("a bar at the bottom", page, 44)] {
        func scrolled(_ offset: Int) -> CGImage {
            let ctx = CGContext(data: nil, width: 640, height: view, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
            ctx.draw(testView(source, offset: offset, height: view, foot: foot), in: CGRect(x: 0, y: 0, width: 640, height: view))
            let high = view * view / source.height, y = (view - high) * offset / (source.height - view)
            ctx.setFillColor(CGColor(gray: 0, alpha: 0.5))
            ctx.addPath(CGPath(roundedRect: CGRect(x: 630, y: view - y - high, width: 7, height: high), cornerWidth: 3.5, cornerHeight: 3.5, transform: nil)); ctx.fillPath()
            return ctx.makeImage()!
        }
        let s = PageStitcher(), end = source.height - view
        _ = s.add(testView(source, offset: 0, height: view, foot: foot))
        var offset = 0
        while offset < end { let by = min(300, end - offset); offset += by; _ = s.add(scrolled(offset), expected: 300, isExact: true) }
        check(s.add(testView(source, offset: end, height: view, foot: foot)) == .still, "scroll bar, \(name): the end once more")
        check(s.still >= foot && s.still < foot + 24, "scroll bar, \(name): \(s.still) rows stand still")
        let got = grey(s.picture()!), want = grey(source), rows = source.height - foot
        let wrong = (0..<rows).filter { y in (600..<640).contains { abs(Int(got[y * 640 + $0]) - Int(want[y * 640 + $0])) > 3 } }
        let small = s.picture(maxPixelWidth: 160).map(grey)
        check(s.picture(isLast: true).map(grey) == got && s.picture(maxPixelWidth: 160).map(grey) == small, "full page, \(name): the last picture is the same one, and a small one can still be made")
        check(s.height == source.height && wrong.isEmpty, "scroll bar, \(name): \(wrong.count) rows still have it, \(wrong.prefix(4))")
    }
    let here = testView(page, offset: 400, height: view), there = testView(page, offset: 650, height: view)
    check(PageStitcher.distance(from: here, to: there) == 250 && PageStitcher.distance(from: there, to: here) == -250 && PageStitcher.distance(from: here, to: here) == 0, "full page: how far back to where the page was")
    check(PageStitcher.isQuiet(here, here) && !PageStitcher.isQuiet(here, testView(page, offset: 401, height: view)), "full page: one line further is not quiet")
    let jump = PageStitcher()
    _ = jump.add(testView(page, offset: 0, height: view))
    check(jump.add(testView(page, offset: 1500, height: view)) == .lost && jump.height == view, "full page: no overlap is no part")
    check(jump.add(testView(page, offset: 300, height: view)) == .added(300), "full page: back in reach goes on")
    let blank = CGContext(data: nil, width: 640, height: view, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    blank.setFillColor(CGColor(gray: 1, alpha: 1)); blank.fill(CGRect(x: 0, y: 0, width: 640, height: view))
    blank.setFillColor(CGColor(gray: 0.1, alpha: 1)); blank.fill(CGRect(x: 60, y: view - 40, width: 200, height: 20))
    let empty = PageStitcher()
    _ = empty.add(blank.makeImage()!)
    blank.setFillColor(CGColor(gray: 1, alpha: 1)); blank.fill(CGRect(x: 0, y: 0, width: 640, height: view))
    blank.setFillColor(CGColor(gray: 0.1, alpha: 1)); blank.fill(CGRect(x: 300, y: 60, width: 200, height: 20))
    check(empty.add(blank.makeImage()!, expected: 320) == .lost, "full page: an overlap with nothing in it is not guessed at")
    let short = PageStitcher(maxHeight: 900)
    _ = short.add(testView(page, offset: 0, height: view))
    check(short.add(testView(page, offset: 300, height: view)) == .full, "full page: stops at the longest picture")
}

// MARK: 1.0 bar
let glide = (0..<120).reduce(Spring(0).going(to: 100, response: 0.3, damping: 0.8)) { s, _ in s.stepped(1.0 / 120) }
check(glide.isAtRest && abs(glide.value - 100) < 0.1, "a spring arrives, got \(glide.value)")
let coarse = (0..<6).reduce(Spring(0).going(to: 100, response: 0.3, damping: 0.8)) { s, _ in s.stepped(1.0 / 60) }
let fine = (0..<24).reduce(Spring(0).going(to: 100, response: 0.3, damping: 0.8)) { s, _ in s.stepped(1.0 / 240) }
check(abs(coarse.value - fine.value) < 0.001, "a spring is at the same place at any frame rate")
let turned = coarse.going(to: 0)
check(turned.value == coarse.value && turned.velocity == coarse.velocity && turned.target == 0, "a spring turns round without a jump")
let boxAt = SpringRect(sel, radius: 10).going(to: screen, radius: 0)
check(boxAt.rect == sel && boxAt.target == screen && !boxAt.isAtRest, "an edge starts where it is")
check((0..<240).reduce(boxAt) { s, _ in s.stepped(1.0 / 120) }.rect == screen, "an edge ends where it goes")

let under = BarPlace.frame(selection: sel, width: 300, in: screen)
check(under == CGRect(x: 50, y: 218, width: 300, height: 56), "the bar goes under the selection, centred, got \(under)")
check(BarPlace.frame(selection: CGRect(x: 0, y: 500, width: 1000, height: 100), width: 300, in: screen).maxY == 482, "the bar goes above without room below")
check(BarPlace.frame(selection: screen, width: 300, in: screen).maxY == 582, "the bar goes inside a selection that fills the screen")
check(BarPlace.spot(selection: CGRect(x: 0, y: 90, width: 1000, height: 510), in: screen, top: 38) == .inside, "never up there where the notch is")
let row = BarPlace.pods(widths: [380, 416, 104])
check(row.map(\.mid) == [-268, 138, 406] && row.map(\.width) == [380, 416, 104], "groups side by side around the middle, got \(row.map(\.mid))")
check(BarPlace.pods(widths: [104])[0].mid == 0 && BarPlace.pods(widths: []).isEmpty, "one group is in the middle")
var lost: [String] = []
let tagSize = CGSize(width: 150, height: 28)
for y in stride(from: 0, through: 960, by: 20) { for h in [20, 60, 120, 300, 600, 982] where CGFloat(y + h) <= macBook.maxY {
    for x in [0, 300, 900, 1470] { for w in [40, 400, 1512] where CGFloat(x + w) <= macBook.maxX {
        let s = CGRect(x: x, y: y, width: w, height: h)
        let bar = BarPlace.frame(selection: s, width: 930, in: macBook, top: 38)
        let tag = CGRect(origin: BarPlace.tag(size: tagSize, selection: s, in: macBook, top: 38).origin, size: tagSize)
        if !macBook.contains(bar) || !macBook.contains(tag) || bar.intersects(tag) { lost.append("\(s): bar \(bar) tag \(tag)") }
    } }
} }
check(lost.isEmpty, "bar and size stay on the screen and apart, \(lost.count) do not: \(lost.first ?? "")")
check(SelectionMath.handle(at: CGPoint(x: 150, y: 97), on: sel) == .top && SelectionMath.handle(at: CGPoint(x: 150, y: 97), on: sel, edges: false) == nil, "the whole edge is a grip, not while drawing")
check(SelectionMath.handle(at: CGPoint(x: 150, y: 80), on: sel) == nil && SelectionMath.handle(at: CGPoint(x: 400, y: 100), on: sel) == nil, "beside the edge is no grip")

let page = CGRect(x: 100, y: 50, width: 1000, height: 700), pageScreen = CGRect(x: 0, y: 0, width: 1440, height: 900)
let around = { (area: CGRect, picked: Bool) in PageFrame.around(area, picked: picked, windows: [page], in: pageScreen) }
check(around(CGRect(x: 300, y: 200, width: 200, height: 100), false) == page, "full page takes the window around a small area")
check(around(CGRect(x: 300, y: 120, width: 780, height: 620), false) == CGRect(x: 300, y: 120, width: 780, height: 620), "full page keeps an area that is most of its window")
check(around(page, true) == page && around(pageScreen, true) == page, "full page keeps a picked window, a picked screen becomes the window in it")
check(around(CGRect(x: 1200, y: 800, width: 100, height: 60), false) == CGRect(x: 1200, y: 800, width: 100, height: 60), "full page without a window keeps the area")

let teal = RGBA(hex: 0x0EA5B7)
let once = ToolInks().setting(teal, for: .pen).remembering(teal).remembering(RGBA(hex: 0x112233), instead: teal)
check(once.own.map(\.hexText) == ["#112233"], "a colour that is still being mixed is one colour in the row")
check(once.remembering(teal).remembering(RGBA(hex: 0x112233)).own.map(\.hexText) == [teal.hexText, "#112233"], "picking an own colour again keeps the row as it is")

let stage = CGRect(x: 1000, y: -300, width: 800, height: 500)
for shape in CamShape.allCases { for size in CamPlace.sizes { for area in [stage, CGRect(x: 0, y: 0, width: 90, height: 60)] {
    let box = CamPlace.box(shape, size: size, in: area.size)
    for right in [true, false] { for top in [true, false] {
        let f = CamPlace.frame(box.size, in: area, corner: CamPlace.Corner(isRight: right, isTop: top))
        check(area.contains(f) && CamPlace.corner(of: f, velocity: .zero, in: area) == CamPlace.Corner(isRight: right, isTop: top), "webcam \(shape) \(size) stays in its corner of \(area)")
    } }
} } }
let cam = CGRect(x: 1020, y: -280, width: 164, height: 164)
check(CamPlace.corner(of: cam, velocity: CGVector(dx: 3000, dy: 0), in: stage) == CamPlace.Corner(isRight: true, isTop: false), "a thrown webcam goes on to the side it was thrown at")
check(CamPlace.clamp(cam.offsetBy(dx: -500, dy: 900), in: stage) == CGRect(x: 1000, y: 36, width: 164, height: 164), "a dragged webcam stays in the area")
check(CamPlace.size(stored: 0) == 164 && CamPlace.size(stored: 200) == 216 && CamPlace.next(after: 216, bigger: true) == 216 && CamPlace.next(after: 164, bigger: false) == 124, "webcam sizes")
check(CamShape(stored: nil) == .circle && CamShape(stored: "tall") == .tall && CamShape(stored: "x") == .circle, "webcam shapes")

// MARK: 1.0 panes

do {
    var utc = Calendar(identifier: .gregorian)
    utc.timeZone = TimeZone(identifier: "UTC")!
    let day: TimeInterval = 86_400
    // Tuesday 22 December 2026, 12:00.
    let now = utc.date(from: DateComponents(year: 2026, month: 12, day: 22, hour: 12))!
    func made(_ ago: TimeInterval, _ w: Int, _ h: Int, bytes: Int64 = 10, app: String? = nil) -> CaptureRecord {
        CaptureRecord(fileName: "a.png", kind: .screenshot, createdAt: now.addingTimeInterval(-ago), bytes: bytes, pixelWidth: w, pixelHeight: h, app: app)
    }
    let titles = [0, 1, 2, 6, 7, 400].map { ShelfPlan.dayTitle(now.addingTimeInterval(-$0 * day), now: now, calendar: utc) }
    check(titles == ["Today", "Yesterday", "Sunday", "Wednesday", "Tue 15 Dec", "17 Nov 2025"], "overview: names of days, got \(titles)")
    check(ShelfPlan.dayTitle(now.addingTimeInterval(-13 * 3_600), now: now, calendar: utc) == "Yesterday", "overview: yesterday starts at midnight, not after 24 hours")
    check(ShelfPlan.width(of: made(0, 1600, 900)) == 348 && ShelfPlan.width(of: made(0, 390, 2000)) == 140 && ShelfPlan.width(of: made(0, 3000, 300)) == 396
          && ShelfPlan.width(of: made(0, 0, 0)) == 262, "overview: a card is as wide as its picture asks, within reason")

    let list = [made(60, 800, 400, bytes: 5), made(120, 800, 400, bytes: 900), made(day, 800, 400, bytes: 70)]
    let plan = ShelfPlan(list, now: now, calendar: utc)
    check(plan.cards.map(\.x) == [18, 424, 848] && plan.days.map(\.title) == ["Today", "Yesterday"] && plan.days.map(\.minX) == [18, 848], "overview: cards in a row, more room between days, got \(plan.cards.map(\.x))")
    check(plan.width == 848 + 392 + 14 + 4 && ShelfPlan([], now: now).width == 0, "overview: how wide the row is")
    let large = ShelfPlan(list, order: .size, now: now, calendar: utc)
    check(large.cards.map(\.record.bytes) == [900, 70, 5] && large.days.map(\.title) == ["Largest first"], "overview: by size there are no days")
    let today = plan.days[0]
    check(today.place(offset: 0, textWidth: 40) == 21 && today.place(offset: 300, textWidth: 40) == 321 && today.place(offset: 5_000, textWidth: 40) == today.maxX - 37, "overview: a day stays in sight with its cards")

    let many = ShelfPlan((0..<1_000).map { made(Double($0) * 60, 800, 400) }, now: now, calendar: utc)
    let seen = many.visible(offset: 40_000, span: 1_420)
    check(seen.count < 9 && many.cards[seen].contains { $0.x > 40_000 && $0.maxX < 41_420 }, "overview: only the cards in sight are drawn, got \(seen.count) of 1000")
    check(many.visible(offset: 0, span: 1_420).lowerBound == 0 && ShelfPlan([]).visible(offset: 0, span: 1_420).isEmpty, "overview: the first cards, and none")
    let to = many.offset(showing: 10, from: 0, span: 1_420)
    check(many.cards[10].x >= to && many.cards[10].maxX <= to + 1_420 && many.offset(showing: 1, from: 0, span: 1_420) == 0, "overview: the row follows the arrow keys and stays when it can")
    check(HistoryStore.filter([made(0, 1, 1, app: "Safari"), made(0, 1, 1)], kind: nil, query: "safa").count == 1, "overview: the search looks at the app too")
    check(FoundWords.matches(["Café", "menu", "Orange", "cake,"], query: "cafe  CAKE") == [0, 3] && FoundWords.matches(["a"], query: " ").isEmpty, "overview: which words are marked")

    let big = CGSize(width: 1440, height: 900)
    check(LookPlace.frame(picture: CGSize(width: 520, height: 392), isLong: false, in: big) == CGRect(x: 330, y: 91, width: 780, height: 588), "large view: a small picture one and a half times as large")
    let full = LookPlace.frame(picture: CGSize(width: 2880, height: 1800), isLong: false, in: big)
    check(full.height == 650 && full.width == 1040 && full.maxY + 18 + 56 <= 900, "large view: a whole screen fits with its buttons, got \(full)")
    check(LookPlace.frame(picture: CGSize(width: 800, height: 6_000), isLong: true, in: big) == CGRect(x: 320, y: 48, width: 800, height: 700), "large view: a long picture keeps its width")

    func clip(_ s: String) -> ClipItem { ClipItem(kind: .text, text: s, app: "Mail", date: now, bytes: s.utf8.count, digest: s) }
    let css = ".buy {\n  background: #12323A;\n  border-radius: 24px;\n  color: #fff;\n}"
    for code in [css, "swift build -c release && ./snapshot.sh", "let x = compute(4)", "git commit -m \"x\"", "$ ls", "if (a == b) {\n  go();\n}", "SELECT * FROM users WHERE id = 3;"] {
        check(clip(code).look == .code, "clipboard: this is code: \(code)")
    }
    for text in ["Hi Mara, the invoice for November is attached.", "Calle de la Luna 14, 03001 Alicante", "INV 2043 · Casa Lumen · € 467.50", "Let me know (if you can); thanks", "Import the file, then call me.",
                 "Kind regards,\nAna\nVelo Norte", "well known fact - and so on", "123456"] {
        check(clip(text).look == .text, "clipboard: this is text: \(text)")
    }
    check(clip(" #e4572e ").look == .color(RGBA(hex: 0xE4572E)) && clip("rgb(228, 87, 46)").look == .color(RGBA(hex: 0xE4572E)) && clip("rgb(300, 0, 0)").look == .text
          && clip("#hello").look == .text, "clipboard: a colour on its own")
    check(ClipRules.codes(of: RGBA(hex: 0xE4572E)) == ("rgb 228 87 46", "hsl 14 77 54") && ClipRules.codes(of: RGBA(hex: 0xFFFFFF)).hsl == "hsl 0 0 100", "clipboard: the codes of a colour, got \(ClipRules.codes(of: RGBA(hex: 0xE4572E)))")
    check(clip("https://www.velonorte.test/costa-3/").headline == "velonorte.test/costa-3" && clip("https://velonorte.test").look == .link, "clipboard: an address without what is always the same")
    let spans = ClipRules.spans(in: css + " /* 12px */ // no\n\"4 #fff\"")
    check(spans.map { "\($0.kind)" } == ["number", "number", "number", "comment", "comment", "string"], "clipboard: colours in code, got \(spans.map(\.kind))")
    let visible = CGRect(x: 0, y: 70, width: 1440, height: 798), pane = ClipRules.frame(in: visible)
    check(pane.size == CGSize(width: 780, height: 548) && pane.midX == 720 && visible.contains(pane), "clipboard: the list in the middle, got \(pane)")
    let small = CGRect(x: 0, y: 70, width: 700, height: 400)
    check(small.contains(ClipRules.frame(in: small)), "clipboard: smaller on a small screen, got \(ClipRules.frame(in: small))")
    let old = try? JSONDecoder().decode(ClipItem.self, from: Data(#"{"id":"6F9619FF-8B86-D011-B42D-00C04FC964FF","kind":"text","text":"x","app":"Mail","date":0,"pinned":false,"pixelWidth":0,"pixelHeight":0,"bytes":1,"digest":"x"}"#.utf8))
    check(old?.app == "Mail" && old?.appID == nil, "clipboard: a history from before 1.0 is read")
}

// MARK: 1.0 settings and update

let feedNotes = UpdateNote.all(["New: clipboard history. Capio remembers the text and pictures you copy.", "Ubuntu: a screenshot now always reaches the clipboard, ready to paste.",
                                "GIFs longer than a minute no longer stutter at the end.", String(repeating: "long ", count: 40), "Fixed. Again.", ""])
check(feedNotes[0].title == "Clipboard history" && feedNotes[0].text == "Capio remembers the text and pictures you copy", "note: name and story")
check(feedNotes[1].title == nil && feedNotes[1].text == "Ubuntu: a screenshot now always reaches the clipboard, ready to paste", "note: one long sentence has no name")
check(feedNotes[2].title == "GIFs longer than a minute no longer stutter at the end" && feedNotes[2].text.isEmpty, "note: one short sentence is the name")
check(feedNotes[3].title == nil && feedNotes[4].title == "Fixed" && feedNotes[4].text == "Again" && feedNotes[5].text.isEmpty, "note: very long, very short, empty")
check(feedNotes.map(\.topic) == [.clipboard, .clipboard, .recording, .other, .other, .other], "note: topics \(feedNotes.map(\.topic))")
check(UpdateNote.all(["Copy a link", "Paste a link", "Paste"]).map(\.topic) == [.clipboard, .sharing, .clipboard], "note: another picture when the words allow it")
check(UpdateInfo.short("1.0.0") == "1.0" && UpdateInfo.short("0.9.6") == "0.9.6" && UpdateInfo.short("1.0.0-beta.1") == "1.0.0-beta.1" && UpdateInfo.short("1.0") == "1.0", "short version")
check(UpdateInfo.megabytes(24_300_000) == "24 MB" && UpdateInfo.megabytes(2_100_000) == "2.1 MB" && UpdateInfo.megabytes(1_260_000, like: 2_100_000) == "1.3" && UpdateInfo.megabytes(11_000_000, like: 24_000_000) == "11", "megabytes")
do {
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent("capio-clear-\(UUID().uuidString)")
    defer { try? FileManager.default.removeItem(at: dir) }
    let store = ClipStore(indexURL: dir.appendingPathComponent("clipboard.json"))
    for (s, pinned) in [("one", false), ("two", true)] {
        try store.add(ClipItem(kind: .text, text: s, app: "", date: Date(), pinned: pinned, bytes: 3, digest: s), keep: 50, days: 0)
    }
    try store.clear(pinned: false)
    check(store.items.map(\.text) == ["two"], "clear the history, keep pinned")
    try store.clear()
    check(store.items.isEmpty, "clear everything")
}

// MARK: 1.1 text and private details

do {
    func hits(_ s: String) -> [String] { PrivateFinder.find(in: s).map { "\($0.kind.rawValue):\(s.dropFirst($0.range.lowerBound).prefix($0.range.count))" } }
    check(PrivateFinder.isWhole, "private: every pattern is one")
    for (text, want) in [
        ("Mail info@velonorte.test, thanks", ["email:info@velonorte.test"]),
        ("(ana.lopez+shop@mail.velo-norte.test)", ["email:ana.lopez+shop@mail.velo-norte.test"]),
        ("IBAN ES91 2100 0418 4502 0005 1332 EUR", ["bank:ES91 2100 0418 4502 0005 1332 EUR"]),
        ("NL91ABNA0417164300", ["bank:NL91ABNA0417164300"]),
        ("Call +34 612 345 678 or 06 12345678", ["phone:+34 612 345 678", "phone:06 12345678"]),
        ("612 345 678", ["phone:612 345 678"]),
        ("020-1234567", ["phone:020-1234567"]),
        ("Server 192.168.10.24:8080", ["ip:192.168.10.24"]),
        ("fe80:0:0:0:1c2:aff:fe3b:9d1", ["ip:fe80:0:0:0:1c2:aff:fe3b:9d1"]),
        ("key " + "sk_" + "live_51Hq8ZtKq2v9", ["key:sk_" + "live_51Hq8ZtKq2v9"]),
        ("Password: hunter22", ["key:hunter22"]),
        ("5500 0055 5555 5559", ["card:5500 0055 5555 5559"]),
    ] { check(hits(text) == want, "private: \(text) gives \(hits(text))") }
    for text in ["Order 7785 of 22 December 2026", "2026-12-22 09:41:07", "Version 1.0.0, build 1234", "Total 1 234 567,00", "€ 467.50", "256.300.1.2", "Costa 3, size 54", "1234 5678 9012 3456",
                 "@velonorte on social media", "Nothing here at all", "01-02-2026", "Password", "10:30 to 11:45", "#5B5CF0", "supercalifragilisticexpialidocious"] {
        check(hits(text).isEmpty, "not private: \(text), but found \(hits(text))")
    }
    let line = TextLine([TextWord("Mail", CGRect(x: 0, y: 10, width: 40, height: 12)), TextWord("(a@b.co)", CGRect(x: 50, y: 10, width: 80, height: 12)), TextWord("now", CGRect(x: 140, y: 11, width: 30, height: 12))])
    let found = PrivateFinder.find(in: [line])
    check(found.count == 1 && found[0].text == "a@b.co" && found[0].box == CGRect(x: 60, y: 10, width: 60, height: 12), "private: the box of a part of a word, got \(found)")
    check(line.box(of: 0..<17) == line.box && line.inside(CGRect(x: 45, y: 0, width: 200, height: 40))?.text == "(a@b.co) now" && line.inside(.zero) == nil, "text: words inside an area")
    check(line.mapped(scale: CGSize(width: 2, height: 1), offset: CGPoint(x: 5, y: 0)).words[1].box == CGRect(x: 105, y: 10, width: 160, height: 12), "text: another unit")
    check(ReadText.joined([line, line], keepLines: false) == "Mail (a@b.co) now Mail (a@b.co) now" && ReadText.count("one") == "1 word" && ReadText.count(" a b\nc ") == "3 words", "text: joined and counted")
    check(ShortcutAction.text.standard.display == "⌃⌘7" && ShortcutAction.again.standard.display == "⌃⌘8" && ShortcutAction.guide.standard.display == "⌃⌘9", "the new actions have the next digits")
    // A cover leaves nothing of what was under it.
    let w = 120, h = 40
    if let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) {
        for style in CoverChoice.allCases {
            ctx.setFillColor(CGColor(srgbRed: 1, green: 0, blue: 0, alpha: 1))
            ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
            ctx.saveGState()
            ctx.translateBy(x: 0, y: CGFloat(h)); ctx.scaleBy(x: 1, y: -1)
            Covers.draw([PrivateDetail(kind: .email, text: "a@b.co", box: CGRect(x: 20, y: 10, width: 80, height: 16))], style: style, in: ctx)
            ctx.restoreGState()
            let p = ctx.data!.assumingMemoryBound(to: UInt8.self)
            let isRed = { (x: Int, y: Int) in p[(y * w + x) * 4] == 255 && p[(y * w + x) * 4 + 1] == 0 }
            check(!(10..<26).contains { y in (20..<100).contains { x in isRed(x, y) } } && isRed(5, 5) && isRed(110, 35), "covers: \(style.rawValue) hides every pixel of the words")
        }
    }
}

// MARK: 1.1 capture

do {
    func hits(_ s: String) -> [String] { PrivateFinder.find(in: s).map { "\($0.kind.rawValue):\(s.dropFirst($0.range.lowerBound).prefix($0.range.count))" } }
    // The ways text recognition writes them, and what stands around them.
    for (text, want) in [
        ("vn_live_8Qm2xT7pRk4Wc9", ["key:vn_live_8Qm2xT7pRk4Wc9"]),
        ("vn live 8Qm2xT7pRk4Wc9", ["key:vn live 8Qm2xT7pRk4Wc9"]),
        ("vn_live_8Qm2xT7p Rk4Wc9 expires soon", ["key:vn_live_8Qm2xT7p Rk4Wc9"]),
        ("MIIEowIBAAKCAQEAu1SU1LfVLPHCozMxH2Mo4lgOEePzNm0tRgeLezV6ffAt", ["key:MIIEowIBAAKCAQEAu1SU1LfVLPHCozMxH2Mo4lgOEePzNm0tRgeLezV6ffAt"]),
        ("ES91 2100 04184502 00 05 1332", ["bank:ES91 2100 04184502 00 05 1332"]),
        ("ES9l 21O0 0418 45O2 0005 I332", ["bank:ES9l 21O0 0418 45O2 0005 I332"]),
        ("GB29 NWBK 6016 1331 9268 19", ["bank:GB29 NWBK 6016 1331 9268 19"]),
        ("marta.vidal @example.com", ["email:marta.vidal @example.com"]),
        ("marta.vidal@ example.com.", ["email:marta.vidal@ example.com"]),
        ("marta.vidal©example.com", ["email:marta.vidal©example.com"]),
        ("The server is 10.0.0.12.", ["ip:10.0.0.12"]),
        ("203.0. 113.42", ["ip:203.0. 113.42"]),
        ("l92.168.1.20", ["ip:l92.168.1.20"]),
        ("+44 7700 900123", ["phone:+44 7700 900123"]),
        ("Call 06 12345678, or mail", ["phone:06 12345678"]),
        ("0031612345678", ["phone:0031612345678"]),
        ("612 34 56 78", ["phone:612 34 56 78"]),
        ("(555) 123-4567 or 555-123-4567", ["phone:(555) 123-4567", "phone:555-123-4567"]),
        ("Tel. 612345678", ["phone:612345678"]),
        ("Teléfono: 612345678", ["phone:612345678"]),
        ("Tele\u{301}fono: 0612345678", ["phone:0612345678"]),
        ("Teléfono 612 345 678", ["phone:612 345 678"]),
        ("Phone no. 0612345678", ["phone:0612345678"]),
        ("4242 4242 4242 4242.", ["card:4242 4242 4242 4242"]),
        ("4242 4242 4242 4242 12/27", ["card:4242 4242 4242 4242"]),
        ("4242 4242 4242 4242 123", ["card:4242 4242 4242 4242"]),
        ("4242424242424242 12-27", ["card:4242424242424242"]),
        ("1 4242-4242-4242-4242", ["card:4242-4242-4242-4242"]),
        ("3782 822463 10005 12/27", ["card:3782 822463 10005"]),
        ("020 1234567 2026-12-22", ["phone:020 1234567 2026"]),
        ("2001:db8::8a2e:370:7334", ["ip:2001:db8::8a2e:370:7334"]),
        ("inet6 fe80::1c2:aff:fe3b:9d1/64", ["ip:fe80::1c2:aff:fe3b:9d1"]),
        ("(2001:db8::1)", ["ip:2001:db8::1"]),
    ] { check(hits(text) == want, "private, as read: \(text) gives \(hits(text))") }
    for text in ["01-02-2026 10:30", "22 12 2026 1200", "Order 0412345678", "Order 0012345678", "Invoice no. 0612345678", "Order no. 0612345678", "Ref: 0612345678", "Order #0612345678", "2 @ 3.50", "1. 2. 3. 4.", "Frame VN3 2041 7785", "VN32 2041 7785 SIZE 1200", "€ 1 200 000,00",
                 "Costa 3, orange, size M. Placed today at 9:12.", "Max load 130 kg", "We live at number 12", "a test of 12345678", "© 2026 Velo Norte. All rights", "10:30 11:45 12:15 13:00", "Total € 969", "IL 60601 2026 0000 0000", "follow @velonorte",
                 "a::b and std::vec", "Add::add1", "1234 5678 9012 3456 12/27", "10:30::", "::1"] {
        check(hits(text).isEmpty, "not private, as read: \(text), but found \(hits(text))")
    }
    func line(_ text: String, _ x: CGFloat, _ y: CGFloat) -> TextLine {
        var at = x
        return TextLine(text.components(separatedBy: " ").map { w -> TextWord in
            let width = CGFloat(w.count) * 7
            defer { at += width + 5 }
            return TextWord(w, CGRect(x: at, y: y, width: width, height: 14))
        })
    }
    // A number that was read in two parts.
    let parts = [line("0005 1332", 245, 101), line("ES91 2100 0418 4502", 100, 100)]
    let one = PrivateFinder.find(in: parts)
    check(one.count == 1 && one[0].kind == .bank && one[0].box.maxX == parts[0].box.maxX, "private: parts on one row are read as one, got \(one)")
    check(ReadText.rows([line("one", 0, 0), line("two", 300, 0)]).count == 2, "text: far apart stays apart")

    // A small table, a note under it and a second column.
    let table = [line("Customer", 0, 0), line("Email", 0, 34), line("Marta Vidal", 104, 1), line("marta@example.com", 104, 35)], note = [line("Lock comes later. Write to", 10, 84), line("Marta when it is here.", 10, 104)]
    let blocks = ReadText.blocks(note + table)
    check(blocks.map { ReadText.joined($0, keepLines: true) } == ["Customer Marta Vidal\nEmail marta@example.com", "Lock comes later. Write to\nMarta when it is here."], "text: blocks in reading order, got \(blocks.map { ReadText.joined($0, keepLines: true) })")
    // Short names with what they are far to the right, as a real order page is read.
    let order = [line("Customer", 0, 0), line("Email", 0, 34), line("Phone", 0, 68), line("Marta Vidal", 125, 1), line("marta@example.com", 125, 35), line("+44 7700 900123", 125, 69)]
    check(ReadText.blocks(order).map { ReadText.joined($0, keepLines: true) } == ["Customer Marta Vidal\nEmail marta@example.com\nPhone +44 7700 900123"], "text: a name far from what it is, got \(ReadText.blocks(order).map { ReadText.joined($0, keepLines: true) })")
    let left = (0..<4).map { line("the quick brown fox jumps over it", 0, CGFloat($0) * 20) }, right = (0..<4).map { line("and the lazy dog sleeps all day", 300, CGFloat($0) * 20) }
    check(ReadText.blocks(left + right).count == 2, "text: two columns are two blocks")
    check(ReadText.lines(table + note, in: CGRect(x: 90, y: -5, width: 200, height: 60)).map(\.text) == ["Marta Vidal", "marta@example.com"], "text: only what is in the area")
    check(ReadText.box(of: blocks[0]) == table.reduce(CGRect.null) { $0.union($1.box) } && ReadText.blocks([]).isEmpty, "text: the box of a block")

    check(ReadText.oneLine("one \n  two\n\nthree") == "one two three", "text: as one line")

    // Codes come from strangers: only what does no harm opens.
    func code(_ s: String) -> ReadCode { ReadCode(s, .zero, isSquare: true) }
    for ok in ["https://velonorte.test/frame/7785", "http://velonorte.test", "HTTPS://VELONORTE.TEST/A", "mailto:info@velonorte.test", "tel:+34612345678"] { check(code(ok).link != nil, "code: \(ok) opens") }
    for no in ["velonorte.test/frame", "javascript:alert(1)", "file:///etc/passwd", "capio://x", "x-apple.systempreferences:com.apple.preference.security", "https://", "https:///x", "mailto:", "WIFI:S:home;T:WPA;P:secret;;", "https://a.test/\nfile", "https://a.test/\u{202E}moc", "", "shortcuts://run-shortcut?name=x", "smb://server/share", "https://bank.test@other.test/"] {
        check(code(no).link == nil, "code: \(no) does not open")
    }
    check(code("https://velonorte.test/frame/7785").shown == "velonorte.test/frame/7785" && code("http://velonorte.test").shown == "http://velonorte.test" && code("5449000000996").shown == "5449000000996", "code: what the card shows")

    // The same area again.
    let area = CGRect(x: 84, y: 239, width: 426, height: 366), screens = ["A": CGSize(width: 1440, height: 900), "B": CGSize(width: 400, height: 300)]
    let areas = LastAreas().keeping(CGRect(x: 1, y: 2, width: 30, height: 40), on: "B").keeping(area, on: "A")
    check(LastAreas().pick(pointer: "A", screens: screens) == nil, "again: nothing yet")
    check(areas.pick(pointer: "B", screens: screens)?.area == CGRect(x: 1, y: 2, width: 30, height: 40) && areas.pick(pointer: "C", screens: screens)?.screen == "A" && areas.pick(pointer: nil, screens: screens)?.area == area, "again: the screen of the pointer, else the last one")
    check(areas.pick(pointer: "A", screens: ["B": screens["B"]!]) == nil && areas.keeping(area, on: "B").pick(pointer: "B", screens: screens) == nil, "again: a screen that is gone or too small")
    check(LastAreas(stored: areas.stored) == areas && LastAreas(stored: Data("x".utf8)) == LastAreas() && LastAreas(stored: nil) == LastAreas(), "again: kept and read back")

    // Before and after.
    let wide = BeforeAfter.layout(CGSize(width: 400, height: 300)), tall = BeforeAfter.layout(CGSize(width: 300, height: 400))
    check(wide.size == CGSize(width: 400, height: 614) && wide.after == CGRect(x: 0, y: 314, width: 400, height: 300) && tall.size == CGSize(width: 614, height: 400) && tall.after.minX == 314, "pair: wide under each other, tall side by side")
    func plain(_ w: Int, _ h: Int, _ gray: CGFloat) -> CGImage {
        let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.setFillColor(CGColor(srgbRed: gray, green: gray, blue: gray, alpha: 1)); ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        return ctx.makeImage()!
    }
    func red(_ image: CGImage, _ x: Int, _ y: Int) -> Int {
        let ctx = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: image.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return Int(ctx.data!.assumingMemoryBound(to: UInt8.self)[(y * image.width + x) * 4])
    }
    if let pair = BeforeAfter.picture(before: plain(400, 200, 0), after: plain(400, 200, 0.5), scale: 2) {
        check(pair.width == 400 && pair.height == 428 && red(pair, 390, 10) == 0 && red(pair, 390, 199) == 0 && red(pair, 390, 200) == 255 && red(pair, 390, 227) == 255 && (126...129).contains(red(pair, 390, 228)), "pair: before on top, white between, after below")
    } else { check(false, "pair: a picture") }
    check(BeforeAfter.picture(before: plain(40, 20, 0), after: plain(40, 21, 0), scale: 1) == nil, "pair: only of the same size")

    // The pill never lies over the tag and never off the screen.
    let screen = CGRect(x: 0, y: 0, width: 1440, height: 900), pill = CGSize(width: 210, height: 34)
    for s in [area, screen, CGRect(x: 0, y: 0, width: 300, height: 200), CGRect(x: 1380, y: 400, width: 60, height: 60), CGRect(x: 0, y: 300, width: 40, height: 40), CGRect(x: 100, y: 780, width: 200, height: 120), CGRect(x: 100, y: 700, width: 600, height: 200),
              CGRect(x: 1200, y: 20, width: 240, height: 300), CGRect(x: 600, y: 100, width: 80, height: 700)] {
        let tag = CGRect(origin: BarPlace.tag(size: CGSize(width: 86, height: 28), selection: s, in: screen).origin, size: CGSize(width: 86, height: 28))
        let r = CGRect(origin: BarPlace.pill(size: pill, selection: s, tag: tag, in: screen), size: pill)
        check(screen.contains(r) && !r.intersects(tag), "pill: free of the tag and on the screen for \(s), got \(r) with \(tag)")
    }
    check(BarPlace.pill(size: pill, selection: area, tag: CGRect(x: 84, y: 199, width: 86, height: 28), in: screen) == CGPoint(x: 300, y: 196), "pill: at the right corner, on the line of the tag")
    check(Countdown.next(after: 0) == 3 && Countdown.next(after: 10) == 0, "timer: W goes round")

    // A blur mark is made from the picture, so it may not come back over a cover.
    let w = 60, h = 30
    if let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) {
        ctx.translateBy(x: 0, y: CGFloat(h)); ctx.scaleBy(x: 1, y: -1)
        let blur = Annotation(tool: .obfuscate, color: Palette.red, points: [.zero, CGPoint(x: 60, y: 30)], image: plain(60, 30, 1)), box = CGRect(x: 10, y: 8, width: 40, height: 14)
        AnnotationRenderer.draw([blur], over: { Covers.draw([PrivateDetail(kind: .key, text: "x", box: box)], style: .plain, in: $0) }, in: ctx)
        let p = ctx.data!.assumingMemoryBound(to: UInt8.self)
        check(p[(15 * w + 30) * 4] == 0x23 && p[(2 * w + 2) * 4] == 255, "covers: over a blur mark, never under it")
    }
}

do {
    let turn = CopyTurn(change: 5, time: 100)
    check(turn.mayCopy(change: 5, own: 4, ownTime: 90), "copy: nothing came after it")
    check(!turn.mayCopy(change: 7, own: 5, ownTime: 90), "copy: what was copied in another app stays")
    check(!turn.mayCopy(change: 6, own: 6, ownTime: 101), "copy: a newer picture of Capio stays")
    check(turn.mayCopy(change: 6, own: 6, ownTime: 99), "copy: an older picture that took longer makes place")
}

// MARK: 1.1 recording

do {
    func click(_ t: Double, _ x: CGFloat, _ y: CGFloat) -> ZoomClick { ZoomClick(time: t, point: CGPoint(x: x, y: y)) }
    let near = 1 / ZoomPath.scale, whole = ZoomPath.whole
    let none = ZoomPath(clicks: [], duration: 10)
    check(none.isEmpty && none.view(at: 4) == whole, "zoom: without clicks nothing moves")

    let one = ZoomPath(clicks: [click(3, 0.5, 0.4)], duration: 10)
    check(one.view(at: 2.5) == whole && one.view(at: 2.56).width < 1, "zoom: starts just before the click")
    let way = (1 - one.view(at: 3).width) / (1 - near)
    check(way > 0.7 && way < 0.95, "zoom: nearly there at the click, got \(way)")
    let there = one.view(at: 4.55)
    check(abs(there.width - near) < 1e-4 && abs(there.midX - 0.5) < 1e-3 && abs(there.midY - 0.4) < 1e-3, "zoom: the click in the middle, got \(there)")
    check(one.view(at: 4.5).width < near + 0.001 && one.view(at: 5).width > near + 0.05 && one.view(at: 6.4) == whole, "zoom: back after the last click")
    check(one.isStill(from: 0, to: 2.4) && one.isStill(from: 6.5, to: 10) && !one.isStill(from: 0, to: 3) && !one.isStill(from: 3.5, to: 4) && none.isStill(from: 0, to: 10), "zoom: a part without movement needs no new frames")
    let corner = ZoomPath(clicks: [click(3, 1, 0)], duration: 10).view(at: 4.5)
    check(abs(corner.maxX - 1) < 1e-4 && abs(corner.minY) < 1e-4, "zoom: a corner stays a corner, got \(corner)")
    check(ZoomPath(clicks: [click(3, 0.5, 0.5)], duration: 5).view(at: 5).width < near + 0.001, "zoom: no way back that is cut off by the end")
    check(ZoomPath(clicks: [click(0.1, 0.5, 0.5)], duration: 8).view(at: 0) == whole, "zoom: a video starts with the whole picture")
    check(ZoomPath(clicks: [click(3, 1.4, 0.5), click(-1, 0.5, 0.5), click(12, 0.5, 0.5)], duration: 10).isEmpty, "zoom: clicks from outside do not count")

    // One after the other: along, without going back in between.
    let two = ZoomPath(clicks: [click(5.1, 0.75, 0.7), click(3, 0.25, 0.3)], duration: 12)
    let between = stride(from: 4.0, through: 6.6, by: 0.05).map { two.view(at: $0) }
    check(between.allSatisfy { $0.width < near + 0.06 } && zip(between, between.dropFirst()).allSatisfy { $1.minX >= $0.minX - 1e-9 }, "zoom: stays close and moves along")
    check(two.view(at: 5.1).insetBy(dx: 0.05, dy: 0.05).contains(CGPoint(x: 0.75, y: 0.7)), "zoom: the next click is in view when it comes")
    check(ZoomPath(clicks: [click(3, 0.5, 0.5), click(4, 0.55, 0.46), click(5, 0.42, 0.55)], duration: 12).moves.count == 2, "zoom: clicks near each other leave the view alone")
    check(ZoomPath(clicks: [click(3, 0.5, 0.5), click(5.8, 0.55, 0.5)], duration: 12).moves.count == 2 && ZoomPath(clicks: [click(3, 0.5, 0.5), click(6.2, 0.55, 0.5)], duration: 12).moves.count == 4,
          "zoom: back in between only when there is time for it")
    // At once, far apart: from further away, and all the way when that is needed.
    let pair = ZoomPath(clicks: [click(3, 0.2, 0.5), click(3.2, 0.75, 0.5)], duration: 12).view(at: 4)
    check(pair.width > near + 0.1 && pair.minX < 0.2 && pair.maxX > 0.75, "zoom: two at once are both in view, got \(pair)")
    check(ZoomPath(clicks: [click(3, 0.05, 0.05), click(3.1, 0.95, 0.95)], duration: 12).isEmpty, "zoom: two corners at once need the whole picture")

    // Whatever is clicked: inside the picture, no jump, no jerk, and every click in view at its moment.
    var seed: UInt64 = 7
    func random() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 33) / Double(1 << 31) }
    var fastest = 0.0, hardest = 0.0, worst = 0.0, isInside = true, isWeighed = true
    for _ in 0..<400 {
        var t = 0.0
        let spread = random() * 2.5
        let clicks = (0..<12).map { _ -> ZoomClick in t += 0.05 + random() * spread * 2; return click(t, CGFloat(random()), CGFloat(random())) }
        let path = ZoomPath(clicks: clicks, duration: t + random() * 4)
        isWeighed = isWeighed && zip(path.moves, path.moves.dropFirst()).allSatisfy { $0.start <= $1.start }
        var before: (CGRect, Double)?
        for i in 0..<Int((t + 4) * 60) {
            let v = path.view(at: Double(i) / 60)
            isInside = isInside && v.minX >= -1e-9 && v.minY >= -1e-9 && v.maxX <= 1 + 1e-9 && v.maxY <= 1 + 1e-9 && v.width >= near - 1e-9
            if let (old, speed) = before {
                let now = Double(v.midX - old.midX) * 60
                fastest = max(fastest, abs(now))
                if i > 1 { hardest = max(hardest, abs(now - speed) * 60) }
                before = (v, now)
            } else { before = (v, 0) }
        }
        for c in clicks {
            let v = path.view(at: c.time)
            worst = max(worst, Double(max(v.minX - c.point.x, c.point.x - v.maxX, v.minY - c.point.y, c.point.y - v.maxY)))
        }
    }
    check(isInside, "zoom: never outside the picture")
    check(isWeighed, "zoom: the targets come in order")
    check(fastest < 1.5 && hardest < 12, "zoom: no jump and no jerk, got \(fastest) and \(hardest)")
    check(worst < 0.02, "zoom: a click is in view when it comes, off by \(worst)")

    // The log: on the clock of the recording, without the pause, without what is outside.
    let area = CGRect(x: 100, y: 200, width: 400, height: 200), host = { (s: Double) in CMTime(seconds: s, preferredTimescale: 600) }
    var clock = PauseTimeline(), log = ClickLog(area: area)
    log.press(at: 1002, CGPoint(x: 200, y: 350))
    log.release(at: 1002.1, CGPoint(x: 202, y: 351))
    clock.pause(at: host(1003))
    log.press(at: 1004, CGPoint(x: 300, y: 300))
    clock.resume(at: host(1005))
    log.press(at: 1006, CGPoint(x: 90, y: 300))
    log.press(at: 1007, CGPoint(x: 150, y: 250))
    log.release(at: 1008, CGPoint(x: 450, y: 250))
    log.release(at: 1009, CGPoint(x: 100, y: 200))
    check(log.clicks(on: clock, from: host(1000)) == [click(2, 0.25, 0.25), click(5, 0.125, 0.75), click(6, 0.875, 0.75)], "clicks: on the recording's clock, got \(log.clicks(on: clock, from: host(1000)))")
    check(log.clicks(on: clock, from: host(1004)).map(\.time) == [1, 2], "clicks: none from before the first frame")
}

do {
    let shift: UInt = 1 << 17, control: UInt = 1 << 18, option: UInt = 1 << 19, command: UInt = 1 << 20, function: UInt = 1 << 23, pad: UInt = 1 << 21
    func read(_ code: Int, _ typed: String, _ plain: String, _ flags: UInt = 0, _ choice: KeysChoice = .all) -> PressedKey? { PressedKey.read(code: code, typed: typed, plain: plain, flags: flags, choice: choice) }
    check(read(1, "S", "s", shift | command) == .caps(["⇧", "⌘", "S"]) && read(1, "s", "s", shift | command, .shortcuts) == .caps(["⇧", "⌘", "S"]), "keys: a shortcut, in the order of macOS")
    check(read(8, "\u{3}", "c", control, .shortcuts) == .caps(["⌃", "C"]) && read(9, "√", "v", option | command | control | shift, .shortcuts) == .caps(["⌃", "⌥", "⇧", "⌘", "V"]), "keys: every modifier")
    check(read(1, "s", "s") == .text("s") && read(1, "S", "s", shift) == .text("S") && read(19, "@", "2", option) == .text("@"), "keys: typed is text, as it comes out")
    check(read(1, "s", "s", 0, .shortcuts) == nil && read(1, "S", "s", shift, .shortcuts) == nil && read(19, "@", "2", option, .shortcuts) == nil && read(49, " ", " ", 0, .shortcuts) == nil, "keys: what is typed is no shortcut")
    for choice in [KeysChoice.off, .shortcuts] { check([(36, "\r"), (48, "\t"), (51, "\u{7F}"), (123, "\u{F702}")].allSatisfy { read($0.0, $0.1, $0.1, 0, choice) == nil }, "keys: Return, Tab, Delete and arrows are part of typing") }
    check(read(36, "\r", "\r") == .caps(["Return"]) && read(51, "\u{7F}", "\u{7F}") == .caps(["Delete"]) && read(123, "\u{F702}", "\u{F702}", function | pad) == .caps(["←"]), "keys: those without a letter have a name")
    check(read(123, "\u{F702}", "\u{F702}", function | pad | option, .shortcuts) == .caps(["⌥", "←"]) && read(48, "\u{19}", "\t", shift) == .caps(["⇧", "Tab"]) && read(36, "\r", "\r", command, .shortcuts) == .caps(["⌘", "Return"]), "keys: those with a modifier")
    check(read(53, "\u{1B}", "\u{1B}", 0, .shortcuts) == .caps(["Esc"]) && read(96, "\u{F708}", "\u{F708}", function, .shortcuts) == .caps(["F5"]), "keys: Esc and function keys are shortcuts")
    check(read(3, "f", "f", function, .shortcuts) == .caps(["fn", "F"]) && read(49, " ", " ") == .text(" ") && read(49, " ", " ", command, .shortcuts) == .caps(["⌘", "Space"]), "keys: fn, and the space bar")
    check(read(12, "a", "a", command, .shortcuts) == .caps(["⌘", "A"]) && read(41, "ñ", "ñ") == .text("ñ") && read(8, "с", "с") == .text("с"), "keys: the letters of another layout")
    check(read(14, "", "´") == nil && read(14, "", "", command) == nil && read(1, "s", "s", command, .off) == nil && read(200, "\u{F710}", "\u{F710}") == nil, "keys: nothing to show")
    check(PressedKey.joined(accent: "´", "e") == "é" && PressedKey.joined(accent: "¨", "U") == "Ü" && PressedKey.joined(accent: "~", "n") == "ñ" && PressedKey.joined(accent: "´", " ") == "´" && PressedKey.joined(accent: "´", "q") == "´q" && PressedKey.joined(accent: "§", "a") == "§a" && PressedKey.joined(accent: "´", "é") == "é", "keys: an accent and its letter")

    var pill = KeysPill()
    let undo = PressedKey.caps(["⌘", "Z"])
    pill.add(undo, at: 10)
    pill.add(undo, at: 10.4)
    pill.add(undo, at: 10.5, isHeld: true)
    pill.add(undo, at: 11)
    check(pill.items.map(\.count) == [3] && pill.items[0].press == undo, "pill: the same again is counted, a held key is one")
    for c in ["h", "i", " ", "y", "o", "u"] { pill.add(.text(c), at: 11.5) }
    check(pill.items.map(\.press) == [undo, .text("hi you")], "pill: letters grow into words, next to what was there")
    pill.clear(at: 12.9)
    check(!pill.isEmpty, "pill: still there")
    pill.clear(at: 13.01)
    check(pill.isEmpty, "pill: gone after a moment")
    pill.add(undo, at: 20)
    pill.add(undo, at: 22)
    check(pill.items.map(\.count) == [1], "pill: later is a new one")
    for i in 1...6 { pill.add(.caps(["F\(i)"]), at: 22.1) }
    check(pill.items.map(\.press) == (3...6).map { .caps(["F\($0)"]) } && Set(pill.items.map(\.id)).count == 4, "pill: only the last few")
    for _ in 0..<40 { pill.add(.text("ab"), at: 22.2) }
    check(pill.items.last?.press == .text(String(repeating: "ab", count: 12)), "pill: the end of a long text")
    check(KeysPill.scale(width: 1000, height: 700) == 1 && KeysPill.scale(width: 200, height: 100) == 0.6 && KeysPill.scale(width: 5000, height: 3000) == 1.5, "pill: grows with the area")
}

// MARK: 1.1 step guide and background

guideChecks()

print("capio-selftest with 1.1: \(checks) checks passed")
