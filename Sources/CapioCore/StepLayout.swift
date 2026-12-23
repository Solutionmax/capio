import CoreGraphics
import Foundation

/// What was done with the mouse at a step of a guide.
public enum StepPress: String, Sendable {
    case click, double, right

    private var verb: String {
        switch self {
        case .click: return "Click"
        case .double: return "Double click"
        case .right: return "Right click"
        }
    }

    /// `label`: the words that were clicked.
    public func title(_ label: String?) -> String { label.map { "\(verb) “\($0)”" } ?? "\(verb) here" }
}

/// The words of a button, a link or a menu item, from what was read round a click.
public enum StepLabel {
    /// Longer than this it is a text, not the name of something to press.
    public static let longest = 40
    /// How far next to its words a button is still pressed, in points.
    static let reach = CGSize(width: 26, height: 14)

    /// The words at `p`; nil when there are none, or too many. All in points.
    public static func at(_ p: CGPoint, in lines: [TextLine]) -> TextLine? {
        let near = lines.flatMap(groups).map { (line: $0, away: distance(p, $0.box)) }
            .filter { $0.line.box.insetBy(dx: -reach.width, dy: -reach.height).contains(p) }
            .min { $0.away < $1.away }?.line
        guard let near, let name = clean(near.text), name.count <= longest else { return nil }
        return near
    }

    /// Words on one line with more than a space between them are separate things: the items of a menu bar, a name and its price.
    static func groups(_ line: TextLine) -> [TextLine] {
        line.words.reduce(into: [[TextWord]]()) { out, w in
            if let last = out.last?.last, w.box.minX - last.box.maxX <= max(last.box.height, w.box.height) * 0.75 { out[out.count - 1].append(w) }
            else { out.append([w]) }
        }.map(TextLine.init)
    }

    private static func distance(_ p: CGPoint, _ r: CGRect) -> CGFloat {
        hypot(max(r.minX - p.x, p.x - r.maxX, 0), max(r.minY - p.y, p.y - r.maxY, 0))
    }

    /// Without the arrows, dots and plus signs that are drawn next to a name; nil when nothing is left.
    public static func clean(_ text: String) -> String? {
        let isWord = { (c: Character) in c.isLetter || c.isNumber }
        var s = Substring(text.replacingOccurrences(of: "...", with: "…"))
        while let c = s.first, !isWord(c), !"€$£#@(/".contains(c) { s.removeFirst() }
        while let c = s.last, !isWord(c), !"€$£%?!…)/".contains(c) { s.removeLast() }
        return s.contains(where: isWord) ? String(s) : nil
    }
}

/// A window on the screen as macOS lists them, front to back. Top left origin, in points.
public struct StepWindow: Equatable, Sendable {
    public let app: Int
    /// 0 is an ordinary window, 101 a menu.
    public let layer: Int
    public let frame: CGRect

    public init(app: Int, layer: Int, frame: CGRect) { self.app = app; self.layer = layer; self.frame = frame }
}

/// What of the screen is in the picture of a step.
public enum StepArea {
    /// Round a click where no window is: the menu bar, the Dock, the desktop.
    public static let bare = CGSize(width: 900, height: 560)
    private static let menu = 101, bars = 20

    /// `window` is the window in `rect`, when there is one.
    public static func find(at p: CGPoint, windows: [StepWindow], screen: CGRect) -> (rect: CGRect, window: CGRect?, app: Int?) {
        // Tips and what is over everything (a dimmer, a pointer that is drawn) are no windows to click in.
        let all = windows.filter { w in
            (0..<menu + 99).contains(w.layer) && !(w.layer > 0 && w.frame.width >= screen.width * 0.9 && w.frame.height >= screen.height * 0.9)
        }
        guard let i = all.firstIndex(where: { $0.frame.contains(p) }) else { return (around(p, in: screen), nil, nil) }
        let hit = all[i]
        guard let j = base(of: i, in: all) else {
            let place = around(p, in: screen)
            return (hit.layer >= menu ? place.union(hit.frame).intersection(screen).integral : place, nil, hit.app)
        }
        // What hangs over it from the same app: a menu, a sheet, a palette that sticks out.
        let base = all[j]
        let over = all[..<j].filter { w in
            w == hit || (w.app == base.app && w.layer > 0 && w.frame.width * w.frame.height <= base.frame.width * base.frame.height
                && w.frame.intersects(base.frame.insetBy(dx: -8, dy: -8)))
        }
        return (over.reduce(base.frame) { $0.union($1.frame) }.intersection(screen).integral, base.frame, base.app)
    }

    /// The window that counts: the one that was hit, or for a menu, a sheet or a dialog the window it belongs to.
    private static func base(of i: Int, in all: [StepWindow]) -> Int? {
        let hit = all[i]
        let behind = all.indices.dropFirst(i + 1).first { k in
            let w = all[k], inside = w.frame.intersection(hit.frame)
            guard w.app == hit.app, w.layer == 0 else { return false }
            if hit.layer > 0 { return w.frame.insetBy(dx: -40, dy: -40).intersects(hit.frame) }
            let size = hit.frame.width * hit.frame.height
            return !inside.isNull && inside.width * inside.height >= size * 0.95 && size <= w.frame.width * w.frame.height * 0.7
        }
        if let behind { return behind }
        return hit.layer == 0 || (hit.layer < bars && hit.frame.width >= 160 && hit.frame.height >= 100) ? i : nil
    }

    static func around(_ p: CGPoint, in screen: CGRect) -> CGRect {
        let size = CGSize(width: min(bare.width, screen.width), height: min(bare.height, screen.height))
        let at = CGRect(x: p.x - size.width / 2, y: p.y - size.height / 2, width: size.width, height: size.height)
        return SelectionMath.move(at, by: .zero, in: screen).integral
    }
}

/// How much of the window is shown.
public enum StepCrop {
    public static let closeUp = CGSize(width: 1000, height: 640)

    /// Large enough for a close up to make a difference.
    public static func isLarge(_ size: CGSize) -> Bool { size.width > 1000 || size.height > 700 }

    /// The part of a picture of `size` that is shown, with the click in it.
    public static func part(of size: CGSize, at p: CGPoint, whole: Bool) -> CGRect {
        let all = CGRect(origin: .zero, size: size)
        guard !whole, isLarge(size) else { return all }
        let r = CGRect(x: (p.x - closeUp.width / 2).rounded(), y: (p.y - closeUp.height / 2).rounded(), width: min(closeUp.width, size.width), height: min(closeUp.height, size.height))
        return SelectionMath.move(r, by: .zero, in: all)
    }
}

/// The arrow to a click, with the number at its tail.
public struct StepArrow: Equatable, Sendable {
    /// The middle of the number.
    public let badge: CGPoint
    public let tail: CGPoint
    public let tip: CGPoint

    static let near: CGFloat = 14, length: CGFloat = 76, edge: CGFloat = 26
    /// Slanted and rather steep first: words run sideways, so an arrow from above or below stays off them.
    private static let ways = [(0.6, 0.8), (-0.6, 0.8), (0.6, -0.8), (-0.6, -0.8), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].map { CGVector(dx: $0.0, dy: $0.1) }

    /// From the side of `area` with most room, or when `busy` tells what there is around the click (see there), over the
    /// least of it. `label` is the words that were clicked: the tip stays off them.
    public static func place(click p: CGPoint, label: CGRect?, in area: CGRect, busy: [CGFloat] = []) -> StepArrow {
        let inner = area.insetBy(dx: min(edge, area.width / 4), dy: min(edge, area.height / 4))
        let options = ways.enumerated().map { i, way in
            let tip = start(from: p, along: way, label: label), room = room(from: p, along: way, in: inner)
            let calm = (busy.indices.contains(i) ? -busy[i] : 0) - (i < 4 ? 0 : 0.12) + min(room, 600) / 6_000
            return (way: way, tip: tip, room: room, calm: calm)
        }
        let best = options.filter { $0.room >= $0.tip + length }.max { $0.calm < $1.calm } ?? options.max { $0.room - $0.tip < $1.room - $1.tip } ?? options[0]
        let far = best.tip + min(length, max(best.room - best.tip, AnnotationRenderer.numberRadius + 12))
        let at = { (d: CGFloat) in CGPoint(x: p.x + best.way.dx * d, y: p.y + best.way.dy * d) }
        return StepArrow(badge: at(far), tail: at(far - AnnotationRenderer.numberRadius), tip: at(best.tip))
    }

    /// How much there is to see where an arrow could lie, 0 to 1 for each way: words and buttons round the click are better
    /// not covered. `click` in points of the picture.
    public static func busy(in image: CGImage, scale: CGFloat, at click: CGPoint) -> [CGFloat] {
        let reach = 130, side = 2 * reach
        guard scale > 0, let ctx = CGContext(data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return [] }
        let size = CGSize(width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale)
        ctx.interpolationQuality = .medium
        ctx.draw(image, in: CGRect(x: CGFloat(reach) - click.x, y: CGFloat(reach) + click.y - size.height, width: size.width, height: size.height))
        guard let gray = ctx.data?.assumingMemoryBound(to: UInt8.self) else { return [] }
        let isEdge = { (x: Int, y: Int) -> Bool in
            guard (1..<side - 1).contains(x), (1..<side - 1).contains(y) else { return false }
            let i = y * side + x
            return abs(Int(gray[i + 1]) - Int(gray[i - 1])) + abs(Int(gray[i + side]) - Int(gray[i - side])) > 28
        }
        return ways.map { v in
            var seen = 0, hits = 0
            for d in stride(from: near + 6, through: near + length + 18, by: 2) {
                // The number is wider than the line.
                let wide: CGFloat = d > near + length - 18 ? 18 : 9
                for off in stride(from: -wide, through: wide, by: 2) {
                    seen += 1
                    if isEdge(reach + Int(v.dx * d - v.dy * off), reach + Int(v.dy * d + v.dx * off)) { hits += 1 }
                }
            }
            return min(CGFloat(hits) / CGFloat(max(seen, 1)) * 3, 1)
        }
    }

    /// How far the tip stays from the click: past the words, but never far.
    private static func start(from p: CGPoint, along v: CGVector, label: CGRect?) -> CGFloat {
        guard let box = label?.insetBy(dx: -5, dy: -5), box.contains(p) else { return near }
        return min(max(room(from: p, along: v, in: box), near), 60)
    }

    /// From `p` to the edge of `r`; 0 when it is outside.
    private static func room(from p: CGPoint, along v: CGVector, in r: CGRect) -> CGFloat {
        guard r.width > 1, r.height > 1 else { return 0 }
        guard r.contains(p) else {
            // Close to the edge the way back in counts.
            let q = SelectionMath.clamp(p, to: r)
            guard (q.x - p.x) * v.dx >= 0, (q.y - p.y) * v.dy >= 0 else { return 0 }
            return room(from: CGPoint(x: min(max(q.x, r.minX + 0.01), r.maxX - 0.01), y: min(max(q.y, r.minY + 0.01), r.maxY - 0.01)), along: v, in: r)
        }
        let x = v.dx > 0 ? (r.maxX - p.x) / v.dx : v.dx < 0 ? (r.minX - p.x) / v.dx : .infinity
        let y = v.dy > 0 ? (r.maxY - p.y) / v.dy : v.dy < 0 ? (r.minY - p.y) / v.dy : .infinity
        return min(x, y)
    }
}

/// Private details in the words of a guide.
public enum StepPrivacy {
    /// `text` without what is covered in the pictures. In an automatic title everything private goes, also what was read there only.
    public static func masked(_ text: String, covered: [PrivateDetail], isAutomatic: Bool) -> String {
        var out = text
        if isAutomatic {
            for hit in PrivateFinder.find(in: text).reversed() {
                let from = out.index(out.startIndex, offsetBy: hit.range.lowerBound), to = out.index(from, offsetBy: hit.range.count)
                out.replaceSubrange(from..<to, with: hit.kind.label)
            }
        }
        return covered.reduce(out) { $0.replacingOccurrences(of: $1.text, with: $1.kind.label, options: .caseInsensitive) }
    }
}
