import CoreGraphics

/// What Full page scrolls when it is picked for a selection that is already there.
public enum PageFrame {
    /// The window around the selection, because a page is as large as its window. A selection that is most of its window
    /// already stays: that is somebody who left out the bars and sidebars on purpose.
    public static func around(_ area: CGRect, picked: Bool, windows: [CGRect], in bounds: CGRect) -> CGRect {
        let middle = CGPoint(x: area.midX, y: area.midY)
        guard let window = windows.first(where: { $0.contains(middle) })?.intersection(bounds) else { return area }
        if picked, area != bounds { return area }
        if window.contains(area), area.width * area.height > window.width * window.height * 0.4 { return area }
        return window
    }
}
