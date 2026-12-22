import CoreGraphics
import Foundation

/// A number on a damped spring, solved exactly for every step, so it moves the same at 60 and at 120 frames a second.
/// `response` and `damping` read as in SwiftUI's `spring(response:dampingFraction:)`. For what SwiftUI does not draw:
/// the selection's edge and the webcam bubble's window.
public struct Spring: Equatable, Sendable {
    public let value: CGFloat
    public let velocity: CGFloat
    public let target: CGFloat
    private let response: CGFloat
    private let damping: CGFloat

    public init(_ value: CGFloat) { self.init(value: value, velocity: 0, target: value, response: 0.3, damping: 1) }

    private init(value: CGFloat, velocity: CGFloat, target: CGFloat, response: CGFloat, damping: CGFloat) {
        self.value = value; self.velocity = velocity; self.target = target
        self.response = max(response, 0.01); self.damping = min(max(damping, 0.1), 0.999)
    }

    /// Off to `target`, from where it is and with the speed it has. `kick` adds speed, in points a second.
    public func going(to target: CGFloat, response: CGFloat = 0.3, damping: CGFloat = 0.8, kick: CGFloat = 0) -> Spring {
        Spring(value: value, velocity: velocity + kick, target: target, response: response, damping: damping)
    }

    public var isAtRest: Bool { abs(value - target) < 0.05 && abs(velocity) < 1 }

    /// Where it is `dt` seconds later.
    public func stepped(_ dt: CGFloat) -> Spring {
        guard !isAtRest else { return Spring(target) }
        let d = value - target
        let w = 2 * .pi / response, wd = w * (1 - damping * damping).squareRoot()
        let e = exp(-damping * w * dt), c = cos(wd * dt), s = sin(wd * dt)
        let b = (velocity + damping * w * d) / wd
        return Spring(value: target + e * (d * c + b * s),
                      velocity: e * ((b * wd - damping * w * d) * c - (d * wd + damping * w * b) * s),
                      target: target, response: response, damping: damping)
    }
}

/// A rectangle with rounded corners, every side on a spring of its own.
public struct SpringRect: Equatable, Sendable {
    public let x: Spring, y: Spring, width: Spring, height: Spring, radius: Spring

    public init(_ r: CGRect, radius: CGFloat = 0) {
        self.init(x: Spring(r.minX), y: Spring(r.minY), width: Spring(r.width), height: Spring(r.height), radius: Spring(radius))
    }

    private init(x: Spring, y: Spring, width: Spring, height: Spring, radius: Spring) {
        self.x = x; self.y = y; self.width = width; self.height = height; self.radius = radius
    }

    public var rect: CGRect { CGRect(x: x.value, y: y.value, width: max(width.value, 1), height: max(height.value, 1)) }
    public var target: CGRect { CGRect(x: x.target, y: y.target, width: width.target, height: height.target) }
    public var corner: CGFloat { max(radius.value, 0) }
    public var isAtRest: Bool { [x, y, width, height, radius].allSatisfy(\.isAtRest) }

    /// `kick` gives the width a push (and the left edge half of it back), the little wobble of something that lands.
    /// `speed` is how fast it was moving when it was let go, in points a second.
    public func going(to r: CGRect, radius to: CGFloat, response: CGFloat = 0.3, damping: CGFloat = 0.8, kick: CGFloat = 0, speed: CGVector = .zero) -> SpringRect {
        SpringRect(x: x.going(to: r.minX, response: response, damping: damping, kick: speed.dx - kick / 2),
                   y: y.going(to: r.minY, response: response, damping: damping, kick: speed.dy),
                   width: width.going(to: r.width, response: response, damping: damping, kick: kick),
                   height: height.going(to: r.height, response: response, damping: damping),
                   radius: radius.going(to: to, response: response, damping: 0.95))
    }

    public func stepped(_ dt: CGFloat) -> SpringRect {
        SpringRect(x: x.stepped(dt), y: y.stepped(dt), width: width.stepped(dt), height: height.stepped(dt), radius: radius.stepped(dt))
    }
}
