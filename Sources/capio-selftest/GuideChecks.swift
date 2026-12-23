import CapioCore
import CoreGraphics
import Foundation
import PDFKit

/// The step guide: what is in the picture of a click, its words, the arrow, and the page in all its forms.
func guideChecks() {
    labelChecks()
    areaChecks()
    arrowChecks()
    pageChecks()
    sheetChecks()
    privacyChecks()
    backgroundChecks()
}

private func words(_ all: [(String, CGFloat, CGFloat)], y: CGFloat = 10, height: CGFloat = 14) -> TextLine {
    TextLine(all.map { TextWord($0.0, CGRect(x: $0.1, y: y, width: $0.2, height: height)) })
}

private func labelChecks() {
    let bar = words([("Bikes", 0, 34), ("Workshop", 60, 62), ("Visit", 150, 30)]), button = words([("Add", 20, 26), ("to", 50, 14), ("cart", 68, 28)], y: 60)
    let at = { (x: CGFloat, y: CGFloat) in StepLabel.at(CGPoint(x: x, y: y), in: [bar, button])?.text }
    check(at(80, 16) == "Workshop" && at(160, 18) == "Visit", "guide: one item of a row, got \(at(80, 16) ?? "nothing")")
    check(at(60, 66) == "Add to cart" && at(115, 80) == "Add to cart", "guide: all the words of a button, also next to them")
    check(at(300, 66) == nil && at(60, 120) == nil, "guide: nothing where no words are")
    let long = words((0..<12).map { ("lengthy", CGFloat($0) * 50, 46) })
    check(StepLabel.at(CGPoint(x: 100, y: 16), in: [long]) == nil, "guide: a sentence is not the name of a button")
    check(StepPress.click.title("Save") == "Click “Save”" && StepPress.double.title(nil) == "Double click here" && StepPress.right.title("Costa 3") == "Right click “Costa 3”", "guide: titles")
    for (from, to) in [("+ New", "New"), ("Save As...", "Save As…"), ("File ›", "File"), ("€ 890", "€ 890"), ("• •", nil), ("Colour (dark)", "Colour (dark)")] as [(String, String?)] {
        check(StepLabel.clean(from) == to, "guide: \(from) becomes \(StepLabel.clean(from) ?? "nothing")")
    }
}

private func areaChecks() {
    let screen = CGRect(x: 0, y: 0, width: 1440, height: 900), shop = StepWindow(app: 1, layer: 0, frame: CGRect(x: 72, y: 78, width: 800, height: 590))
    let chat = StepWindow(app: 2, layer: 0, frame: CGRect(x: 700, y: 306, width: 352, height: 480)), bar = StepWindow(app: 9, layer: 24, frame: CGRect(x: 0, y: 0, width: 1440, height: 32))
    let find = { (p: CGPoint, w: [StepWindow]) in StepArea.find(at: p, windows: w, screen: screen) }
    check(find(CGPoint(x: 300, y: 300), [bar, chat, shop]).rect == shop.frame, "guide: the window that was clicked")
    check(find(CGPoint(x: 750, y: 400), [bar, chat, shop]).rect == chat.frame, "guide: the one on top where two lie over each other")
    let menu = StepWindow(app: 1, layer: 101, frame: CGRect(x: 800, y: 500, width: 220, height: 260)), menuHit = find(CGPoint(x: 900, y: 700), [menu, bar, shop, chat])
    check(menuHit.rect == shop.frame.union(menu.frame) && menuHit.window == shop.frame, "guide: a menu with the window it hangs over")
    check(find(CGPoint(x: 200, y: 200), [menu, bar, shop]).rect == shop.frame.union(menu.frame), "guide: a menu that is open while the window is clicked")
    check(find(CGPoint(x: 200, y: 200), [StepWindow(app: 2, layer: 101, frame: menu.frame), shop]).rect == shop.frame, "guide: not the menu of another app")
    let sheet = StepWindow(app: 1, layer: 0, frame: CGRect(x: 250, y: 200, width: 420, height: 220))
    check(find(CGPoint(x: 300, y: 300), [sheet, shop]).rect == shop.frame, "guide: a dialog with the window behind it")
    check(find(CGPoint(x: 300, y: 300), [StepWindow(app: 2, layer: 0, frame: sheet.frame), shop]).rect == sheet.frame, "guide: a small window of another app stands alone")
    let none = find(CGPoint(x: 100, y: 10), [bar, shop])
    check(none.rect == CGRect(x: 0, y: 0, width: 900, height: 560) && none.window == nil, "guide: round the click in the menu bar, got \(none.rect)")
    check(find(CGPoint(x: 300, y: 300), [StepWindow(app: 5, layer: 25, frame: screen), shop]).rect == shop.frame, "guide: a dimmer over the whole screen is not clicked")
    let wide = StepWindow(app: 1, layer: 0, frame: CGRect(x: 1200, y: 100, width: 600, height: 400))
    check(find(CGPoint(x: 1300, y: 200), [wide]).rect == CGRect(x: 1200, y: 100, width: 240, height: 400), "guide: only what is on this screen")
    let large = CGSize(width: 1400, height: 860)
    check(StepCrop.part(of: large, at: CGPoint(x: 1390, y: 5), whole: false) == CGRect(x: 400, y: 0, width: 1000, height: 640), "guide: a close up stays inside")
    check(StepCrop.part(of: large, at: .zero, whole: true) == CGRect(origin: .zero, size: large) && !StepCrop.isLarge(CGSize(width: 1000, height: 700)), "guide: the whole window")
    check(StepCrop.part(of: CGSize(width: 390, height: 844), at: CGPoint(x: 100, y: 800), whole: false) == CGRect(x: 0, y: 204, width: 390, height: 640), "guide: a narrow window keeps its width")
}

private func arrowChecks() {
    let area = CGRect(x: 76, y: 60, width: 728, height: 480)
    for p in [CGPoint(x: 80, y: 62), CGPoint(x: 800, y: 536), CGPoint(x: 440, y: 300), CGPoint(x: 90, y: 530), CGPoint(x: 790, y: 70)] {
        let a = StepArrow.place(click: p, label: nil, in: area), away = hypot(a.tip.x - p.x, a.tip.y - p.y)
        check(area.insetBy(dx: 20, dy: 20).contains(a.badge) && abs(away - 14) < 0.01, "guide: the number stays in the picture, \(a) for \(p)")
        check(hypot(a.tail.x - a.tip.x, a.tail.y - a.tip.y) >= 12, "guide: an arrow can be seen for \(p)")
    }
    check(StepArrow.place(click: CGPoint(x: 100, y: 100), label: nil, in: area).badge.x > 100 && StepArrow.place(click: CGPoint(x: 780, y: 520), label: nil, in: area).badge.y < 520, "guide: from the side with most room")
    let label = CGRect(x: 380, y: 292, width: 120, height: 16), a = StepArrow.place(click: CGPoint(x: 440, y: 300), label: label, in: area)
    check(!label.contains(a.tip), "guide: the tip stays off the words")
    // Something to read right under the click on the right: the arrow comes from elsewhere.
    if let ctx = CGContext(data: nil, width: 800, height: 600, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) {
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: 800, height: 600))
        ctx.setFillColor(CGColor(gray: 0, alpha: 1))
        for x in stride(from: 410, to: 560, by: 8) { ctx.fill(CGRect(x: x, y: 160, width: 4, height: 120)) }
        let busy = ctx.makeImage().map { StepArrow.busy(in: $0, scale: 2, at: CGPoint(x: 200, y: 150)) } ?? []
        let calm = StepArrow.place(click: CGPoint(x: 200, y: 150), label: nil, in: CGRect(x: 0, y: 0, width: 400, height: 300), busy: busy)
        check(busy.count == 8 && busy[0] > 0.3 && busy[3] == 0 && !(calm.badge.x > 200 && calm.badge.y > 150), "guide: not over what is there, \(busy)")
    }
    let tiny = StepArrow.place(click: CGPoint(x: 20, y: 10), label: nil, in: CGRect(x: 0, y: 0, width: 60, height: 30))
    check(tiny.badge.x.isFinite && tiny.badge.y.isFinite && StepArrow.place(click: .zero, label: nil, in: .zero).tip.x.isFinite, "guide: a very small picture")
}

private func step(_ n: Int, _ title: String = "Click “Save”", note: String = "", size: CGSize = CGSize(width: 1000, height: 640)) -> StepItem {
    StepItem(number: n, title: title, note: note, picture: size, click: CGPoint(x: size.width / 2, y: size.height / 2))
}

private func pageChecks() {
    let plain = StepPage.block(step(1)), noted = StepPage.block(step(1, note: "One line")), long = StepPage.block(step(1, String(repeating: "Click the button ", count: 12)))
    check(plain.picture.width == StepPage.column && abs(plain.picture.height - StepPage.column * 0.64) <= 1, "guide: a close up fills the column")
    check(noted.height == plain.height + StepText.note.lineHeight + 5, "guide: a note takes its own room")
    check(long.title.height >= 3 * StepText.title.lineHeight && long.picture.minY > long.title.maxY, "guide: a long title wraps, the picture goes down")
    check(StepText.title.height(String(repeating: "x", count: 200), width: 300) > StepText.title.lineHeight, "guide: a word without end wraps too")
    check(StepText.note.height("a\n\nb", width: 300) == 3 * StepText.note.lineHeight, "guide: an empty line is a line")
    let small = StepPage.block(step(1, size: CGSize(width: 420, height: 180)))
    check(small.picture.size == CGSize(width: 420, height: 180) && small.zoom == 1, "guide: a small window is not blown up")
    check(StepPage.block(step(1, size: CGSize(width: 390, height: 1400))).picture.height <= 700, "guide: a tall window fits")
    let two = [step(1), step(2)]
    check(StepPage.height("", two) < StepPage.height("How to", two), "guide: no name, no room for it")
    check(StepPage.scale(height: 10_000) == 2 && StepPage.scale(height: 29_000) == 1 && StepPage.scale(height: 31_000) == nil, "guide: a picture has a limit")
    guard let made = StepPage.image(head: "How to", steps: two, accent: Palette.indigo, picture: { _ in nil }) else { check(false, "guide: no picture"); return }
    check(made.image.width == 1720 && made.image.height == Int((StepPage.height("How to", two) * 2).rounded()), "guide: the picture has the size of the page")
    let taken = { (s: String) in s == "How to.pdf" }
    check(StepPage.fileName("How to", date: Date(), isTaken: taken) == "How to (2).pdf" && StepPage.fileName("../a/b:c", date: Date(), isTaken: { _ in false }) == " a b c.pdf".trimmingCharacters(in: .whitespaces),
          "guide: a name for the file, got \(StepPage.fileName("../a/b:c", date: Date(), isTaken: { _ in false }))")
    check(StepPage.fileName(" ", date: Date(), isTaken: { _ in false }).hasPrefix("Step guide 2"), "guide: without a name it is the date")
}

private func sheetChecks() {
    for n in [1, 2, 3, 7, 20] {
        let steps = (1...n).map { step($0, note: $0 % 3 == 0 ? "A note" : "") }, all = StepPage.sheets(head: "How to", steps: steps)
        check(all.flatMap { Array($0.steps) } == Array(0..<n), "guide: every step is on one sheet, \(n)")
        check(all.allSatisfy { $0.squeeze >= 0.72 && $0.zoom == 1 } && all.count <= n / 2 + 1, "guide: two steps on a sheet, \(n) on \(all.count)")
    }
    let endless = StepPage.sheets(head: "", steps: [step(1), step(2, note: String(repeating: "word ", count: 1_500)), step(3)])
    check(endless.count >= 2 && endless.contains { $0.zoom < 1 }, "guide: a step longer than a sheet gets smaller")
    let steps = [step(1), step(2, "Click “Add to cart”", note: "It is at the bottom"), step(3)]
    guard let data = StepPage.pdf(head: "Buy a bike", steps: steps, accent: Palette.indigo, picture: { _ in nil }), let doc = PDFDocument(data: data) else { check(false, "guide: no PDF"); return }
    let text = (doc.string ?? "").replacingOccurrences(of: "\n", with: " ")
    check(doc.pageCount == 2 && ["Buy a bike", "Add to cart", "It is at the bottom", "1 / 2"].allSatisfy(text.contains), "guide: words stay words in the PDF, got \(text)")
    check(abs((doc.page(at: 0)?.bounds(for: .mediaBox).width ?? 0) - 595.28) < 1, "guide: A4")
}

private func privacyChecks() {
    let mail = PrivateDetail(kind: .email, text: "ana@velonorte.test", box: CGRect(x: 40, y: 20, width: 100, height: 14))
    check(StepPrivacy.masked("Click “ana@velonorte.test”", covered: [], isAutomatic: true) == "Click “Email”", "guide: nothing private in a title")
    check(StepPrivacy.masked("Mail Ana@velonorte.test or info@shop.test", covered: [mail], isAutomatic: false) == "Mail Email or info@shop.test", "guide: in typed words only what is covered")
    // Red where the words are: with the cover none of it is left, wherever the picture is cut.
    let w = 300, h = 120, space = CGColorSpace(name: CGColorSpace.sRGB)!
    guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return }
    ctx.setFillColor(CGColor(gray: 1, alpha: 1))
    ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
    ctx.setFillColor(CGColor(srgbRed: 1, green: 0, blue: 0, alpha: 1))
    ctx.fill(CGRect(x: 80, y: h - 40 - 28, width: 200, height: 28)) // twice as dense as the points
    guard let image = ctx.makeImage() else { return }
    func reds(_ i: CGImage) -> Int {
        guard let c = CGContext(data: nil, width: i.width, height: i.height, bitsPerComponent: 8, bytesPerRow: i.width * 4, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return -1 }
        c.draw(i, in: CGRect(x: 0, y: 0, width: i.width, height: i.height))
        let p = c.data!.assumingMemoryBound(to: UInt8.self)
        return (0..<i.width * i.height).filter { p[$0 * 4] > 200 && p[$0 * 4 + 1] < 90 && p[$0 * 4 + 2] < 90 }.count
    }
    let size = CGSize(width: 150, height: 60)
    for part in [CGRect(origin: .zero, size: size), CGRect(x: 60, y: 10, width: 50, height: 40)] {
        for pixels in [1_480, 70] {
            for style in CoverChoice.allCases {
                let open = StepPage.shot(image, size: size, part: part, covers: [], style: style, pixels: pixels), shut = StepPage.shot(image, size: size, part: part, covers: [mail], style: style, pixels: pixels)
                check(open.map(reds) ?? 0 > 0 && shut.map(reds) == 0, "guide: the cover is in the pixels of \(part) at \(pixels)")
            }
        }
    }
}

/// A picture on a background: sizes, every pixel kept, and see through edges left alone.
private func backgroundChecks() {
    let size = CGSize(width: 800, height: 600), style = BackgroundChoice(fill: .sea, space: 0.1, corners: 0.03)
    let plain = BackgroundLayout(picture: size, style: style, isCut: false)
    check(plain.size == CGSize(width: 920, height: 720) && plain.picture == CGRect(x: 60, y: 60, width: 800, height: 600) && plain.corner == 18, "background: the same edge on every side, got \(plain.size)")
    check(plain.shadows.count == 2 && plain.shadows.allSatisfy { $0.down + $0.blur < 60 * 1.3 }, "background: the shadow fits in the edge")
    check(BackgroundLayout(picture: size, style: style, isCut: true).shadows.isEmpty && BackgroundLayout(picture: size, style: style, isCut: true).corner == 0, "background: a cut out window keeps its own corners and shadow")
    check(BackgroundLayout(picture: CGSize(width: 800, height: 400), whole: CGSize(width: 800, height: 5_000), style: style, isCut: false).picture.minX == 80, "background: a part of a long picture gets the edge of all of it")
    let odd = BackgroundChoice(fill: .own, space: 9, corners: -.infinity)
    check(odd.space == 0.28 && odd.corners == 0.022 && BackgroundChoice(data: style.data) == style, "background: a style is remembered, and never out of range")
    check(BackgroundChoice(data: Data("{\"fill\":\"plaid\"}".utf8)) == nil && BackgroundChoice(data: nil) == nil, "background: what is no style is none")

    guard let square = dots(120, 80, clear: 0), let cut = dots(120, 80, clear: 12) else { check(false, "background: no picture"); return }
    check(!BackgroundPainter.isCut(square) && BackgroundPainter.isCut(cut), "background: see through edges are seen")
    for (image, name) in [(square, "a full"), (cut, "a cut out")] {
        for fill in BackgroundFill.allCases {
            guard let out = BackgroundPainter.render(image, scale: 2, style: BackgroundChoice(fill: fill)), let was = bytes(image), let now = bytes(out) else { check(false, "background: \(fill) does not draw"); continue }
            let at = (out.width - image.width) / 2
            check(out.width > image.width && out.width - image.width == out.height - image.height, "background: \(fill) round \(name) picture")
            // Away from the corners every pixel is what it was.
            let same = (20..<60).allSatisfy { y in (20..<100).allSatisfy { x in (0..<3).allSatisfy { was[(y * image.width + x) * 4 + $0] == now[((y + at) * out.width + x + at) * 4 + $0] } } }
            check(same, "background: \(fill) changes no pixel of \(name) picture")
            check(stride(from: 3, to: now.count, by: 4).allSatisfy { now[$0] == 255 }, "background: \(fill) has no holes round \(name) picture")
        }
    }
    // Its own colour: the bike on a white page, not the grey of all of it together.
    for (part, name, isRight) in [(CGColor(srgbRed: 0.89, green: 0.34, blue: 0.18, alpha: 1), "orange", { (c: RGBA) in c.r > c.b + 0.2 }),
                                  (CGColor(gray: 0.2, alpha: 1), "grey", { (c: RGBA) in abs(c.r - c.b) < 0.15 })] as [(CGColor, String, (RGBA) -> Bool)] {
        guard let ctx = CGContext(data: nil, width: 200, height: 160, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return }
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: 200, height: 160))
        ctx.setFillColor(part)
        ctx.fill(CGRect(x: 60, y: 60, width: 50, height: 30))
        guard let p = ctx.makeImage().flatMap({ BackgroundPainter.swatch(.own, of: $0, size: CGSize(width: 40, height: 30)) }).flatMap(bytes) else { check(false, "background: no \(name)"); return }
        let at = (15 * 40 + 20) * 4, c = RGBA(r: CGFloat(p[at]) / 255, g: CGFloat(p[at + 1]) / 255, b: CGFloat(p[at + 2]) / 255)
        check(isRight(c), "background: from a white page with \(name) on it, got \(c.hexText)")
    }
}

/// A picture where every pixel is another colour; `clear` pixels of its edge are see through.
private func dots(_ w: Int, _ h: Int, clear: Int) -> CGImage? {
    var p = [UInt8](repeating: 0, count: w * h * 4)
    for y in 0..<h { for x in 0..<w where min(x, y, w - 1 - x, h - 1 - y) >= clear {
        p.replaceSubrange((y * w + x) * 4..<(y * w + x) * 4 + 4, with: [UInt8(x * 2), UInt8(y * 3), UInt8((x + y) % 256), 255])
    } }
    return CGDataProvider(data: Data(p) as CFData).flatMap {
        CGImage(width: w, height: h, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue), provider: $0, decode: nil, shouldInterpolate: false, intent: .defaultIntent)
    }
}

private func bytes(_ i: CGImage) -> [UInt8]? {
    var p = [UInt8](repeating: 0, count: i.width * i.height * 4)
    return p.withUnsafeMutableBytes { b in
        guard let c = CGContext(data: b.baseAddress, width: i.width, height: i.height, bitsPerComponent: 8, bytesPerRow: i.width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        c.draw(i, in: CGRect(x: 0, y: 0, width: i.width, height: i.height))
        return Array(b)
    }
}
