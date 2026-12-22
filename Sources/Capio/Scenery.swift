import CapioCore
import CoreGraphics
import SwiftUI

/// The small landscape behind the pictures in the settings and the update window: folded ribbons in morning light.
struct Scenery: View {
    var body: some View {
        if let image = Self.image { Image(decorative: image, scale: 1).resizable().interpolation(.high) } else { Color.teal }
    }

    private static let ribbons: [UInt32] = [0xF2C4A8, 0xEE9C73, 0xD96F58, 0x5E8F9B, 0x2F7486, 0x1C566A, 0x103D50, 0x0A2A3A]

    static let image: CGImage? = draw(width: 960, height: 600)

    private static func draw(width: Int, height: Int) -> CGImage? {
        let space = CGColorSpace(name: CGColorSpace.sRGB)!, w = CGFloat(width), h = CGFloat(height)
        guard let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: space,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.translateBy(x: 0, y: h)
        ctx.scaleBy(x: 1, y: -1) // from the top down, like the numbers below
        let fill = { (colors: [RGBA], from: CGFloat, to: CGFloat) in
            guard let g = CGGradient(colorsSpace: space, colors: colors.map(\.cgColor) as CFArray, locations: nil) else { return }
            ctx.drawLinearGradient(g, start: CGPoint(x: w * 0.4, y: from), end: CGPoint(x: w * 0.6, y: to), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
        }
        fill([0x7FB9CE, 0xBFDDDD, 0xF3DCCB].map { RGBA(hex: $0) }, 0, h * 0.55)
        for (i, hex) in ribbons.enumerated() {
            let k = CGFloat(i) / CGFloat(ribbons.count - 1), n = CGFloat(i)
            let edge = { (u: CGFloat) -> CGFloat in
                let wave = 0.13 * sin(u * (3.1 + k * 1.3) + 1.1 + n * 0.83) * (1 - 0.35 * k), ripple = 0.045 * sin(u * 7.3 + n * 1.9)
                return h * (0.40 + k * 0.47 + wave + ripple)
            }
            let path = CGMutablePath()
            path.addLines(between: (0...60).map { CGPoint(x: w * CGFloat($0) / 60, y: edge(CGFloat($0) / 60)) } + [CGPoint(x: w, y: h), CGPoint(x: 0, y: h)])
            path.closeSubpath()
            let color = RGBA(hex: hex)
            ctx.saveGState()
            // The fold above lies in its shadow.
            ctx.setShadow(offset: CGSize(width: 0, height: 10), blur: 34, color: CGColor(srgbRed: 0.03, green: 0.12, blue: 0.18, alpha: 0.45))
            ctx.addPath(path)
            ctx.setFillColor(color.cgColor)
            ctx.fillPath()
            ctx.restoreGState()
            ctx.saveGState()
            ctx.addPath(path)
            ctx.clip()
            let top = (0...20).map { edge(CGFloat($0) / 20) }.min() ?? 0
            fill([color.lighter(0.3), color.lighter(0.06), color], top, top + h * 0.26)
            ctx.restoreGState()
        }
        return ctx.makeImage()
    }
}

private extension RGBA {
    func lighter(_ t: CGFloat) -> RGBA { RGBA(r: r + (1 - r) * t, g: g + (0.95 - g) * t, b: b + (0.88 - b) * t) }
}

/// The landscape, cut so that a part of it fills the view: `zoom` times as wide as the view, `at` 0 to 1 from the left and the top.
struct SceneryPart: View {
    let zoom: CGFloat
    let at: UnitPoint

    var body: some View {
        GeometryReader { g in
            let w = g.size.width * zoom, h = w * 0.625
            Scenery().frame(width: w, height: h).offset(x: (g.size.width - w) * at.x, y: (g.size.height - h) * at.y)
        }
        .clipped().accessibilityHidden(true)
    }
}
