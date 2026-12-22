import CoreGraphics
import Foundation

/// Puts the parts of a scrolling page together into one long picture. Every part is a picture of the same area; how far
/// the page moved between two parts is measured from the pictures themselves, so it does not matter who scrolled or how far.
/// A bar that stays at the top is kept once, one that stays at the bottom moves along to the end.
public final class PageStitcher {
    public enum Step: Equatable, Sendable {
        /// The first part.
        case first
        /// The page moved this many pixels and the picture grew by them.
        case added(Int)
        /// Nothing moved: the end of the page, or nobody scrolled.
        case still
        /// Nothing to see before and after: an empty part of the page, or its empty end. The rows are added once something comes.
        case empty
        /// No overlap with the part before: scrolled too far, or the page changed. The part is not used.
        case lost
        /// The picture is as long as it may get.
        case full
    }

    /// Longer than this gets no app to open it; it is also about 170 MB of pixels at 1440 wide.
    public static let maxHeight = 30_000
    static let columns = 48
    /// Two rows are the same when their columns differ less than this on average (0 to 255): room for text smoothing.
    static let tolerance = 5
    /// The share of the detail in the overlap that has to match. Below 1 so a playing video or a blinking caret is no problem.
    static let needed = 0.72
    /// From this share on a place is compared with the others: the right one with something that moves on it has to win from a
    /// wrong one, also when it is not good enough then.
    static let likely = 0.5
    /// Places in a list look the same in those columns, so they are compared dot by dot, in this many strips.
    static let strips = 40
    /// Fewer dots than this in a strip are nothing.
    static let speck = 3

    /// Rows of the picture in memory of their own. An empty part is one row, drawn over the whole `height`.
    private struct Strip {
        var image: CGImage
        let height: Int
        /// The same for the preview, made once.
        let small: CGImage
    }

    private var strips: [Strip] = []
    /// Rows of the right edge without the scroll bar, drawn over the strips. `y` in the whole picture.
    private var patches: [(y: Int, image: CGImage)] = []
    /// The right edge of the last part in the picture as the picture has it, and that part.
    private var edge: (edge: PageEdge, rows: Rows)?
    private var dark = 0
    private var last: Rows?
    /// The rows that stay at the top and the bottom, as far as known: the fewest that stood still while the page moved.
    private var bars: (head: Int, foot: Int)?
    /// How many rows of a part are bars that do not scroll along.
    public var still: Int { bars.map { $0.head + $0.foot } ?? 0 }
    /// Scrolled through an empty part, not in the picture yet.
    private var gap = 0
    public private(set) var height = 0
    public private(set) var width = 0
    public private(set) var parts = 0
    private let limit: Int
    /// This many rows at the bottom of a part give way to the next part, which has them too: a window has round corners there.
    private let margin: Int
    /// The width of the preview.
    public static let previewWidth = 300

    public init(maxHeight: Int = PageStitcher.maxHeight, margin: Int = 0) { limit = maxHeight; self.margin = margin }

    /// `expected`: how far the page was asked to scroll, in pixels. Only decides between places that look the same, unless
    /// `isExact` (Capio did the scrolling itself): then it also says how far an empty part went by, where there is nothing to measure.
    public func add(_ image: CGImage, expected: Int? = nil, isExact: Bool = false) -> Step {
        guard let rows = Rows(image) else { return .lost }
        guard let before = last else {
            guard let strip = Self.strip(image, rows: 0..<image.height) else { return .lost }
            last = rows; width = image.width; height = image.height; parts = 1
            strips = [strip]
            edge = PageEdge(image).map { ($0, rows) }
            return .first
        }
        guard image.width == width, rows.count == before.count else { return .lost }
        if isExact, let expected, let step = addEmpty(image, rows, before, by: expected) { return step }
        switch Self.shift(from: before, to: rows, expected: expected, isExact: isExact) {
        case .still:
            // The same place once more, maybe without the scroll bar.
            if gap == 0 { heal(image, rows, by: 0, from: rows.count) }
            return .still
        case .lost: return afterEmpty(image, rows, before, expected: expected)
        case .moved(let by, let head, let foot):
            bars = bars.map { (min($0.head, head), min($0.foot, foot)) } ?? (head, foot)
            return append(image, rows, by: by, foot: max(foot, min(margin, rows.count - head - by)), empty: nil)
        }
    }

    /// Nothing in the overlap to measure with: the page moved as far as it was asked to. Nil when there is something.
    private func addEmpty(_ image: CGImage, _ rows: Rows, _ before: Rows, by: Int) -> Step? {
        let head = bars?.head ?? 0, end = rows.count - max(bars?.foot ?? 0, margin)
        let top = head == 0 ? 0 : head + 1 // the lower side of the bar is no part of the page
        guard by > 0, top + by < end, before.isEmpty(head + by..<end), rows.isEmpty(top..<end - by),
              abs(Int(before.grey[(end - 1) * Self.columns]) - Int(rows.grey[(end - by - 1) * Self.columns])) <= Self.tolerance else { return nil }
        if before.isEmpty(top..<end), rows.isEmpty(top..<end) {
            gap += by
            last = rows
            return .empty
        }
        return append(image, rows, by: gap + by, foot: rows.count - end, empty: head..<end - by)
    }

    /// The part before was all empty and now something comes up from below. Nothing tells how far that was, only that it was at
    /// least up to there: the empty part may get too short, but the page goes on.
    private func afterEmpty(_ image: CGImage, _ rows: Rows, _ before: Rows, expected: Int?) -> Step {
        let head = bars?.head ?? 0, end = rows.count - max(bars?.foot ?? 0, margin), top = head == 0 ? 0 : head + 1
        guard top < end, before.isEmpty(top..<end), let first = (top..<end).first(where: { !rows.isEmpty($0..<$0 + 1) }), first > top + 24 else { return .lost }
        return append(image, rows, by: gap + max(expected ?? 0, end - first), foot: rows.count - end, empty: head..<first)
    }

    /// The bar at the bottom goes from the end of the picture to the end of the new part, which has it too.
    /// `empty`: the rows of the new part with nothing in them. When more went by than it shows, the rows between are like those.
    private func append(_ image: CGImage, _ rows: Rows, by: Int, foot: Int, empty: Range<Int>?) -> Step {
        let room = limit - height
        guard room > 0 else { return .full }
        let end = rows.count - foot, from = max(end - by, empty?.lowerBound ?? 0), missing = by - (end - from)
        guard let new = Self.strip(image, rows: from..<rows.count) else { return .lost }
        dropLast(foot)
        // A row without the scroll bar, or it would become a line as long as the empty part.
        let side = missing > 0 ? PageEdge(image) : nil
        let plain = side.flatMap { s in empty?.min { s.rough($0) < s.rough($1) } } ?? from
        if missing > 0, let blank = Self.strip(image, rows: plain..<plain + 1, height: missing) {
            strips.append(blank)
            height += missing
        }
        strips.append(new)
        height += new.height
        parts += 1
        gap = 0
        last = rows
        heal(image, rows, by: by, from: from)
        return by >= room ? .full : .added(by)
    }

    /// The part that was just looked at is in the picture from row `from`. Where it or the part before it has the scroll bar and the
    /// other has not, the picture gets the other.
    private func heal(_ image: CGImage, _ rows: Rows, by: Int, from: Int) {
        guard let new = PageEdge(image) else { return }
        guard let old = edge else { edge = (new, rows); return }
        let head = parts > 1 ? min(bars?.head ?? 0, from) : 0
        let same = (head..<max(head, rows.count - by)).filter { rows.isSame($0, as: old.rows, $0 + by) }
        let (best, other) = new.merged(with: old.edge, by: by, from: from, head: head, rows: same, dark: &dark)
        edge = (best, rows)
        for r in other { if let i = best.image(r) { patches.append((height - rows.count + r.lowerBound, i)) } }
    }

    private func dropLast(_ count: Int) {
        var left = count
        while left > 0, let s = strips.popLast() {
            let take = min(left, s.height)
            if take < s.height, s.image.height == s.height, let rest = Self.strip(s.image, rows: 0..<(s.height - take)) { strips.append(rest) }
            left -= take
            height -= take
        }
        patches = patches.compactMap { p in
            let stays = min(p.image.height, height - p.y)
            guard stays > 0 else { return nil }
            return p.image.cropping(to: CGRect(x: 0, y: 0, width: p.image.width, height: stays)).map { (p.y, $0) }
        }
    }

    /// A copy of these rows. Cutting them out would keep the whole part in memory, and so would every part of a long page.
    private static func strip(_ image: CGImage, rows: Range<Int>, height: Int? = nil) -> Strip? {
        guard !rows.isEmpty, let cut = image.cropping(to: CGRect(x: 0, y: rows.lowerBound, width: image.width, height: rows.count)),
              let own = draw(cut, width: image.width, height: rows.count) else { return nil }
        let high = height ?? rows.count, k = min(1, Double(previewWidth) / Double(image.width))
        guard let small = draw(own, width: max(1, Int(Double(image.width) * k)), height: max(1, Int((Double(rows.count) * k).rounded()))) else { return nil }
        return Strip(image: own, height: high, small: small)
    }

    private static func context(like image: CGImage, width: Int, height: Int) -> CGContext? {
        let space = image.colorSpace.flatMap { $0.model == .rgb ? $0 : nil } ?? CGColorSpace(name: CGColorSpace.sRGB)!
        return CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
    }

    private static func draw(_ image: CGImage, width: Int, height: Int) -> CGImage? {
        guard let ctx = context(like: image, width: width, height: height) else { return nil }
        ctx.interpolationQuality = width == image.width ? .none : .medium
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        return ctx.makeImage()
    }

    /// Everything so far as one picture. `maxPixelWidth` gives a small one, quickly up to `previewWidth`. `isLast`: nothing more is
    /// added, so every strip goes as soon as it is drawn and a long page is not in memory twice. Small ones can still be made.
    public func picture(maxPixelWidth: Int? = nil, isLast: Bool = false) -> CGImage? {
        guard width > 0, height > 0 else { return nil }
        let k = maxPixelWidth.map { min(1, CGFloat($0) / CGFloat(width)) } ?? 1
        let w = max(1, Int((CGFloat(width) * k).rounded())), h = max(1, Int((CGFloat(height) * k).rounded()))
        guard let ctx = Self.context(like: strips[0].image, width: w, height: h) else { return nil }
        ctx.interpolationQuality = k < 1 ? .medium : .none
        var y = 0
        for i in strips.indices { // not over a copy, that would keep them all
            let s = strips[i]
            ctx.draw(w <= Self.previewWidth ? s.small : s.image, in: CGRect(x: 0, y: CGFloat(h) - CGFloat(y + s.height) * k, width: CGFloat(w), height: CGFloat(s.height) * k))
            y += s.height
            if isLast { strips[i].image = s.small }
        }
        for p in patches {
            ctx.draw(p.image, in: CGRect(x: CGFloat(width - p.image.width) * k, y: CGFloat(h) - CGFloat(p.y + p.image.height) * k,
                                         width: CGFloat(p.image.width) * k, height: CGFloat(p.image.height) * k))
        }
        return ctx.makeImage()
    }

    /// Whether these show the same, apart from something small such as a caret: the page is not moving any more.
    public static func isQuiet(_ a: CGImage, _ b: CGImage) -> Bool {
        guard a.width == b.width, a.height == b.height, let p = Rows(a), let q = Rows(b) else { return false }
        var other = 0
        for i in p.grey.indices where abs(Int(p.grey[i]) - Int(q.grey[i])) > 6 { other += 1 }
        return other <= max(4, p.grey.count / 500)
    }

    /// How many pixels further down the page `b` is than `a`; 0 when they show the same, nil when that can not be told.
    public static func distance(from a: CGImage, to b: CGImage) -> Int? {
        guard a.width == b.width, a.height == b.height, let p = Rows(a), let q = Rows(b) else { return nil }
        switch shift(from: p, to: q, expected: nil) {
        case .still: return 0
        case .moved(let by, _, _): return by
        case .lost: break
        }
        if case .moved(let by, _, _) = shift(from: q, to: p, expected: nil) { return -by }
        return nil
    }

    // MARK: measuring

    /// Every row of a picture as `columns` grey values, without the scroll bar at the right edge.
    struct Rows {
        let count: Int
        let grey: [UInt8]
        /// Where there is something to see: the cell differs from the one above it or left of it. Empty paper says
        /// nothing about how far a page moved, so only these cells count.
        let edge: [Bool]
        /// The dots themselves, `across` in a row; every second one of a wide picture.
        let dots: [UInt8]
        let across: Int

        init?(_ image: CGImage) {
            let n = PageStitcher.columns, h = image.height
            guard h > 0, image.width >= n else { return nil }
            guard let body = image.cropping(to: CGRect(x: 0, y: 0, width: image.width - PageEdge.width(of: image), height: h)) else { return nil }
            func grey(_ width: Int, _ quality: CGInterpolationQuality) -> [UInt8]? {
                var px = [UInt8](repeating: 0, count: width * h)
                let ok = px.withUnsafeMutableBytes { p -> Bool in
                    guard let ctx = CGContext(data: p.baseAddress, width: width, height: h, bitsPerComponent: 8, bytesPerRow: width,
                                              space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return false }
                    ctx.interpolationQuality = quality
                    ctx.draw(body, in: CGRect(x: 0, y: 0, width: width, height: h))
                    return true
                }
                return ok ? px : nil
            }
            across = body.width / (1 + body.width / 1600)
            guard let px = grey(n, .medium), let dots = grey(across, .none) else { return nil }
            self.dots = dots
            count = h
            self.grey = px
            var edge = [Bool](repeating: false, count: n * h)
            for y in 0..<h {
                for x in 0..<n {
                    let v = Int(px[y * n + x])
                    edge[y * n + x] = (y > 0 && abs(v - Int(px[(y - 1) * n + x])) > 10) || (x > 0 && abs(v - Int(px[y * n + x - 1])) > 10)
                }
            }
            self.edge = edge
        }

        func isSame(_ y: Int, as other: Rows, _ z: Int) -> Bool {
            let n = PageStitcher.columns
            var sum = 0
            for x in 0..<n { sum += abs(Int(grey[y * n + x]) - Int(other.grey[z * n + x])) }
            return sum <= PageStitcher.tolerance * n
        }

        /// Nothing to see in these rows, one speck aside.
        func isEmpty(_ rows: Range<Int>) -> Bool {
            var seen = 0
            for i in (rows.lowerBound * PageStitcher.columns)..<(rows.upperBound * PageStitcher.columns) where edge[i] {
                seen += 1
                if seen > 2 { return false }
            }
            return true
        }
    }

    enum Shift: Equatable { case still, lost, moved(Int, head: Int, foot: Int) }

    /// The dots in `rows` of the new part that the one before does not show `by` lower; and without the bits of the row that stood
    /// still instead, as a column next to the page does.
    private static func misses(_ a: Rows, _ b: Rows, _ rows: Range<Int>, by: Int) -> (all: Int, moving: Int) {
        let n = a.across, bit = (n + columns - 1) / columns
        return a.dots.withUnsafeBufferPointer { p in b.dots.withUnsafeBufferPointer { q in
            var all = 0, moving = 0
            for from in stride(from: 0, to: n, by: bit) {
                var moved = 0, stood = 0
                for y in rows {
                    for i in (y * n + from)..<(y * n + min(from + bit, n)) {
                        let new = Int16(q[i])
                        moved &+= abs(new &- Int16(p[i &+ by &* n])) > 6 ? 1 : 0
                        stood &+= abs(new &- Int16(p[i])) > 6 ? 1 : 0
                    }
                }
                all += moved
                moving += min(moved, stood)
            }
            return (all, moving)
        } }
    }

    /// The dots of something to see in `rows` of the new part that the one before does not show in the same place.
    private static func news(_ a: Rows, _ b: Rows, _ rows: Range<Int>) -> Int {
        let n = b.across
        return a.dots.withUnsafeBufferPointer { p in b.dots.withUnsafeBufferPointer { q in
            func differs(_ i: Int, _ j: Int) -> Bool { abs(Int(q[i]) - Int(q[j])) > 6 }
            var count = 0
            for i in (rows.lowerBound * n + 1)..<(rows.upperBound * n) where abs(Int(q[i]) - Int(p[i])) > 6 {
                if differs(i, i - 1) || (i >= n && differs(i, i - n)) { count += 1 }
            }
            return count
        } }
    }

    /// The rows at the top and at the bottom that stand still, and how many at the bottom may do so at most. Nil when all of
    /// them do.
    private static func standing(_ a: Rows, _ b: Rows) -> (head: Int, foot: Int, mostFoot: Int)? {
        let h = a.count, m = a.across
        func isOther(_ y: Int) -> Bool {
            a.dots.withUnsafeBufferPointer { p in b.dots.withUnsafeBufferPointer { q in
                (y * m..<(y + 1) * m).contains { abs(Int(p[$0]) - Int(q[$0])) > 60 }
            } }
        }
        // Lines of a list differ too little for `isSame`, and so does a caret in a bar. Dots that differ close together may be a
        // caret; where they go on is certainly no bar any more.
        func bar(_ most: Int, _ row: (Int) -> Int) -> (sure: Int, most: Int) {
            var first: Int?
            for i in 0..<most {
                let y = row(i)
                guard b.isSame(y, as: a, y) else { return (i, i) }
                guard isOther(y) else { continue }
                if let first, i > first + h / 12 { return (first, i) }
                first = first ?? i
            }
            return (most, most)
        }
        let head = bar(h) { $0 }.sure
        guard head < h else { return nil }
        let foot = bar(h - head) { h - 1 - $0 }
        return (head, foot.sure, foot.most)
    }

    static func shift(from a: Rows, to b: Rows, expected: Int?, isExact: Bool = false) -> Shift {
        let h = a.count, n = columns
        let stood = (0..<h * n).map { a.edge[$0] == b.edge[$0] && abs(Int(a.grey[$0]) - Int(b.grey[$0])) <= tolerance }
        /// The share of what there is to see in `rows` of the new part that was `by` higher up in the one before. What is not, but
        /// stood still, says nothing: a column next to the page does not scroll along.
        func match(_ rows: Range<Int>, by: Int) -> Double {
            a.grey.withUnsafeBufferPointer { p in b.grey.withUnsafeBufferPointer { q in stood.withUnsafeBufferPointer { stood in
                a.edge.withUnsafeBufferPointer { pe in b.edge.withUnsafeBufferPointer { qe in
                    var seen = 0, hits = 0
                    let off = by * n
                    for i in (rows.lowerBound * n)..<(rows.upperBound * n) where qe[i] || pe[i + off] {
                        let isHit = qe[i] == pe[i + off] && abs(Int(p[i + off]) - Int(q[i])) <= 2 * tolerance
                        if isHit { hits += 1 }
                        if isHit || !stood[i] { seen += 1 }
                    }
                    // The last bit of text before an empty part: little to go by, enough when it is right where it was expected.
                    let isExpected = by > 0 && expected.map { abs(by - $0) <= 6 } ?? false
                    return seen >= (isExpected ? 3 : n / 4) ? Double(hits) / Double(seen) : 0
                } }
            } } }
        }
        guard let (head, foot, mostFoot) = standing(a, b) else { return .still }
        let zone = h - head - foot
        let shortest = max(24, zone / 12)
        // A caret or a small animation, not a page that moved.
        guard zone > shortest * 2 else { return .still }
        let shares = [0] + (1...(zone - shortest)).map { match(head..<(h - foot - $0), by: $0) } + [0]
        // Little overlap finds a match more easily than much overlap, and Capio knows how far it scrolled: anything else has to be
        // better to win.
        func score(_ by: Int) -> Double {
            guard isExact, let off = expected.map({ abs(by - $0) }) else { return shares[by] - 0.06 * Double(by) / Double(zone) }
            return shares[by] - 0.06 * Double(off) / Double(zone) - 0.2 * Double(min(off, 6)) / 6
        }
        let strip = max(8, zone / strips)
        func rows(_ i: Int) -> Range<Int> { (head + i * strip)..<(head + (i + 1) * strip) }
        let isNew = (0..<zone / strip).map { news(a, b, rows($0)) >= speck }
        // Every place gets a point for a strip with something new in it that came from there, and loses one for a strip that did not.
        // The first one is no place at all: something on the page moves, the page itself does not.
        let still = match(0..<h, by: 0)
        var best = still >= likely ? (by: 0, total: 10 * still - 5, isSure: true) : nil
        func total(_ by: Int, _ right: Double, _ wrong: Double) -> Double {
            10 * score(by) + max(right - wrong, 0) - 10 * (wrong + 1) / (right + wrong + 2)
        }
        let reach = 1..<shares.count - 1, asked = expected.flatMap { reach.contains($0) ? $0 : nil }
        let tops = reach.filter { $0 != asked && shares[$0] >= likely && shares[$0] >= max(shares[$0 - 1], shares[$0 + 1]) }
        for by in (asked.map { [$0] } ?? []) + tops {
            let isNew = isNew.prefix((zone - by) / strip)
            // Not even with every strip right: no need to look.
            if let best, total(by, isNew.reduce(0) { $0 + ($1 ? 1 : 0) }, 0) <= best.total { continue }
            var right = 0.0, wrong = 0.0
            for (i, isNew) in isNew.enumerated() {
                let off = misses(a, b, rows(i), by: by)
                if off.moving >= speck { wrong += 1 } else if isNew { right += off.all < speck ? 1 : 0.7 }
            }
            let total = total(by, right, wrong)
            if best.map({ total > $0.total }) ?? true { best = (by, total, right > wrong) }
            // Where Capio scrolled to, and every strip says so.
            if isExact, asked == by, wrong == 0, right >= 3 { break }
        }
        guard let best else { return .lost }
        if best.by == 0 { return still >= needed ? .still : .lost }
        guard best.isSure || shares[best.by] >= needed else { return .lost }
        // A bit of the page that counts as bar is in the picture all the same. A bit of the bar that does not is there twice.
        return .moved(best.by, head: head, foot: min(mostFoot, h - head - best.by))
    }
}
