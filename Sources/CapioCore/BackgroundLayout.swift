import CoreGraphics
import Foundation

/// What lies behind a screenshot. The raw value is what is remembered.
public enum BackgroundFill: String, CaseIterable, Codable, Sendable {
    case morning, lavender, sea, coral, sage, white, dark, own

    public var title: String {
        switch self {
        case .morning: "Morning"
        case .lavender: "Lavender"
        case .sea: "Sea"
        case .coral: "Coral"
        case .sage: "Sage"
        case .white: "White"
        case .dark: "Dark"
        case .own: "From the picture"
        }
    }

    /// From the top left to the bottom right.
    fileprivate var stops: [RGBA] {
        switch self {
        case .morning: [RGBA(hex: 0xFFE9D6), RGBA(hex: 0xF6BFB4), RGBA(hex: 0xB9A2DC)]
        case .lavender: [RGBA(hex: 0xDDE0FF), RGBA(hex: 0xA5A6FA), RGBA(hex: 0x635DE8)]
        case .sea: [RGBA(hex: 0xD7F0EC), RGBA(hex: 0x86C3C9), RGBA(hex: 0x2C7089)]
        case .coral: [RGBA(hex: 0xFFE3D3), RGBA(hex: 0xFFAA8C), RGBA(hex: 0xE35B45)]
        case .sage: [RGBA(hex: 0xEFF2E3), RGBA(hex: 0xBDCDA9), RGBA(hex: 0x71906F)]
        case .white: [RGBA(hex: 0xFFFFFF), RGBA(hex: 0xFCFCFD), RGBA(hex: 0xF1F3F5)]
        case .dark, .own: [RGBA(hex: 0x3A424C), RGBA(hex: 0x232930), RGBA(hex: 0x14181D)]
        }
    }
}

/// How a screenshot lies on its background. `space` and `corners` are shares of the picture, so the same style looks the
/// same on a small and on a large one.
public struct BackgroundChoice: Codable, Equatable, Sendable {
    public var fill: BackgroundFill
    public var space: Double
    public var corners: Double
    public var hasShadow: Bool

    public static let spaces = 0.03...0.28, allCorners = 0.0...0.06

    public init(fill: BackgroundFill = .lavender, space: Double = 0.11, corners: Double = 0.022, hasShadow: Bool = true) {
        self.fill = fill
        self.space = min(max(space.isFinite ? space : 0.11, Self.spaces.lowerBound), Self.spaces.upperBound)
        self.corners = min(max(corners.isFinite ? corners : 0.022, Self.allCorners.lowerBound), Self.allCorners.upperBound)
        self.hasShadow = hasShadow
    }

    /// What was remembered, or nil when it makes no sense any more.
    public init?(data: Data?) {
        guard let data, let old = try? JSONDecoder().decode(BackgroundChoice.self, from: data) else { return nil }
        self.init(fill: old.fill, space: old.space, corners: old.corners, hasShadow: old.hasShadow)
    }

    public var data: Data? { try? JSONEncoder().encode(self) }
}

/// Where everything is, in the points of the picture. The large view and the file both follow this.
public struct BackgroundLayout: Equatable, Sendable {
    public struct Shadow: Equatable, Sendable { public let down: CGFloat, blur: CGFloat, alpha: CGFloat }

    /// With the background.
    public let size: CGSize
    public let picture: CGRect
    public let corner: CGFloat
    /// A wide soft one and a small one close to the edge. None: empty.
    public let shadows: [Shadow]

    /// `isCut`: the picture has see through edges (a window with its own corners and shadow). It keeps those and gets no others.
    /// `whole`: the size of all of it, when only a part of a long picture is on the screen; that part gets the same edge.
    public init(picture size: CGSize, whole: CGSize? = nil, style: BackgroundChoice, isCut: Bool) {
        let all = whole ?? size, unit = min(max(min(all.width, all.height), 240), 1_200), space = (unit * style.space).rounded()
        self.size = CGSize(width: size.width + 2 * space, height: size.height + 2 * space)
        picture = CGRect(x: space, y: space, width: size.width, height: size.height)
        corner = isCut ? 0 : min(unit * style.corners, min(size.width, size.height) / 2)
        // No wider than there is room for, or it is cut off at the edge.
        let blur = min(unit * 0.06, space * 0.9)
        shadows = isCut || !style.hasShadow ? [] : [Shadow(down: blur * 0.36, blur: blur, alpha: 0.30), Shadow(down: unit * 0.0015, blur: unit * 0.006, alpha: 0.18)]
    }
}

public enum BackgroundPainter {
    /// Whether a picture has see through edges: one of its corners is not all there.
    public static func isCut(_ image: CGImage) -> Bool {
        guard ![.none, .noneSkipFirst, .noneSkipLast].contains(image.alphaInfo) else { return false }
        let w = image.width, h = image.height
        return [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].contains { x, y in
            var pixel = [UInt8](repeating: 0, count: 4)
            guard let dot = image.cropping(to: CGRect(x: x, y: y, width: 1, height: 1)), let space = CGColorSpace(name: CGColorSpace.sRGB) else { return false }
            return pixel.withUnsafeMutableBytes { p in
                guard let ctx = CGContext(data: p.baseAddress, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
                ctx.draw(dot, in: CGRect(x: 0, y: 0, width: 1, height: 1))
                return p[3] < 250
            }
        }
    }

    /// The picture on its background, with every pixel it had.
    public static func render(_ image: CGImage, scale: CGFloat, style: BackgroundChoice) -> CGImage? {
        let k = max(scale, 0.1), isCut = isCut(image)
        let layout = BackgroundLayout(picture: CGSize(width: CGFloat(image.width) / k, height: CGFloat(image.height) / k), style: style, isCut: isCut)
        let space = (layout.picture.minX * k).rounded(), w = image.width + 2 * Int(space), h = image.height + 2 * Int(space)
        guard let ctx = context(w, h) else { return nil }
        let all = CGRect(x: 0, y: 0, width: w, height: h), at = CGRect(x: space, y: space, width: CGFloat(image.width), height: CGFloat(image.height))
        fill(style.fill, of: image, in: all, ctx)
        let edge = CGPath(roundedRect: at, cornerWidth: layout.corner * k, cornerHeight: layout.corner * k, transform: nil)
        for s in layout.shadows {
            ctx.saveGState()
            ctx.setShadow(offset: CGSize(width: 0, height: -s.down * k), blur: s.blur * k, color: CGColor(srgbRed: 0.03, green: 0.06, blue: 0.1, alpha: s.alpha))
            ctx.addPath(edge)
            ctx.setFillColor(CGColor(gray: 0.5, alpha: 1))
            ctx.fillPath()
            ctx.restoreGState()
        }
        if layout.corner > 0 { ctx.addPath(edge); ctx.clip() }
        ctx.interpolationQuality = .none // pixel for pixel
        ctx.draw(image, in: at)
        return ctx.makeImage()
    }

    /// Only what is behind it, small: it is all soft, the large view stretches it.
    public static func swatch(_ fill: BackgroundFill, of image: CGImage?, size: CGSize) -> CGImage? {
        guard let ctx = context(max(Int(size.width), 1), max(Int(size.height), 1)) else { return nil }
        self.fill(fill, of: image, in: CGRect(x: 0, y: 0, width: ctx.width, height: ctx.height), ctx)
        return ctx.makeImage()
    }

    private static func context(_ w: Int, _ h: Int) -> CGContext? {
        CGColorSpace(name: CGColorSpace.sRGB).flatMap { CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0, space: $0, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) }
    }

    /// In a context with its origin at the bottom left.
    private static func fill(_ fill: BackgroundFill, of image: CGImage?, in r: CGRect, _ ctx: CGContext) {
        let stops = fill == .own ? image.flatMap(own) ?? fill.stops : fill.stops
        let c = stops.map(\.cgColor), space = CGColorSpace(name: CGColorSpace.sRGB)
        guard let line = CGGradient(colorsSpace: space, colors: c as CFArray, locations: [0, 0.5, 1]),
              let light = CGGradient(colorsSpace: space, colors: [stops[0].with(alpha: 0.85).cgColor, stops[0].with(alpha: 0).cgColor] as CFArray, locations: [0, 1]),
              let deep = CGGradient(colorsSpace: space, colors: [stops[2].with(alpha: 0.55).cgColor, stops[2].with(alpha: 0).cgColor] as CFArray, locations: [0, 1]) else { return }
        let far: CGGradientDrawingOptions = [.drawsBeforeStartLocation, .drawsAfterEndLocation], long = max(r.width, r.height)
        ctx.drawLinearGradient(line, start: CGPoint(x: r.minX, y: r.maxY), end: CGPoint(x: r.maxX, y: r.minY), options: far)
        // Light from the top left and depth at the bottom right: a straight gradient looks flat.
        ctx.drawRadialGradient(light, startCenter: CGPoint(x: r.minX + r.width * 0.18, y: r.maxY - r.height * 0.08), startRadius: 0, endCenter: CGPoint(x: r.minX + r.width * 0.18, y: r.maxY - r.height * 0.08), endRadius: long * 0.6, options: [])
        ctx.drawRadialGradient(deep, startCenter: CGPoint(x: r.maxX, y: r.minY + r.height * 0.15), startRadius: 0, endCenter: CGPoint(x: r.maxX, y: r.minY + r.height * 0.15), endRadius: long * 0.55, options: [])
    }

    /// Three shades of the colour that says most in the picture. A blurred copy would do too, but on a page that is mostly white
    /// it is grey with spots.
    private static func own(_ image: CGImage) -> [RGBA]? {
        let side = 48
        guard let ctx = context(side, side) else { return nil }
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: side, height: side))
        ctx.interpolationQuality = .high
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
        guard let data = ctx.data else { return nil }
        let p = data.assumingMemoryBound(to: UInt8.self), row = ctx.bytesPerRow
        var weights = [CGFloat](repeating: 0, count: 24), hues = weights, all: CGFloat = 0
        for y in 0..<side { for x in 0..<side {
            let at = y * row + x * 4, c = RGBA(r: CGFloat(p[at]) / 255, g: CGFloat(p[at + 1]) / 255, b: CGFloat(p[at + 2]) / 255).hsb
            // Dark and pale colours look like none.
            let weight = c.s * c.s * c.b, slot = min(Int(c.h * 24), 23)
            weights[slot] += weight
            hues[slot] += weight * c.h
            all += weight
        } }
        guard all / CGFloat(side * side) > 0.004, let best = weights.indices.max(by: { weights[$0] < weights[$1] }), weights[best] > 0 else {
            return [RGBA(hex: 0xEEF0F2), RGBA(hex: 0xBFC6CD), RGBA(hex: 0x7F8A95)] // black, white and grey
        }
        let h = hues[best] / weights[best]
        return [RGBA(h: h, s: 0.12, b: 0.98), RGBA(h: h, s: 0.38, b: 0.88), RGBA(h: h, s: 0.66, b: 0.62)]
    }
}
