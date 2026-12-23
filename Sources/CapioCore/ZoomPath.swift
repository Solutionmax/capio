import CoreGraphics
import Foundation

/// A press of the mouse in a recording: when, on the recording's own clock, and where in the area (0 to 1, top left origin).
public struct ZoomClick: Equatable, Sendable {
    public let time: Double
    public let point: CGPoint

    public init(time: Double, point: CGPoint) {
        self.time = time
        self.point = point
    }
}

/// Which part of the picture a video shows at every moment, so it goes closer to where you click.
///
/// The part has a new target now and then, and the view follows it through a filter: it leaves slowly, is fast halfway and arrives
/// slowly, and a target that changes on the way bends the movement instead of breaking it. What is shown is always an average of the
/// targets so far, with weights that add up to one. A target never sticks out of the picture, so neither does the view.
public struct ZoomPath: Equatable, Sendable {
    /// How much larger the picture gets.
    public static let scale: CGFloat = 1.8
    /// Going closer starts this long before the click, and moving along while it is close starts a little earlier: from there the next
    /// place can still be out of sight.
    static let lead = 0.45, panLead = 0.7
    /// Back to the whole picture, this long after the last click.
    static let linger = 1.6
    /// A next click within this time finds the picture still close. Going back takes about a second and the next way in starts
    /// `lead` before its click: with less time than that it would turn round halfway, and the picture would seem to breathe.
    static let stay = 3.0
    /// Clicks this soon after each other are one: the view cannot be at both, so it shows them together, from further away if need be.
    static let together = 0.7
    /// Room around a click, as a part of the picture, and as a part of the view for one that is close enough to leave the view alone.
    static let margin: CGFloat = 0.09, comfort: CGFloat = 0.2
    /// This much of the picture in view is all of it: less than this closer looks like a mistake.
    static let nearlyAll: CGFloat = 0.86
    /// How fast the view follows, per second, after how long you see no movement any more, and after how long there is none.
    static let speed = 12.0, settle = 1.0, rest = 1.7

    public static let whole = CGRect(x: 0, y: 0, width: 1, height: 1)

    /// A new target: when the view sets off for it, and which part of the picture it is.
    public struct Move: Equatable, Sendable {
        public let start: Double
        public let to: CGRect
    }

    public let moves: [Move]

    /// `duration`: how long the recording is. A way back that would not be finished by then is not started.
    public init(clicks: [ZoomClick], duration: Double) {
        let shots = Self.shots(clicks.filter { $0.time >= 0 && $0.time <= duration && Self.whole.insetBy(dx: -0.001, dy: -0.001).contains($0.point) }.sorted { $0.time < $1.time })
        var moves: [Move] = [], last: Double?
        for shot in shots {
            let at = moves.last?.to ?? Self.whole
            var isClose = at != Self.whole
            if isClose, let last, shot.first - last > Self.stay {
                moves.append(Move(start: last + Self.linger, to: Self.whole))
                isClose = false
            }
            let to = isClose && Self.isComfortable(shot.box, in: at) ? at : Self.view(of: shot.box)
            if to != (moves.last?.to ?? Self.whole) {
                let start = isClose ? max(shot.first - Self.panLead, (last ?? 0) + 0.05) : shot.first - Self.lead
                moves.append(Move(start: max(start, moves.last?.start ?? 0, 0), to: to))
            }
            last = shot.last
        }
        if let last, let at = moves.last?.to, at != Self.whole, last + Self.linger + Self.settle <= duration {
            moves.append(Move(start: last + Self.linger, to: Self.whole))
        }
        self.moves = moves
    }

    /// Nothing to go closer to.
    public var isEmpty: Bool { moves.isEmpty }

    /// Whether the whole picture is in view all the time between these two moments.
    public func isStill(from start: Double, to end: Double) -> Bool {
        view(at: start) == Self.whole && !moves.contains { $0.start > start && $0.start < end }
    }

    /// The part of the picture that is in view at `t`: 0 to 1, top left origin, as wide as it is high (so with the shape of the picture).
    public func view(at t: Double) -> CGRect {
        var x: CGFloat = 0, y: CGFloat = 0, side: CGFloat = 1, from = Self.whole
        for move in moves {
            guard t > move.start else { break }
            let part = CGFloat(Self.eased(t - move.start))
            x += (move.to.minX - from.minX) * part
            y += (move.to.minY - from.minY) * part
            side += (move.to.width - from.width) * part
            from = move.to
        }
        // Back is all the way back, also when the sum is a hair off.
        return side > 1 - 1e-9 ? Self.whole : CGRect(x: x, y: y, width: side, height: side)
    }

    /// From 0 to 1, `t` seconds after the target changed: four times the same soft filter after each other, solved exactly, so the
    /// picture at a moment does not depend on the frames before it.
    static func eased(_ t: Double) -> Double {
        guard t > 0 else { return 0 }
        guard t < rest else { return 1 }
        let x = speed * t
        return 1 - exp(-x) * (1 + x * (1 + x / 2 * (1 + x / 3)))
    }

    // MARK: where to

    /// Clicks that are shown together.
    private struct Shot {
        let first: Double, last: Double
        let box: CGRect
    }

    private static func shots(_ clicks: [ZoomClick]) -> [Shot] {
        clicks.reduce(into: []) { out, click in
            let box = CGRect(origin: click.point, size: .zero)
            guard let shot = out.last, click.time - shot.last < together else { out.append(Shot(first: click.time, last: click.time, box: box)); return }
            out[out.count - 1] = Shot(first: shot.first, last: click.time, box: shot.box.union(box))
        }
    }

    /// The view for these clicks: them in the middle, as close as they allow, and nothing from outside the picture.
    private static func view(of box: CGRect) -> CGRect {
        let side = max(1 / scale, max(box.width, box.height) + 2 * margin)
        guard side < nearlyAll else { return whole }
        let most = 1 - side
        return CGRect(x: min(max(box.midX - side / 2, 0), most), y: min(max(box.midY - side / 2, 0), most), width: side, height: side)
    }

    /// Close enough to the middle of the view to leave it where it is. At a side of the picture there is nothing further to show.
    private static func isComfortable(_ box: CGRect, in view: CGRect) -> Bool {
        let room = view.width * comfort, end = 1 - 1e-9
        return box.minX >= view.minX + (view.minX <= 0 ? 0 : room) && box.maxX <= view.maxX - (view.maxX >= end ? 0 : room)
            && box.minY >= view.minY + (view.minY <= 0 ? 0 : room) && box.maxY <= view.maxY - (view.maxY >= end ? 0 : room)
    }
}
