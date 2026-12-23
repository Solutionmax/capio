import AppKit
import CapioCore

/// The private details in one picture: what was found, what is covered and how the covers move. Behind the pill, the
/// selection and the large view. Places are in the points of whoever shows the picture.
@MainActor
final class HideModel: ObservableObject {
    @Published private(set) var found: [PrivateDetail] = []
    /// Covered, apart from what was opened again.
    @Published private(set) var isOn = false
    /// Kinds that are switched off in the menu.
    @Published private(set) var skipped: Set<PrivateKind> = []
    /// What the user uncovered, by what it says: it stays that way when the selection moves or a fresh picture is taken.
    @Published private var opened: Set<String> = []
    @Published var showsMenu = false
    /// The pointer or the keyboard is on Hide: a ring round everything it would cover.
    var isAiming = false { didSet { if isAiming != oldValue { aim() } } }

    /// Hide at once: also what nobody pressed Hide for is covered in what is saved, unless it was taken back.
    var isAuto = false
    private var isDeclined = false
    /// How many marks there were when it was hidden: undo takes the newer ones back first.
    private var marks = 0

    let style = Prefs.covers
    /// Something looks different: draw `area` again.
    var onDraw: () -> Void = {}
    /// Covers came or went.
    var onChange: () -> Void = {}
    /// The movement runs along with this view.
    weak var view: NSView?

    /// How far every cover is shut, and which one opens (from its other side).
    private var shut: [String: Spring] = [:]
    private var rings: [Spring] = []
    private var beam: (from: CGFloat, to: CGFloat, share: CGFloat)?
    private lazy var ticker = Ticker { [weak self] dt in self?.step(dt) ?? false }
    private static let sweep: CGFloat = 0.56, margin: CGFloat = 14, beamHeight: CGFloat = 40
    /// Springs rest by their own measure, which is points: a share of a cover counts as a hundred of them.
    private static let unit: CGFloat = 100

    private func key(_ d: PrivateDetail) -> String { "\(d.kind.rawValue) \(d.text)" }
    private func isCovered(_ d: PrivateDetail) -> Bool { !skipped.contains(d.kind) && !opened.contains(key(d)) }

    /// What is covered on the screen now.
    var covered: [PrivateDetail] { isOn ? found.filter(isCovered) : [] }
    /// Whether what is saved gets covers, also when the reading is not done yet.
    var wantsCovers: Bool { isOn || (isAuto && !isDeclined) }
    /// The covers for a picture in which `details` were read.
    func covers(of details: [PrivateDetail]) -> [PrivateDetail] { wantsCovers ? details.filter(isCovered) : [] }

    /// What was found per kind, in the order of the picture's menu.
    var kinds: [(kind: PrivateKind, count: Int)] {
        PrivateKind.allCases.compactMap { k in
            let n = found.filter { $0.kind == k }.count
            return n > 0 ? (k, n) : nil
        }
    }

    /// What of it is in this area, also when only a part of it is.
    static func inside(_ r: CGRect, _ all: [PrivateDetail]) -> [PrivateDetail] {
        all.filter { let i = $0.box.intersection(r); return i.width > 2 && i.height > 2 }
    }

    // MARK: what happens

    /// The selection is new, moved or read: this is in it now.
    func look(_ next: [PrivateDetail]) {
        guard next != found else { return }
        found = next
        isAiming = false
        if next.isEmpty { showsMenu = false }
        settle()
    }

    /// Everything covered. A line of light goes down once and shuts what it passes.
    func hide(marks count: Int) {
        guard !isOn, let top = found.map(\.box.minY).min(), let bottom = found.map(\.box.maxY).max() else { return }
        opened = []
        skipped = []
        marks = count
        isAiming = false
        isOn = true
        beam = Theme.isCalm ? nil : (top - Self.margin, bottom + Self.margin, 0)
        settle()
    }

    /// Whether the undo was for the covers: they go before marks that are older.
    func undo(marks count: Int) -> Bool {
        guard isOn, count <= marks else { return false }
        open()
        return true
    }

    private func open() {
        isOn = false
        isDeclined = true
        showsMenu = false
        beam = nil
        settle()
    }

    /// A click on a cover opens it, a click on what is open shuts it. False when there is nothing here.
    func toggle(at p: CGPoint) -> Bool {
        guard isOn, let d = found.first(where: { Covers.frame($0.box).contains(p) }), !skipped.contains(d.kind) else { return false }
        if opened.remove(key(d)) == nil { opened.insert(key(d)) }
        settle()
        return true
    }

    func isOver(_ p: CGPoint) -> Bool { isOn && found.contains { Covers.frame($0.box).contains(p) && !skipped.contains($0.kind) } }

    func set(_ kind: PrivateKind, on: Bool) {
        if on { skipped.remove(kind) } else { skipped.insert(kind) }
        settle()
    }

    /// X hides, and then opens the list of what is hidden; the digits are its switches while it is open.
    func pressed(_ chars: String, marks: Int) -> Bool {
        if chars.lowercased() == "x" {
            guard !found.isEmpty else { return false }
            if isOn { showsMenu.toggle() } else { hide(marks: marks) }
            return true
        }
        guard showsMenu, let n = Int(chars), kinds.indices.contains(n - 1) else { return false }
        let kind = kinds[n - 1].kind
        set(kind, on: skipped.contains(kind))
        return true
    }

    /// Another selection: from the start.
    func reset() {
        isOn = false; isDeclined = false; showsMenu = false
        opened = []; skipped = []; found = []; shut = [:]; rings = []; beam = nil
        ticker.stop()
        onDraw()
        onChange()
    }

    // MARK: movement

    private func settle() {
        let on = Set(covered.map(\.id)), all = Set(found.map(\.id))
        shut = shut.filter { all.contains($0.key) }
        for d in found where beam == nil || !on.contains(d.id) {
            let to: CGFloat = on.contains(d.id) ? Self.unit : 0, now = shut[d.id] ?? Spring(0)
            guard now.target != to else { continue }
            shut[d.id] = Theme.isCalm || view?.window == nil ? Spring(to) : to > 0 ? now.going(to: to, response: 0.32, damping: 0.78) : now.going(to: to, response: 0.26, damping: 0.95)
        }
        run()
        onChange()
    }

    private func aim() {
        rings = isAiming && !isOn ? found.map { _ in Spring(Theme.isCalm ? Self.unit : 0) } : []
        ringAge = 0
        run()
    }

    private var ringAge: CGFloat = 0

    private func run() {
        onDraw()
        guard !Theme.isCalm, let view, view.window != nil else { return }
        ticker.run(in: view)
    }

    private func step(_ dt: CGFloat) -> Bool {
        if var b = beam {
            b.share = min(b.share + dt / Self.sweep, 1)
            let y = b.from + (b.to - b.from) * b.share
            for d in covered where d.box.minY <= y && (shut[d.id]?.target ?? 0) == 0 { shut[d.id] = (shut[d.id] ?? Spring(0)).going(to: Self.unit, response: 0.32, damping: 0.78) }
            beam = b.share < 1 ? b : nil
        }
        shut = shut.mapValues { $0.stepped(dt) }
        ringAge += dt
        // One after the other, from the top.
        for i in rings.indices {
            if rings[i].target == 0, ringAge >= CGFloat(i) * 0.022 { rings[i] = rings[i].going(to: Self.unit, response: 0.28, damping: 0.6) }
            rings[i] = rings[i].stepped(dt)
        }
        onDraw()
        return beam != nil || shut.values.contains { !$0.isAtRest } || rings.contains { !$0.isAtRest || $0.target == 0 }
    }

    /// Whether every cover is where it belongs (the scenes wait for it).
    var isAtRest: Bool { beam == nil && shut.values.allSatisfy(\.isAtRest) }

    // MARK: drawing

    /// The covers as they are now, for a context in the points of the picture.
    func drawCovers(in ctx: CGContext) {
        let on = Set(covered.map(\.id))
        for d in found {
            guard let k = shut[d.id].map({ $0.value / Self.unit }), k > 0.001 else { continue }
            if on.contains(d.id) { Covers.draw(d, style: style, shut: k, in: ctx); continue }
            // It opens to the right.
            let r = Covers.frame(d.box)
            ctx.saveGState()
            ctx.clip(to: CGRect(x: r.maxX - r.width * k, y: r.minY, width: r.width * k, height: r.height))
            Covers.draw(d, style: style, in: ctx)
            ctx.restoreGState()
        }
    }

    /// The rings and the line of light, only for the eye. `area`: the picture. `line`: one point of the screen.
    func drawLight(in ctx: CGContext, area: CGRect, line: CGFloat = 1) {
        for (d, ring) in zip(found, rings) where ring.value > 1 {
            let k = ring.value / Self.unit, scale = 1.12 - 0.12 * k, r = Covers.frame(d.box)
            let q = r.insetBy(dx: r.width * (1 - scale) / 2, dy: r.height * (1 - scale) / 2)
            ctx.setAlpha(min(k, 1))
            for (out, color) in [(3 * line, CGColor(gray: 1, alpha: 0.9)), (line, Theme.accent.cgColor)] {
                let o = q.insetBy(dx: -out, dy: -out), c = min(Covers.radius + out, o.width / 2, o.height / 2)
                ctx.addPath(CGPath(roundedRect: o, cornerWidth: c, cornerHeight: c, transform: nil))
                ctx.setLineWidth(2 * line)
                ctx.setStrokeColor(color)
                ctx.strokePath()
            }
            ctx.setAlpha(1)
        }
        guard let beam, let glow = Theme.accent.usingColorSpace(.sRGB)?.cgColor,
              let shade = CGGradient(colorsSpace: nil, colors: [glow.copy(alpha: 0) ?? glow, glow.copy(alpha: 0.22) ?? glow] as CFArray, locations: nil) else { return }
        let y = beam.from + (beam.to - beam.from) * beam.share, h = Self.beamHeight * line
        ctx.saveGState()
        ctx.setAlpha(sqrt(sin(.pi * beam.share)))
        ctx.clip(to: CGRect(x: area.minX, y: y - h, width: area.width, height: h + 2 * line))
        ctx.drawLinearGradient(shade, start: CGPoint(x: 0, y: y - h), end: CGPoint(x: 0, y: y), options: [])
        ctx.setFillColor(glow)
        ctx.fill(CGRect(x: area.minX, y: y, width: area.width, height: 2 * line))
        ctx.restoreGState()
    }
}
