import AppKit
import CapioCore
import SwiftUI

/// The picture of a step as PNG: thirty of them in raw pixels would fill the memory.
final class StepShot: @unchecked Sendable {
    let png: Data
    /// In points of the screen it was taken of.
    let size: CGSize
    let scale: CGFloat

    init?(_ image: CGImage, scale: CGFloat) {
        guard let png = Exporter.png(image, scale: scale) else { return nil }
        self.png = png
        self.scale = scale
        size = CGSize(width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale)
    }

    func image() -> CGImage? { CGImageSourceCreateWithData(png as CFData, nil).flatMap { CGImageSourceCreateImageAtIndex($0, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary) } }
}

struct GuideStep: Identifiable {
    let id: UUID
    var press: StepPress
    let shot: StepShot
    /// In points of the picture, as is the window in it.
    let click: CGPoint
    let window: CGRect?
    let app: SourceApp?
    /// What is round the click, for the place of the arrow.
    let busy: [CGFloat]
    /// What the user typed; nil is the title Capio made.
    var title: String?
    var note = ""
    /// The whole window instead of the part round the click.
    var isWhole = false
}

struct Guide {
    var head = ""
    var steps: [GuideStep] = []
}

/// A guide while it is looked at and changed. What is on the page comes from here, for the screen and for the files.
@MainActor
final class StepModel: ObservableObject {
    struct Typing: Equatable { let step: UUID?; let kind: StepText }
    enum Done { case copied, picture, pdf }

    @Published private(set) var guide: Guide { didSet { forget() } }
    /// The words that were clicked, in points of the picture. They come a moment after the step itself.
    @Published private(set) var labels: [UUID: TextLine]
    /// Every private detail, for the steps that were read; `opened` are the covers the user took off.
    @Published private(set) var details: [UUID: [PrivateDetail]] = [:] { didSet { forget() } }
    @Published private var opened: Set<String> = [] { didSet { forget() } }
    @Published private(set) var hides = false { didSet { forget() } }
    @Published private(set) var isReading = false
    /// A picture could not be read, so what is private in it is not covered.
    @Published private(set) var isUnread = false
    @Published private(set) var typing: Typing?
    /// The step the keys are about.
    @Published var picked: UUID?
    /// "Discard this guide?" instead of the buttons.
    @Published var asks = false
    @Published var isMaking = false
    @Published private(set) var done: Done?
    @Published private var before: [Guide] = []
    /// Nothing changed since it was copied or saved.
    @Published private(set) var isTaken = false
    let covers = Prefs.covers

    init(_ guide: Guide, labels: [UUID: TextLine] = [:]) {
        self.guide = guide
        self.labels = labels
    }

    var hasUnsaved: Bool { !guide.steps.isEmpty && !isTaken }
    var canUndo: Bool { !before.isEmpty }

    /// Told twice, before and after (see `BarModel.change`).
    private func move(_ body: () -> Void) {
        withAnimation(Theme.spring(0.36, damping: 0.86)) { body(); objectWillChange.send() }
    }

    // MARK: changing it

    private func change(_ body: (inout Guide) -> Void) {
        before = before.suffix(99) + [guide]
        isTaken = false
        move { body(&guide) }
    }

    func undo() {
        guard let last = before.last else { return }
        endTyping()
        isTaken = false
        move { guide = last; before.removeLast() }
        if hides { Task { await read() } } // a step that came back may not be read yet
    }

    func delete(_ id: UUID) {
        guard let i = index(id) else { return }
        endTyping()
        let next = guide.steps.indices.contains(i + 1) ? guide.steps[i + 1].id : guide.steps.dropLast().last?.id
        change { $0.steps.remove(at: i) }
        if picked == id { if let next { show(next) } else { picked = nil } }
    }

    func shift(_ id: UUID, by d: Int) {
        guard let i = index(id), guide.steps.indices.contains(i + d) else { return }
        endTyping()
        change { $0.steps.swapAt(i, i + d) }
        if picked == id { picked = nil; show(id) }
    }

    func toggleWhole(_ id: UUID) {
        guard let i = index(id), StepCrop.isLarge(guide.steps[i].shot.size) else { return }
        change { $0.steps[i].isWhole.toggle() }
    }

    func index(_ id: UUID) -> Int? { guide.steps.firstIndex { $0.id == id } }

    /// Another step for the keys: the next one, or the first.
    func pick(_ d: Int) {
        guard !guide.steps.isEmpty else { return }
        let i = picked.flatMap(index).map { min(max($0 + d, 0), guide.steps.count - 1) } ?? (d > 0 ? 0 : guide.steps.count - 1)
        show(guide.steps[i].id)
    }

    /// Picks it, and the page scrolls to it. A step that is clicked is in view already.
    func show(_ id: UUID) {
        wantsToShow = true
        picked = id
        DispatchQueue.main.async { [weak self] in self?.wantsToShow = false }
    }
    private(set) var wantsToShow = false

    // MARK: typing

    /// Before the typing started, to undo all of it at once.
    private var typedFrom: Guide?

    func type(_ kind: StepText, in id: UUID?) {
        guard typing != Typing(step: id, kind: kind) else { return }
        endTyping()
        typedFrom = guide
        move { typing = Typing(step: id, kind: kind) }
        if let id { picked = id }
    }

    func typed(_ text: String) {
        guard let typing else { return }
        guard let i = typing.step.flatMap(index) else { guide.head = text; isTaken = false; return }
        if typing.kind == .note { guide.steps[i].note = text } else { guide.steps[i].title = text }
        isTaken = false
    }

    func endTyping() {
        guard typing != nil else { return }
        if let old = typedFrom, words(old) != words(guide) { before = before.suffix(99) + [old] }
        typedFrom = nil
        move {
            typing = nil
            guide.head = guide.head.trimmingCharacters(in: .whitespacesAndNewlines)
            guide.steps = guide.steps.map { s in
                var s = s
                s.note = s.note.trimmingCharacters(in: .whitespacesAndNewlines)
                s.title = s.title?.trimmingCharacters(in: .whitespacesAndNewlines)
                return s
            }
        }
    }

    private func words(_ g: Guide) -> [String?] { [g.head] + g.steps.flatMap { [$0.title, $0.note] } }

    // MARK: what is on the page

    var head: String { shown(guide.head, isAutomatic: false, typing: Typing(step: nil, kind: .head)) }

    func item(_ i: Int) -> StepItem {
        let s = guide.steps[i], part = part(s), words = labels[s.id]
        let move = { (r: CGRect) in r.offsetBy(dx: -part.minX, dy: -part.minY) }
        let note = shown(s.note, isAutomatic: false, typing: Typing(step: s.id, kind: .note))
        return StepItem(number: i + 1, title: title(s), note: note.isEmpty && typing == Typing(step: s.id, kind: .note) ? " " : note, picture: part.size,
                        click: CGPoint(x: s.click.x - part.minX, y: s.click.y - part.minY), label: words.map { move($0.box) }, window: s.window.map(move), busy: s.busy)
    }

    func part(_ s: GuideStep) -> CGRect { StepCrop.part(of: s.shot.size, at: s.click, whole: s.isWhole) }

    private func title(_ s: GuideStep) -> String {
        if let own = s.title { return shown(own, isAutomatic: false, typing: Typing(step: s.id, kind: .title)) }
        let words = labels[s.id]
        // The button that was clicked is a private detail itself.
        let hidden = words.flatMap { w in covered(s.id).first { $0.box.intersects(w.box) } }
        return shown(s.press.title(hidden?.kind.label ?? words.flatMap { StepLabel.clean($0.text) }), isAutomatic: true, typing: nil)
    }

    private func shown(_ text: String, isAutomatic: Bool, typing mine: Typing?) -> String {
        guard hides, mine == nil || typing != mine else { return text }
        let key = "\(isAutomatic) \(text)"
        if let known = masked[key] { return known }
        let all = allCovered ?? guide.steps.flatMap { covered($0.id) }, out = StepPrivacy.masked(text, covered: all, isAutomatic: isAutomatic)
        allCovered = all
        masked[key] = out
        return out
    }

    /// The page asks for every title and note at every movement: looked up once, until something changes.
    private var allCovered: [PrivateDetail]?
    private var masked: [String: String] = [:]
    private func forget() { allCovered = nil; masked = [:] }

    func found(label: TextLine?, for id: UUID) { labels[id] = label }

    // MARK: private details

    /// What is covered in the picture of this step.
    func covered(_ id: UUID) -> [PrivateDetail] { hides ? (details[id] ?? []).filter { !opened.contains(key($0, id)) } : [] }

    private func key(_ d: PrivateDetail, _ id: UUID) -> String { "\(id) \(d.id)" }

    /// In all steps, covered or not.
    var privateCount: Int { guide.steps.reduce(0) { $0 + (details[$1.id]?.count ?? 0) } }
    var coveredCount: Int { guide.steps.reduce(0) { $0 + covered($1.id).count } }
    private var isRead: Bool { guide.steps.allSatisfy { details[$0.id] != nil } }

    func hide(_ on: Bool) {
        endTyping()
        isTaken = false
        move { hides = on }
        if on { Task { await read() } }
    }

    /// A click on a cover opens it, a click on the words closes it again. False when there is none at `p`, in points of the picture.
    func cover(at p: CGPoint, of id: UUID) -> PrivateDetail? { hides ? (details[id] ?? []).first { Covers.frame($0.box).contains(p) } : nil }

    func toggle(_ d: PrivateDetail, of id: UUID) {
        isTaken = false
        opened.formSymmetricDifference([key(d, id)])
    }

    private var reading: Task<Void, Never>?

    /// Reads every picture that was not read yet, one after the other.
    func read() async {
        if let reading { await reading.value }
        guard !isRead else { return }
        isReading = true
        isUnread = false
        let task = Task {
            for s in guide.steps where details[s.id] == nil {
                let shot = s.shot
                let found = await Task.detached(priority: .userInitiated) { () -> [PrivateDetail]? in
                    guard let image = shot.image() else { return nil }
                    var failed = false
                    let lines = OCR.lines(in: image, failed: { failed = true })
                    return failed ? nil : PrivateFinder.find(in: lines.map { $0.mapped(scale: shot.size) })
                }.value
                if let found { move { details[s.id] = found } }
            }
        }
        reading = task
        await task.value
        reading = nil
        isReading = false
        isUnread = !isRead
        guard isUnread, hides else { return }
        let missing = guide.steps.indices.filter { details[guide.steps[$0].id] == nil }.map { "\($0 + 1)" }
        Toast.shared.showError("Not everything is covered", detail: "Capio could not read the picture of step \(missing.joined(separator: ", ")). Copy or save to try again, or show the private details first.")
    }

    /// Scenes: as before anything was read.
    func forgetRead() async {
        await reading?.value
        details = [:]
    }

    // MARK: files

    /// All that is needed to make a file of it, apart from the screen. Nil when something private in it could not be covered.
    func export() async -> StepExport? {
        endTyping()
        if hides { await read() }
        guard !hides || isRead else { return nil }
        return StepExport(head: head, items: guide.steps.indices.map(item), shots: guide.steps.map { ($0.shot, part($0), covered($0.id)) },
                          accent: Prefs.accentChoice.base, style: covers)
    }

    /// Copied or saved: closing loses nothing now. A tick for a moment.
    func took(_ what: Done) {
        isTaken = true
        done = what
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.6))
            if self?.done == what { self?.done = nil }
        }
    }

    /// The app most of the steps were taken in.
    var app: SourceApp? {
        let all = guide.steps.compactMap(\.app)
        return all.max { a, b in all.filter { $0.pid == a.pid }.count < all.filter { $0.pid == b.pid }.count }
    }
}

/// A guide on its way to a file, off the main thread.
struct StepExport: @unchecked Sendable {
    let head: String
    let items: [StepItem]
    let shots: [(shot: StepShot, part: CGRect, covers: [PrivateDetail])]
    let accent: RGBA
    let style: CoverChoice

    private func picture(_ i: Int) -> CGImage? {
        let s = shots[i]
        return s.shot.image().flatMap { StepPage.shot($0, size: s.shot.size, part: s.part, covers: s.covers, style: style, pixels: Int(StepPage.column * 2)) }
    }

    func image() -> (image: CGImage, scale: CGFloat)? { StepPage.image(head: head, steps: items, accent: accent, picture: picture) }
    func pdf() -> Data? { StepPage.pdf(head: head, steps: items, accent: accent, picture: picture) }
}
