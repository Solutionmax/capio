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
check(SelectionMath.barOrigin(selection: sel, barSize: CGSize(width: 300, height: 44), bounds: screen).y == 216, "bar goes under the selection")
check(SelectionMath.barOrigin(selection: CGRect(x: 0, y: 500, width: 1000, height: 100), barSize: CGSize(width: 300, height: 44), bounds: screen).y == 440, "bar goes above when there is no room below")
check(SelectionMath.barOrigin(selection: screen, barSize: CGSize(width: 300, height: 44), bounds: screen).y == 540, "bar goes inside for a full screen selection")
check(BarLayout.slots(width: 600) == [0, 160, 370, 424, 476, 552], "bar: size left, wide Screenshot, small video and GIF, settings right")
check(BarLayout.slots(width: 1000)[1] == 346, "the capture group is centred under a wide selection")
check(BarLayout.width(for: CGRect(x: 0, y: 0, width: 120, height: 80), in: screen) == BarLayout.minWidth, "bar keeps a minimum width under a small selection")
check(BarLayout.width(for: sel.insetBy(dx: -200, dy: 0), in: screen) == 600, "bar is as wide as the selection")
check(BarLayout.width(for: screen, in: screen) == screen.width - 28, "bar stays on screen for a full screen selection")
let narrow = BarLayout.slots(width: BarLayout.minWidth)
check(narrow[0] + BarLayout.label < narrow[1] && narrow[4] + BarLayout.ghost <= narrow[5], "nothing overlaps at the minimum width")
check(Palette.indigo.luminance < 0.5 && Palette.red.luminance < 0.5 && Palette.yellow.luminance > 0.5 && Palette.green.luminance > 0.5, "text halo: light under indigo and red, dark under yellow and green")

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

let stripSize = CGSize(width: 430, height: 40)
// The buttons and the drawing tools never cover each other, wherever the selection is (MacBook screen from above, real sizes).
let barHeight = BarLayout.prime + 2 * BarLayout.pad
let realStrip = CGSize(width: 430, height: 40)
var clashes: [CGRect] = []
for y in stride(from: 0, through: 960, by: 20) { for h in [20, 60, 120, 300, 600, 982] where CGFloat(y + h) <= macBook.maxY {
    for x in [0, 300, 900] { for w in [40, 400, 1512] where CGFloat(x + w) <= macBook.maxX {
        let s = CGRect(x: x, y: y, width: w, height: h)
        let barW = BarLayout.width(for: s, in: macBook) + 2 * BarLayout.pad
        let t = SelectionMath.tools(selection: s, barSize: CGSize(width: barW, height: barHeight), stripSize: realStrip, bounds: macBook)
        let bar = CGRect(origin: t.bar, size: CGSize(width: barW, height: barHeight))
        let strip = CGRect(origin: t.strip, size: realStrip)
        if bar.intersects(strip) || !macBook.contains(bar) || !macBook.contains(strip) { clashes.append(s) }
    } }
} }
if let c = clashes.first { print("clash example: \(c), \(clashes.count) in total") }
check(clashes.isEmpty, "buttons and drawing tools never overlap and stay on screen")
check(SelectionMath.stripOrigin(selection: CGRect(x: 244, y: 166, width: 524, height: 274), stripSize: stripSize, bounds: screen) == CGPoint(x: 244, y: 116), "tool strip sits above the left edge")
check(SelectionMath.stripOrigin(selection: CGRect(x: 330, y: 230, width: 300, height: 140), stripSize: stripSize, bounds: screen) == CGPoint(x: 265, y: 180), "tool strip is centred on a narrow selection")
check(SelectionMath.stripOrigin(selection: CGRect(x: 0, y: 20, width: 1000, height: 500), stripSize: stripSize, bounds: screen) == CGPoint(x: 8, y: 30), "tool strip moves inside without room above")
check(SelectionMath.stripOrigin(selection: CGRect(x: 900, y: 300, width: 100, height: 100), stripSize: stripSize, bounds: screen).x == 562, "tool strip stays on screen")

// MARK: annotations
check(Tool.forKey("O") == .obfuscate && Tool.forKey("x") == nil, "letter shortcuts")
check(!Annotation(tool: .arrow, color: Palette.indigo, points: [.zero, CGPoint(x: 3, y: 3)]).isMeaningful, "a click is no arrow")
check(Annotation(tool: .arrow, color: Palette.indigo, points: [.zero, CGPoint(x: 30, y: 0)]).isMeaningful, "a drag is an arrow")
check(!Annotation(tool: .text, color: Palette.indigo, points: [.zero], text: "  ").isMeaningful, "blank text is dropped")
let arrow = AnnotationRenderer.arrowPath(from: CGPoint(x: 10, y: 10), to: CGPoint(x: 110, y: 10))
check(arrow.contains(CGPoint(x: 108, y: 10)) && !arrow.contains(CGPoint(x: 115, y: 10)), "arrow tip ends at the target")
check(arrow.contains(CGPoint(x: 90, y: 16)) && !arrow.contains(CGPoint(x: 50, y: 18)), "head is wide, shaft is thin")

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
let ring = pixel(ctx, 150, 13)
check(ring.0 > 200 && ring.1 > 200, "number has a white ring (got \(ring))")
let dot = pixel(ctx, 142, 25)
check(dot.2 > 200 && dot.0 < 140, "number disc is indigo (got \(dot))")
let digitWhite = (-5...5).contains { dx in (-5...5).contains { dy in let q = pixel(ctx, 150 + dx, 25 + dy); return q.0 > 230 && q.1 > 230 && q.2 > 230 } }
check(digitWhite, "number shows a white digit inside the disc")
check(AnnotationRenderer.textBounds("This amount is wrong", at: CGPoint(x: 5, y: 5)).width > 150, "text has a measurable width")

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
check(Set(ShortcutAction.allCases.map(\.id)).count == 6 && Set(ShortcutAction.allCases.map { $0.standard.keyCode }).count == 6, "six actions, six different standard keys")
check(ShortcutAction.captures.map(\.id) == [1, 2, 3, 4, 5] && !ShortcutAction.captures.contains(.clipboard) && ShortcutAction.clipboard.standard.display == "⇧⌘V",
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
    check(clip("x").detail(now: now, calendar: utc) == "Mail · 14:40" && shot.detail(now: now, calendar: utc) == "Capio · 149 KB · 14:39", "clipboard: app and time, with the size for a picture")
    check(ClipRules.footer(count: 42, days: 30) == "42 items · 30 days" && ClipRules.footer(count: 1, days: 1) == "1 item · 1 day" && ClipRules.footer(count: 3, days: 0) == "3 items", "clipboard: the footer")

    let visible = CGRect(x: 0, y: 0, width: 1440, height: 875), size = CGSize(width: 356, height: 456)
    check(ClipRules.origin(mouse: CGPoint(x: 400, y: 700), size: size, visible: visible) == CGPoint(x: 400, y: 244), "clipboard: the list hangs from the mouse")
    check(ClipRules.origin(mouse: CGPoint(x: 1400, y: 100), size: size, visible: visible) == CGPoint(x: 1084, y: 0), "clipboard: near the right and bottom edge the list stays on screen")
    check(ClipRules.origin(mouse: CGPoint(x: -50, y: 2000), size: size, visible: visible) == CGPoint(x: 0, y: 419), "clipboard: a mouse off this screen still gives a place on it")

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
        let secret = (digest: "abc", at: now)
        check(ClipRules.isSecretEcho("abc", of: secret, now: now.addingTimeInterval(1)) && !ClipRules.isSecretEcho("abc", of: secret, now: now.addingTimeInterval(ClipRules.secretEcho + 0.1))
              && !ClipRules.isSecretEcho("other", of: secret, now: now) && !ClipRules.isSecretEcho(nil, of: secret, now: now) && !ClipRules.isSecretEcho("abc", of: nil, now: now),
              "clipboard: a skipped password is skipped again for three seconds, after that the same text is an ordinary copy")
    } catch {
        check(false, "clipboard store: \(error)")
    }
}

print("capio-selftest with 0.9.5: \(checks) checks passed")
