import CoreGraphics

/// Where the bar and the size tag go around a selection, in view points (top left origin).
public enum BarPlace {
    public static let height: CGFloat = 56
    /// Between the selection and the bar.
    public static let gap: CGFloat = 18
    /// Between two groups of buttons.
    public static let podGap: CGFloat = 8
    /// Between the bar and the sides of the screen.
    public static let side: CGFloat = 12

    public enum Spot: Sendable { case below, above, inside }

    /// Under the selection, else above it, else inside along the bottom. `top` is what the menu bar's notch takes.
    public static func spot(selection s: CGRect, in bounds: CGRect, top: CGFloat = 0) -> Spot {
        if s.maxY + gap + height <= bounds.maxY - 10 { return .below }
        if s.minY - gap - height >= bounds.minY + top + 6 { return .above }
        return .inside
    }

    /// The bar's frame, `width` wide: centred on the selection, never off the screen.
    public static func frame(selection s: CGRect, width: CGFloat, in bounds: CGRect, top: CGFloat = 0) -> CGRect {
        let y: CGFloat
        switch spot(selection: s, in: bounds, top: top) {
        case .below: y = s.maxY + gap
        case .above: y = s.minY - gap - height
        case .inside: y = min(s.maxY, bounds.maxY) - gap - height
        }
        let half = min(width, bounds.width - 2 * side) / 2
        let mid = min(max(s.midX, bounds.minX + side + half), bounds.maxX - side - half)
        return CGRect(x: mid - width / 2, y: y, width: width, height: height)
    }

    /// The groups side by side, centred on zero: the middle and the width of each.
    public static func pods(widths: [CGFloat]) -> [(mid: CGFloat, width: CGFloat)] {
        let total = widths.reduce(0, +) + podGap * CGFloat(max(widths.count - 1, 0))
        var x = -total / 2
        return widths.map { w in
            defer { x += w + podGap }
            return (x + w / 2, w)
        }
    }

    /// The tag with the size: on top of the selection's left corner, inside when the bar or the edge of the screen is there,
    /// beside a selection that is too small for that.
    public static func tag(size: CGSize, selection s: CGRect, in bounds: CGRect, top: CGFloat = 0) -> (origin: CGPoint, isInside: Bool) {
        let gap: CGFloat = 12
        let x = min(max(s.minX, bounds.minX + 8), bounds.maxX - size.width - 8)
        if s.minY - gap - size.height >= bounds.minY + 6, spot(selection: s, in: bounds, top: top) != .above {
            return (CGPoint(x: x, y: s.minY - gap - size.height), false)
        }
        // A selection from the top of the screen starts under the menu bar in the picture: the tag goes below that.
        let y = max(s.minY + 14, bounds.minY + 44)
        if s.width >= size.width + 28, y + size.height + 14 <= s.maxY { return (CGPoint(x: s.minX + 14, y: y), true) }
        let right = s.maxX + gap, left = s.minX - gap - size.width
        let beside = right + size.width <= bounds.maxX - 8 ? right : max(left, bounds.minX + 8)
        return (CGPoint(x: beside, y: min(max(s.minY, bounds.minY + 6), bounds.maxY - size.height - 6)), false)
    }

    /// The pill about private details: at the other corner of the selection, on the line of the tag. Never over the tag.
    public static func pill(size: CGSize, selection s: CGRect, tag: CGRect, in bounds: CGRect) -> CGPoint {
        // Outside, next to the tag, or under it when the selection is too narrow for the two.
        let isInside = tag.minY >= s.minY && tag.minX >= s.minX && tag.maxX <= s.maxX
        let y = tag.midY - size.height / 2, right = s.maxX - (isInside ? 14 : 0) - size.width
        let isFree = right >= tag.maxX + 10 || !isInside
        guard isFree else { return CGPoint(x: max(right, bounds.minX + 10), y: tag.maxY + 8) }
        let x = max(right, tag.maxX + 10), last = bounds.maxX - size.width - 10
        // Against the side of the screen the tag has the last word: then the pill is on its left.
        return CGPoint(x: x <= last ? x : last >= tag.maxX + 10 ? last : max(tag.minX - 10 - size.width, bounds.minX + 10), y: y)
    }
}
