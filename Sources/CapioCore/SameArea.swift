import CoreGraphics
import CoreText
import Foundation

/// The last area of every screen, for the same picture once more. Kept in the preferences.
public struct LastAreas: Codable, Equatable, Sendable {
    /// Of a screen by its name, in view points (top left origin).
    private let areas: [String: CGRect]
    private let last: String?

    public init() { areas = [:]; last = nil }
    private init(areas: [String: CGRect], last: String?) { self.areas = areas; self.last = last }

    public func keeping(_ area: CGRect, on screen: String) -> LastAreas {
        LastAreas(areas: areas.merging([screen: area]) { _, new in new }, last: screen)
    }

    /// The one on the screen with the pointer, else the very last one. Nil when that screen is gone or the area no longer fits on it.
    /// `screens`: the ones there are now, with their size.
    public func pick(pointer: String?, screens: [String: CGSize]) -> (screen: String, area: CGRect)? {
        guard let screen = [pointer, last].compactMap({ $0 }).first(where: { areas[$0] != nil }), let area = areas[screen], let size = screens[screen],
              area.width >= 1, area.height >= 1, CGRect(origin: .zero, size: size).insetBy(dx: -0.5, dy: -0.5).contains(area) else { return nil }
        return (screen, area)
    }

    public init(stored: Data?) { self = stored.flatMap { try? JSONDecoder().decode(LastAreas.self, from: $0) } ?? LastAreas() }
    public var stored: Data? { try? JSONEncoder().encode(self) }
}

/// Two pictures of the same area as one: wide ones under each other, tall ones side by side, each with its name in a corner.
public enum BeforeAfter {
    public static let gap: CGFloat = 14
    private static let inset: CGFloat = 14, tagHeight: CGFloat = 30

    /// In points, top left origin.
    public static func layout(_ size: CGSize) -> (size: CGSize, before: CGRect, after: CGRect) {
        let first = CGRect(origin: .zero, size: size)
        if size.width > size.height {
            return (CGSize(width: size.width, height: 2 * size.height + gap), first, first.offsetBy(dx: 0, dy: size.height + gap))
        }
        return (CGSize(width: 2 * size.width + gap, height: size.height), first, first.offsetBy(dx: size.width + gap, dy: 0))
    }

    /// Nil when they are not the same size. `scale`: pixels per point.
    public static func picture(before: CGImage, after: CGImage, scale: CGFloat) -> CGImage? {
        guard before.width == after.width, before.height == after.height, scale > 0 else { return nil }
        // In whole pixels, or a line of the white between them would show in one of the two.
        let gap = Int((Self.gap * scale).rounded()), isWide = before.width > before.height
        let width = isWide ? before.width : 2 * before.width + gap, height = isWide ? 2 * before.height + gap : before.height
        guard let ctx = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0, space: after.colorSpace.flatMap { $0.model == .rgb ? $0 : nil } ?? CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
        ctx.draw(before, in: CGRect(x: 0, y: height - before.height, width: before.width, height: before.height))
        ctx.draw(after, in: CGRect(x: isWide ? 0 : width - after.width, y: 0, width: after.width, height: after.height))
        ctx.translateBy(x: 0, y: CGFloat(height))
        ctx.scaleBy(x: scale, y: -scale)
        let places = layout(CGSize(width: CGFloat(before.width) / scale, height: CGFloat(before.height) / scale))
        for (name, r) in [("Before", places.before), ("After", places.after)] { tag(name, at: CGPoint(x: r.minX + inset, y: r.minY + inset), in: ctx) }
        return ctx.makeImage()
    }

    private static func tag(_ name: String, at p: CGPoint, in ctx: CGContext) {
        let font = AnnotationRenderer.boldFont(14), line = AnnotationRenderer.makeLine(name, font: font)
        let width = CGFloat(CTLineGetTypographicBounds(line, nil, nil, nil)), r = CGRect(x: p.x, y: p.y, width: width + 26, height: tagHeight)
        ctx.addPath(AnnotationRenderer.rounded(r, tagHeight / 2))
        ctx.setFillColor(CGColor(srgbRed: 12 / 255, green: 20 / 255, blue: 27 / 255, alpha: 0.88))
        ctx.fillPath()
        ctx.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        ctx.textPosition = CGPoint(x: r.minX + 13, y: r.midY + CTFontGetCapHeight(font) / 2)
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        CTLineDraw(line, ctx)
    }
}
