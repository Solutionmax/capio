import CoreGraphics

public enum Flatten {
    /// The picture on a white background, for formats without transparency (a window shadow on white for JPEG).
    public static func onWhite(_ image: CGImage) -> CGImage? {
        let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
        let r = CGRect(x: 0, y: 0, width: image.width, height: image.height)
        ctx.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
        ctx.fill(r)
        ctx.draw(image, in: r)
        return ctx.makeImage()
    }
}

/// A window picture with a shadow drawn around it, like macOS gives its windows. ScreenCaptureKit can add the shadow
/// itself, but then it shrinks the window to fit the old size, which makes text soft; this keeps every pixel.
public enum WindowShadow {
    /// Room around the window in points, as much as the macOS shadow takes (measured on a Finder window).
    public static let left: CGFloat = 56, top: CGFloat = 36, right: CGFloat = 56, bottom: CGFloat = 72

    public static func add(to window: CGImage, scale: CGFloat) -> CGImage? {
        let l = Int((left * scale).rounded()), t = Int((top * scale).rounded())
        let r = Int((right * scale).rounded()), b = Int((bottom * scale).rounded())
        let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(data: nil, width: window.width + l + r, height: window.height + t + b, bitsPerComponent: 8,
                                  bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        // Shadows are in pixels, not points; CG's y runs up, so a negative offset falls downwards.
        ctx.setShadow(offset: CGSize(width: 0, height: -18 * scale), blur: 50 * scale, color: CGColor(red: 0, green: 0, blue: 0, alpha: 0.5))
        ctx.draw(window, in: CGRect(x: l, y: b, width: window.width, height: window.height))
        return ctx.makeImage()
    }

    /// `picture` with the see through corners of `shape`, a capture of the same window at the same size.
    /// Nil when the sizes differ, so a mismatched shape never cuts into the picture.
    public static func cutCorners(_ picture: CGImage, like shape: CGImage) -> CGImage? {
        guard picture.width == shape.width, picture.height == shape.height else { return nil }
        let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(data: nil, width: picture.width, height: picture.height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        let r = CGRect(x: 0, y: 0, width: picture.width, height: picture.height)
        ctx.draw(shape, in: r)
        ctx.setBlendMode(.sourceIn)
        ctx.draw(picture, in: r)
        return ctx.makeImage()
    }
}
