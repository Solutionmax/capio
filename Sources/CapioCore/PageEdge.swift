import CoreGraphics

/// The columns at the right edge of a part, where the scroll bar comes up while the page moves. Nearly every row of the page is
/// in two parts, and the scroll bar is not on the same row in both: of the two, the page without it is taken.
struct PageEdge {
    static func width(of image: CGImage) -> Int { min(image.width / 12, 36) }

    let width: Int
    let count: Int
    private let space: CGColorSpace
    /// Four bytes a pixel.
    private var px: [UInt8]

    init?(_ image: CGImage) {
        width = Self.width(of: image)
        count = image.height
        space = image.colorSpace.flatMap { $0.model == .rgb ? $0 : nil } ?? CGColorSpace(name: CGColorSpace.sRGB)!
        px = [UInt8](repeating: 0, count: width * count * 4)
        guard width > 1, let cut = image.cropping(to: CGRect(x: image.width - width, y: 0, width: width, height: count)) else { return nil }
        let (w, h, space) = (width, count, space)
        let ok = px.withUnsafeMutableBytes { p -> Bool in
            guard let ctx = Self.context(p.baseAddress, w, h, space) else { return false }
            ctx.draw(cut, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        guard ok else { return nil }
    }

    private static func context(_ data: UnsafeMutableRawPointer?, _ w: Int, _ h: Int, _ space: CGColorSpace) -> CGContext? {
        CGContext(data: data, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)
    }

    /// These rows as a picture of their own.
    func image(_ rows: Range<Int>) -> CGImage? {
        var part = Array(px[rows.lowerBound * width * 4..<rows.upperBound * width * 4])
        return part.withUnsafeMutableBytes { Self.context($0.baseAddress, width, rows.count, space)?.makeImage() }
    }

    private func grey(_ y: Int, _ x: Int) -> Int {
        let i = (y * width + x) * 4
        return (Int(px[i]) + 2 * Int(px[i + 1]) + Int(px[i + 2])) / 4
    }

    /// How much changes along this row. A scroll bar on plain paper adds two sides.
    func rough(_ y: Int) -> Int { (1..<width).reduce(0) { $0 + abs(grey(y, $1) - grey(y, $1 - 1)) } }
    private func light(_ y: Int) -> Int { (0..<width).reduce(0) { $0 + grey(y, $1) } }

    /// This part is `by` further down than `old`, what the picture has of the part before. The picture has the rows before `from`
    /// from the old one and the others from this one. Gives what it should have, and the rows where that is the other of the two.
    /// `rows`: where both show the same of the page. `dark`: above 0 when the scroll bar is darker than the page. One row can not
    /// tell, the page may have something there itself; all rows of all parts together can.
    func merged(with old: PageEdge, by: Int, from: Int, head: Int, rows: [Int], dark: inout Int) -> (edge: PageEdge, other: [Range<Int>]) {
        // Less than this over a whole row is no scroll bar.
        let differ = rows.compactMap { y -> (y: Int, lighter: Bool)? in
            let more = light(y) - old.light(y + by)
            return abs(more) > 60 ? (y, more > 0) : nil
        }
        for (y, lighter) in differ { dark += (old.rough(y + by) - rough(y)) * (lighter ? 1 : -1) }
        var best = self, other: [Range<Int>] = []
        for y in head..<max(head, min(from, old.count - by)) { best.copy(y, from: old, by: by) }
        for (y, lighter) in differ {
            let isNew = lighter == (dark > 0)
            guard isNew != (y >= from) else { continue }
            best.copy(y, from: isNew ? self : old, by: isNew ? 0 : by)
            if let last = other.last, last.upperBound == y { other[other.count - 1] = last.lowerBound..<y + 1 } else { other.append(y..<y + 1) }
        }
        return (best, other)
    }

    private mutating func copy(_ y: Int, from other: PageEdge, by: Int) {
        let row = width * 4
        px.replaceSubrange(y * row..<(y + 1) * row, with: other.px[(y + by) * row..<(y + by + 1) * row])
    }
}
