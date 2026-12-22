import CoreGraphics

/// The eight grips on a selection, clockwise from the top left corner.
public enum Handle: CaseIterable, Sendable {
    case topLeft, top, topRight, right, bottomRight, bottom, bottomLeft, left
}

/// Selection math in view points with a top left origin (flipped views, CG global display space).
public enum SelectionMath {
    /// Below this a drag counts as a click.
    public static let minSize: CGFloat = 4

    public static func clamp(_ p: CGPoint, to b: CGRect) -> CGPoint {
        CGPoint(x: min(max(p.x, b.minX), b.maxX), y: min(max(p.y, b.minY), b.maxY))
    }

    /// The rect spanned by a drag in any direction, kept inside `bounds`.
    public static func rect(from a: CGPoint, to b: CGPoint, in bounds: CGRect) -> CGRect {
        let p = clamp(a, to: bounds)
        let q = clamp(b, to: bounds)
        return CGRect(x: min(p.x, q.x), y: min(p.y, q.y), width: abs(p.x - q.x), height: abs(p.y - q.y))
    }

    public static func point(of h: Handle, on r: CGRect) -> CGPoint {
        switch h {
        case .topLeft: return CGPoint(x: r.minX, y: r.minY)
        case .top: return CGPoint(x: r.midX, y: r.minY)
        case .topRight: return CGPoint(x: r.maxX, y: r.minY)
        case .right: return CGPoint(x: r.maxX, y: r.midY)
        case .bottomRight: return CGPoint(x: r.maxX, y: r.maxY)
        case .bottom: return CGPoint(x: r.midX, y: r.maxY)
        case .bottomLeft: return CGPoint(x: r.minX, y: r.maxY)
        case .left: return CGPoint(x: r.minX, y: r.midY)
        }
    }

    /// The grip under `p`, corners first so a small selection still resizes diagonally. The whole edge is a grip, unless
    /// `edges` is off (while drawing: a mark may start right next to the edge).
    public static func handle(at p: CGPoint, on r: CGRect, radius: CGFloat = 8, edges: Bool = true) -> Handle? {
        let order: [Handle] = edges ? [.topLeft, .topRight, .bottomRight, .bottomLeft, .top, .right, .bottom, .left] : [.topLeft, .topRight, .bottomRight, .bottomLeft]
        let grip = order.first { h in
            let q = point(of: h, on: r)
            return abs(q.x - p.x) <= radius && abs(q.y - p.y) <= radius
        }
        guard grip == nil, edges, r.insetBy(dx: -edgeReach, dy: -edgeReach).contains(p) else { return grip }
        let near: [(Handle, CGFloat)] = [(.top, p.y - r.minY), (.bottom, p.y - r.maxY), (.left, p.x - r.minX), (.right, p.x - r.maxX)]
        return near.first { abs($0.1) <= edgeReach }?.0
    }

    /// How far from an edge it can still be grabbed.
    static let edgeReach: CGFloat = 5

    /// Drags one grip to `p`; the opposite edges stay where they are. Crossing over flips cleanly.
    public static func resize(_ r: CGRect, handle h: Handle, to p: CGPoint, in bounds: CGRect) -> CGRect {
        let q = clamp(p, to: bounds)
        let minX: CGFloat = [.topLeft, .bottomLeft, .left].contains(h) ? q.x : r.minX
        let maxX: CGFloat = [.topRight, .bottomRight, .right].contains(h) ? q.x : r.maxX
        let minY: CGFloat = [.topLeft, .topRight, .top].contains(h) ? q.y : r.minY
        let maxY: CGFloat = [.bottomLeft, .bottomRight, .bottom].contains(h) ? q.y : r.maxY
        return CGRect(x: min(minX, maxX), y: min(minY, maxY), width: abs(maxX - minX), height: abs(maxY - minY))
    }

    /// Moves `r` by `d`, never past the edges of `bounds`.
    public static func move(_ r: CGRect, by d: CGVector, in bounds: CGRect) -> CGRect {
        let x = min(max(r.minX + d.dx, bounds.minX), bounds.maxX - r.width)
        let y = min(max(r.minY + d.dy, bounds.minY), bounds.maxY - r.height)
        return CGRect(x: x, y: y, width: r.width, height: r.height)
    }

    /// Whole pixels for cropping an image captured at `scale`.
    /// A Cocoa screen point (origin bottom left) as a point in that screen's view (origin top left).
    public static func viewPoint(mouse: CGPoint, screenFrame f: CGRect) -> CGPoint {
        CGPoint(x: mouse.x - f.minX, y: f.maxY - mouse.y)
    }

    /// What a click without a drag takes: the frontmost window under the point, else the whole screen.
    public static func pick(windows: [CGRect], at p: CGPoint, in bounds: CGRect) -> CGRect {
        (windows.first { $0.contains(p) } ?? bounds).intersection(bounds)
    }

    public static func pixelRect(_ r: CGRect, scale: CGFloat) -> CGRect {
        let x = (r.minX * scale).rounded()
        let y = (r.minY * scale).rounded()
        return CGRect(x: x, y: y, width: (r.maxX * scale).rounded() - x, height: (r.maxY * scale).rounded() - y)
    }
}

/// Where the toast goes: top right, a little under the menu bar. The menu bar counts even when it hides
/// itself (then `visible` reaches the top of the screen) and on a notch screen (`safeTop`).
public enum ToastPlacement {
    public static let gap: CGFloat = 12
    /// A menu bar is never thinner than this, also when it is hidden at the moment.
    public static let minMenuBar: CGFloat = 24
    /// Transparent room between the top of the panel and the card. No more than up to the menu bar: its icons stay free.
    public static let cardInset: CGFloat = 12
    /// From the right edge of the card to the edge of the screen; the shadow runs on over it.
    public static let side: CGFloat = 14

    /// The panel frame in Cocoa screen coordinates (origin bottom left). `trailing`: the room in it right of the card.
    public static func frame(size: CGSize, screen: CGRect, visible: CGRect, safeTop: CGFloat, menuBar: CGFloat, trailing: CGFloat = 12) -> CGRect {
        let bar = max(screen.maxY - visible.maxY, safeTop, menuBar, minMenuBar)
        let top = screen.maxY - bar - gap + cardInset
        return CGRect(x: visible.maxX - side + trailing - size.width, y: top - size.height, width: size.width, height: size.height)
    }
}
