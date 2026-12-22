import AppKit
import CapioCore
import Combine
import SwiftUI

/// What the overview can do with a capture and with Capio; the app delegate fills these in.
struct ShelfActions {
    var open: (CaptureRecord) -> Void = { _ in }
    var reveal: (CaptureRecord) -> Void = { _ in }
    var copy: (CaptureRecord) -> Void = { _ in }
    var copyFile: (CaptureRecord) -> Void = { _ in }
    var copyLink: (CaptureRecord) -> Void = { _ in }
    var openLink: (CaptureRecord) -> Void = { _ in }
    var upload: (CaptureRecord) -> Void = { _ in }
    var pin: (CaptureRecord) -> Void = { _ in }
    var copyText: (CaptureRecord) -> Void = { _ in }
    var deleteUpload: (CaptureRecord) -> Void = { _ in }
    var trim: (CaptureRecord) -> Void = { _ in }
    var start: (ShortcutAction) -> Void = { _ in }
    var openFolder: () -> Void = {}
    var settings: () -> Void = {}
    var update: () -> Void = {}
}

/// Everything the overview shows, and what its keys do.
@MainActor
final class ShelfModel: ObservableObject {
    struct Note: Equatable {
        let id = UUID()
        let text: String
        var canUndo = false
    }

    static let kinds: [CaptureKind?] = [nil, .screenshot, .screencast, .gif]

    let library: Library
    let actions: ShelfActions
    @Published private(set) var isOpen = false
    @Published private(set) var plan = ShelfPlan([])
    @Published private(set) var counts: [CaptureKind?: Int] = [:]
    @Published private(set) var totalBytes: Int64 = 0
    @Published private(set) var offset: CGFloat = 0
    @Published private(set) var kind: CaptureKind?
    @Published private(set) var order: ShelfPlan.Order = .date
    @Published private(set) var publicOnly = false
    @Published private(set) var note: Note?
    /// The card the arrow keys are on.
    @Published private(set) var picked: UUID?
    /// The capture that is in the large view: its card is empty meanwhile.
    @Published var away: UUID?
    /// Goes down as it goes: deleted, not filtered.
    @Published private(set) var dropping: UUID?
    @Published var query = "" { didSet { if query != oldValue { replan(fromStart: true) } } }

    /// How wide the row is, in points.
    var span: CGFloat = 1420 { didSet { if span != oldValue { replan(animated: false) } } }
    var onClose: () -> Void = {}
    /// Opens a capture in the large view.
    var onLook: (CaptureRecord) -> Void = { _ in }

    private var onDisk: [CaptureRecord] = []
    private var bag: Set<AnyCancellable> = []
    private var noteEnds: DispatchWorkItem?
    private var deleting: (record: CaptureRecord, work: DispatchWorkItem)?
    /// Deleted here, and not yet out of the history.
    private var gone: Set<UUID> = []
    private var hasBounced = false
    private static let undoTime: TimeInterval = 6, noteTime: TimeInterval = 2.2

    init(library: Library, actions: ShelfActions) {
        self.library = library
        self.actions = actions
        // `records` is told before it changes, hence the value that comes along.
        library.$records.dropFirst().sink { [weak self] all in self?.refresh(all) }.store(in: &bag)
        library.$work.dropFirst().sink { [weak self] _ in DispatchQueue.main.async { self?.objectWillChange.send() } }.store(in: &bag)
    }

    // MARK: open and close

    func open() {
        gone = []
        // The folder may have changed while the overview was closed (Finder, Terminal): look again.
        refresh(library.records, animated: false)
        offset = 0
        isOpen = true
    }

    /// The pane goes away; what was deleted is deleted now.
    func close() {
        flush()
        isOpen = false
    }

    /// Out of sight: the next time starts clean.
    func reset() {
        query = ""
        kind = nil; order = .date; publicOnly = false
        picked = nil; note = nil; away = nil
        replan(animated: false, fromStart: true)
    }

    // MARK: what is shown

    /// Only captures still in the folder. Hidden, not forgotten: a file put back (Trash, other folder, drive) shows again,
    /// and a link on a hidden capture still comes down after its week.
    // Limit: one stat per capture each time the overview opens or the history changes, fine for thousands.
    private func refresh(_ records: [CaptureRecord], animated: Bool = true) {
        onDisk = records.filter { !gone.contains($0.id) && library.exists($0) }
        counts = Dictionary(grouping: onDisk, by: { Optional($0.kind) }).mapValues(\.count).merging([nil: onDisk.count]) { $1 }
        replan(animated: animated && isOpen)
    }

    private func replan(animated: Bool = true, fromStart: Bool = false) {
        let found = HistoryStore.filter(onDisk, kind: kind, query: query, publicOnly: publicOnly)
        let next = ShelfPlan(found, order: order)
        change(animated ? Theme.spring(0.42, damping: 0.8) : nil) {
            plan = next
            totalBytes = HistoryStore.totalBytes(found)
            offset = fromStart ? 0 : min(offset, end)
            if fromStart || !next.cards.contains(where: { $0.id == picked }) { picked = nil }
        }
    }

    /// On a busy Mac SwiftUI can miss a change that is made inside an animation; telling it once more is enough.
    private func change(_ animation: Animation?, _ body: () -> Void) {
        withAnimation(animation, body)
        DispatchQueue.main.async { [weak self] in self?.objectWillChange.send() }
    }

    func show(kind k: CaptureKind?) { kind = k; replan(fromStart: true) }
    func show(order o: ShelfPlan.Order) { order = o; replan(fromStart: true) }
    func show(publicOnly on: Bool) { publicOnly = on; replan(fromStart: true) }

    var emptyText: String {
        let q = query.trimmingCharacters(in: .whitespaces)
        if !q.isEmpty { return "No capture contains “\(q)”" }
        if publicOnly { return "No capture has a public link" }
        guard let keys = Prefs.shortcuts[.area]?.display else { return "Nothing here yet" }
        return "Nothing here yet. Press \(keys) to make one."
    }

    /// The row starts with the newest screenshot, and that is in sight.
    var showsNewest: Bool { isOpen && offset < 20 && order == .date && !publicOnly && query.isEmpty && (kind == nil || kind == .screenshot) }

    // MARK: scrolling

    private var end: CGFloat { max(plan.width - span, 0) }

    /// Up and down scrolls the row too. Past an end it gives a little and comes back.
    func scroll(_ event: NSEvent) {
        let dx = event.scrollingDeltaX, dy = event.scrollingDeltaY, d = abs(dx) > abs(dy) ? dx : dy
        guard event.hasPreciseScrollingDeltas else { // a wheel with notches
            change(Theme.spring(0.3, damping: 0.95)) { offset = min(max(offset - d * 40, 0), end) }
            return
        }
        if event.phase == .began || event.phase == .mayBegin { hasBounced = false }
        let isOver = offset < 0 || offset > end, glides = event.momentumPhase != []
        if isOver, glides || event.phase == .ended || event.phase == .cancelled {
            hasBounced = true
            change(Theme.spring(0.4, damping: 0.9)) { offset = min(max(offset, 0), end) }
        } else if d != 0, !(glides && hasBounced) {
            offset -= isOver ? d * 0.35 : d
        }
    }

    private func reveal(_ i: Int) {
        change(Theme.spring(0.3, damping: 0.95)) { offset = plan.offset(showing: i, from: offset, span: span) }
    }

    // MARK: keys

    /// Whether the key is dealt with; the rest goes to the search field.
    func handle(_ e: NSEvent) -> Bool {
        let flags = e.modifierFlags.intersection([.command, .shift, .option, .control])
        let card = plan.cards.first { $0.id == picked }
        switch (e.keyCode, flags) {
        case (53, _): if query.isEmpty { onClose() } else { query = "" }
        case (123, []): move(-1)
        case (124, []): move(1)
        case (125, []): if card == nil { move(1) }
        case (126, []): picked = nil
        case (36, []), (76, []): if let r = (card ?? plan.cards.first)?.record { look(r) }
        case (49, []):
            guard let card, query.isEmpty else { return false }
            look(card.record)
        case (51, []), (117, []), (51, .command):
            // Backspace while something is typed corrects that, also with a card picked.
            guard let card, query.isEmpty || e.keyCode == 117 || flags == .command else { return false }
            // A key held down to clear the search must not go on to the captures.
            if !e.isARepeat { delete(card.record) }
        default:
            guard let card, flags == .command, e.charactersIgnoringModifiers == "c" else { return false }
            copy(card.record)
        }
        return true
    }

    private func move(_ d: Int) {
        guard !plan.cards.isEmpty else { return }
        let now = plan.cards.firstIndex { $0.id == picked }
        let next = min(max(now.map { $0 + d } ?? 0, 0), plan.cards.count - 1)
        picked = plan.cards[next].id
        reveal(next)
    }

    // MARK: what the buttons do

    /// Runs `action` when the file is still there, else says so and takes the card away.
    private func ifThere(_ r: CaptureRecord, _ action: () -> Void) {
        guard library.exists(r) else {
            say("It was moved or deleted in Finder")
            refresh(library.records)
            return
        }
        action()
    }

    func copy(_ r: CaptureRecord) {
        ifThere(r) {
            actions.copy(r)
            say("Copied, ready to paste")
        }
    }

    func copyLink(_ r: CaptureRecord) {
        actions.copyLink(r)
        say("Link copied")
    }

    func upload(_ r: CaptureRecord) { ifThere(r) { actions.upload(r) } }
    func pin(_ r: CaptureRecord) { ifThere(r) { actions.pin(r) } }
    func trim(_ r: CaptureRecord) { ifThere(r) { actions.trim(r) } }
    func look(_ r: CaptureRecord) { ifThere(r) { onLook(r) } }

    /// Out of sight at once, really gone (to the Trash, and its link offline) when Undo is no longer there.
    func delete(_ r: CaptureRecord) {
        // While its link is made or its video trimmed the library says why not.
        guard !library.work.isBusy(r.id) else { library.delete(r); return }
        flush()
        let at = plan.cards.firstIndex { $0.id == r.id }
        gone.insert(r.id)
        dropping = r.id
        let work = DispatchWorkItem { [weak self] in MainActor.assumeIsolated { self?.flush() } }
        deleting = (r, work)
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.undoTime, execute: work)
        // One turn later, so the card knows how to go.
        DispatchQueue.main.async { [self] in
            let moved = picked == r.id
            refresh(library.records)
            if moved, let at, !plan.cards.isEmpty { picked = plan.cards[min(at, plan.cards.count - 1)].id }
        }
        say("Deleted", canUndo: true)
    }

    func undo() {
        guard let (r, work) = deleting else { return }
        work.cancel()
        deleting = nil
        gone.remove(r.id)
        dropping = nil
        refresh(library.records)
        say("Back")
    }

    /// Does the delete that still waits.
    func flush() {
        guard let (r, work) = deleting else { return }
        work.cancel()
        deleting = nil
        if note?.canUndo == true { note = nil }
        library.delete(r)
    }

    func say(_ text: String, canUndo: Bool = false) {
        noteEnds?.cancel()
        change(Theme.spring(0.3, damping: 0.75)) { note = Note(text: text, canUndo: canUndo) }
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [.announcement: text])
        let work = DispatchWorkItem { [weak self] in MainActor.assumeIsolated { self?.change(.easeOut(duration: 0.2)) { self?.note = nil } } }
        noteEnds = work
        DispatchQueue.main.asyncAfter(deadline: .now() + (canUndo ? Self.undoTime : Self.noteTime), execute: work)
    }
}
