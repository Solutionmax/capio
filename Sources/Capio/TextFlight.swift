import AppKit
import CapioCore

/// Words on their way from the picture to the card: every line comes loose, one after the other, and takes its place there.
@MainActor
enum TextFlight {
    struct Piece { let image: CGImage; let from: NSRect; let isCode: Bool }

    private static var sheet: FlyingLines?
    /// More than this cannot be followed; the rest is just there.
    private static let most = 30

    /// The lines (and the code) cut out of `image`, which is a picture of `area` in view points, at `place` on the screen.
    static func pieces(_ grabbed: GrabbedText, image: CGImage, area: CGRect, place: NSRect, scale: CGFloat) -> [Piece] {
        let boxes = grabbed.lines.prefix(most).map { ($0.box.insetBy(dx: -2, dy: -1), false) } + (grabbed.code.map { [($0.box, true)] } ?? [])
        return boxes.compactMap { box, isCode in
            guard let cut = image.cropping(to: SelectionMath.pixelRect(box.offsetBy(dx: -area.minX, dy: -area.minY), scale: scale)) else { return nil }
            return Piece(image: cut, from: NSRect(x: place.minX + box.minX - area.minX, y: place.maxY - (box.maxY - area.minY), width: box.width, height: box.height), isCode: isCode)
        }
    }

    /// `isWrapped`: on the card they are one line that runs on. `arrived` hears how much of them is there, 0 to 1.
    static func launch(_ pieces: [Piece], to card: NSRect, isWrapped: Bool, on screen: NSScreen, arrived: @escaping (CGFloat) -> Void) {
        cancel()
        guard !pieces.isEmpty, screen.frame.contains(pieces[0].from.origin) else { arrived(1); return }
        sheet = FlyingLines(pieces, to: card, isWrapped: isWrapped, on: screen) { share in
            arrived(share)
            if share >= 1 { sheet = nil }
        }
    }

    static func cancel() {
        sheet?.close()
        sheet = nil
    }
}

@MainActor
private final class FlyingLines {
    private struct Line {
        let layer: CALayer, backing: CALayer, size: CGSize, start: CGFloat
        var x: Spring, y: Spring, scale: Spring, up: Spring
        let to: CGPoint, end: CGFloat
        var isOff = false
    }

    private let panel = GlassPanel(level: NSWindow.Level(rawValue: NSWindow.Level.statusBar.rawValue + 1))
    private var lines: [Line] = []
    private var age: CGFloat = 0
    private let arrived: (CGFloat) -> Void
    private lazy var ticker = Ticker { [weak self] dt in self?.step(dt) ?? false }
    /// Springs rest by points: a share counts as a hundred of them.
    private static let unit: CGFloat = 100, flight: CGFloat = 0.46, lift: CGFloat = 36

    init(_ pieces: [TextFlight.Piece], to card: NSRect, isWrapped: Bool, on screen: NSScreen, arrived: @escaping (CGFloat) -> Void) {
        self.arrived = arrived
        panel.ignoresMouseEvents = true
        let view = NSView(frame: NSRect(origin: .zero, size: screen.frame.size)), o = screen.frame.origin
        view.wantsLayer = true
        panel.contentView = view
        panel.setFrame(screen.frame, display: false)
        let gap = min(0.042, 0.26 / CGFloat(pieces.count)), inset = TextCardView.inset, room = max(Int((card.height - inset.top - inset.bottom) / TextCardView.line), 1)
        let isLink = pieces.allSatisfy(\.isCode)
        for (i, p) in pieces.enumerated() {
            let from = p.from.offsetBy(dx: -o.x, dy: -o.y), side = isLink ? 72 : TextCardView.codeSide
            // Text on the card is 15 points: about as high as its line in the picture. All of one long line land on the rows there are.
            let k = p.isCode ? side / max(from.width, from.height) : min(18 / from.height, (CardView.width - inset.left - inset.right) / from.width)
            let row = isWrapped ? i * room / pieces.count : min(i, room - 1), w = from.width * k, h = from.height * k
            let left = p.isCode && !isLink ? card.maxX - inset.right - side : card.minX + inset.left
            let top = card.maxY - inset.top - (p.isCode ? 0 : CGFloat(row) * TextCardView.line + (TextCardView.line - h) / 2)
            let layer = CALayer(), backing = CALayer()
            layer.contents = p.image
            layer.bounds = CGRect(origin: .zero, size: from.size)
            layer.cornerRadius = 5
            layer.masksToBounds = true
            backing.backgroundColor = Theme.accent.withAlphaComponent(0.24).cgColor
            backing.frame = layer.bounds
            backing.opacity = p.isCode ? 0 : 1
            layer.addSublayer(backing)
            view.layer?.addSublayer(layer)
            lines.append(Line(layer: layer, backing: backing, size: from.size, start: CGFloat(i) * gap, x: Spring(from.midX), y: Spring(from.midY), scale: Spring(Self.unit), up: Spring(0),
                              to: CGPoint(x: left + w / 2 - o.x, y: top - h / 2 - o.y), end: k * Self.unit))
        }
        put()
        panel.orderFrontRegardless()
        ticker.run(in: view)
    }

    private func step(_ dt: CGFloat) -> Bool {
        age += dt
        for i in lines.indices {
            if !lines[i].isOff, age >= lines[i].start {
                let l = lines[i]
                lines[i].isOff = true
                lines[i].x = l.x.going(to: l.to.x, response: Self.flight * 1.08, damping: 0.86)
                lines[i].y = l.y.going(to: l.to.y, response: Self.flight * 0.9, damping: 0.86)
                lines[i].scale = l.scale.going(to: l.end, response: Self.flight, damping: 0.9)
                lines[i].up = l.up.going(to: 0, response: Self.flight, damping: 0.7, kick: Self.lift * 12)
            }
            lines[i].x = lines[i].x.stepped(dt); lines[i].y = lines[i].y.stepped(dt)
            lines[i].scale = lines[i].scale.stepped(dt); lines[i].up = lines[i].up.stepped(dt)
        }
        put()
        let there = lines.filter { age > $0.start + Self.flight * 1.05 }.count
        arrived(CGFloat(there) / CGFloat(lines.count))
        guard there < lines.count else { close(); return false }
        return true
    }

    private func put() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for l in lines {
            let way = min(max((age - l.start) / Self.flight, 0), 1.2)
            l.layer.position = CGPoint(x: l.x.value, y: l.y.value + l.up.value)
            l.layer.setAffineTransform(CGAffineTransform(scaleX: l.scale.value / Self.unit, y: l.scale.value / Self.unit))
            // The backing melts away on the card, and then the words themselves are there.
            l.layer.opacity = Float(1 - min(max((way - 0.85) / 0.25, 0), 1))
        }
        CATransaction.commit()
    }

    func close() {
        ticker.stop()
        panel.orderOut(nil)
    }
}
