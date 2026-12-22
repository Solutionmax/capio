import AppKit
import QuartzCore
import SwiftUI

extension Theme {
    /// Nothing moves: the user asked macOS for less movement, or nothing is on a screen (the snapshot run draws where a move ends).
    static var isCalm: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion || Backdrop.isFlat }
}

/// Calls back for every frame of the screen until the step says there is nothing left to do. For what SwiftUI does not
/// move: the edge of the selection, the windows of the bar and the webcam.
@MainActor
final class Ticker: NSObject {
    private var link: CADisplayLink?
    private var last: CFTimeInterval = 0
    private let step: (CGFloat) -> Bool

    /// `step` gets the seconds since the frame before and returns whether there is more to come.
    init(_ step: @escaping (CGFloat) -> Bool) { self.step = step }

    func run(in view: NSView) {
        guard link == nil else { return }
        last = 0
        let l = view.displayLink(target: self, selector: #selector(tick))
        l.add(to: .main, forMode: .common)
        link = l
    }

    func stop() {
        link?.invalidate() // lets go of this object too
        link = nil
    }

    @objc private func tick(_ l: CADisplayLink) {
        let now = l.targetTimestamp
        // A frame that came late must not make a spring jump.
        let dt = last == 0 ? l.duration : min(now - last, 0.05)
        last = now
        if !step(CGFloat(dt)) { stop() }
    }
}
