import CoreGraphics

/// The shape of the webcam bubble, as stored under `camShape`.
public enum CamShape: String, CaseIterable, Sendable {
    case circle, soft, tall

    public init(stored: String?) { self = stored.flatMap(CamShape.init) ?? .circle }

    public var title: String { self == .soft ? "Wide" : rawValue.prefix(1).uppercased() + rawValue.dropFirst() }
}

/// How large the webcam bubble is and where it goes in the recorded area. In Cocoa coordinates: the origin is at the bottom left.
public enum CamPlace {
    /// Small, normal and large: the height of the circle, stored as `camSize`.
    public static let sizes: [CGFloat] = [124, 164, 216]

    /// The nearest of the three; nothing stored is the middle one.
    public static func size(stored: Double) -> CGFloat {
        stored <= 0 ? sizes[1] : sizes.min { abs($0 - stored) < abs($1 - stored) } ?? sizes[1]
    }

    /// One smaller or larger; the same one at the end.
    public static func next(after size: CGFloat, bigger: Bool) -> CGFloat {
        let i = sizes.firstIndex(of: size) ?? 1
        return sizes[min(max(i + (bigger ? 1 : -1), 0), sizes.count - 1)]
    }

    /// Never more than a part of the area, so a small one is not all face.
    public static func box(_ shape: CamShape, size: CGFloat, in area: CGSize) -> (size: CGSize, radius: CGFloat) {
        let s = min(size, area.width * 0.42, area.height * 0.56).rounded()
        switch shape {
        case .circle: return (CGSize(width: s, height: s), s / 2)
        case .soft: return (CGSize(width: (s * 1.42).rounded(), height: s), min(28, s / 2))
        case .tall: return (CGSize(width: (s * 0.82).rounded(), height: (s * 1.2).rounded()), min(28, s * 0.41))
        }
    }

    public struct Corner: Equatable, Sendable {
        public let isRight: Bool, isTop: Bool
        public init(isRight: Bool = true, isTop: Bool = false) { self.isRight = isRight; self.isTop = isTop }
    }

    /// The bubble in a corner of the area, a little away from its sides.
    public static func frame(_ size: CGSize, in area: CGRect, corner: Corner) -> CGRect {
        let gap = min(20, area.width * 0.04)
        return CGRect(x: corner.isRight ? area.maxX - gap - size.width : area.minX + gap,
                      y: corner.isTop ? area.maxY - gap - size.height : area.minY + gap, width: size.width, height: size.height)
    }

    /// The corner a bubble goes to when it is let go: where it would have slid to with the speed it had (points a second).
    public static func corner(of bubble: CGRect, velocity: CGVector, in area: CGRect) -> Corner {
        Corner(isRight: bubble.midX + velocity.dx * 0.16 > area.midX, isTop: bubble.midY + velocity.dy * 0.16 > area.midY)
    }

    /// As far as a dragged bubble goes.
    public static func clamp(_ bubble: CGRect, in area: CGRect) -> CGRect {
        CGRect(x: max(area.minX, min(bubble.minX, area.maxX - bubble.width)), y: max(area.minY, min(bubble.minY, area.maxY - bubble.height)),
               width: bubble.width, height: bubble.height)
    }
}
