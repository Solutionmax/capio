import AppKit
import CapioCore

/// The same area once more: where the last one was on every screen, and which picture came before which.
@MainActor
enum Again {
    private struct Spot: Hashable {
        let screen: String
        let x, y, width, height: CGFloat

        init(_ area: CGRect, on screen: String) { self.screen = screen; x = area.minX; y = area.minY; width = area.width; height = area.height }
    }

    struct Shot { let record: CaptureRecord; let picture: NSImage }

    /// The newest picture of an area, and per picture the one before it. Only until Capio quits.
    private static var newest: [Spot: Shot] = [:]
    private static var before: [UUID: Shot] = [:]

    private static var areas: LastAreas {
        get { LastAreas(stored: Prefs.defaults.data(forKey: Prefs.Key.lastAreas)) }
        set { Prefs.defaults.set(newValue.stored, forKey: Prefs.Key.lastAreas) }
    }

    /// In view points of the screen (top left origin).
    static func keep(_ area: CGRect, on screen: NSScreen) {
        guard let name = screen.lastingName else { return }
        areas = areas.keeping(area, on: name)
    }

    /// The last area on the screen with the pointer, else the very last one. Nil without one, or when its screen is gone.
    static func find() -> (screen: NSScreen, area: CGRect)? {
        let all = NSScreen.screens.compactMap { s in s.lastingName.map { ($0, s) } }
        let pointer = all.first { NSMouseInRect(NSEvent.mouseLocation, $0.1.frame, false) }?.0
        guard let found = areas.pick(pointer: pointer, screens: Dictionary(all.map { ($0.0, $0.1.frame.size) }, uniquingKeysWith: { a, _ in a })),
              let screen = all.first(where: { $0.0 == found.screen })?.1 else { return nil }
        return (screen, found.area)
    }

    /// A picture of this area is saved: what was the newest one until now came before it, when it is as large.
    static func saved(_ record: CaptureRecord, _ picture: NSImage, of area: CGRect, on screen: NSScreen) {
        guard let name = screen.lastingName else { return }
        let spot = Spot(area, on: name)
        if let old = newest[spot], old.record.pixelWidth == record.pixelWidth, old.record.pixelHeight == record.pixelHeight { before[record.id] = old }
        newest[spot] = Shot(record: record, picture: picture)
    }

    static func shot(before id: UUID) -> Shot? { before[id] }

    /// It is deleted: it comes before nothing any more.
    static func forget(_ id: UUID) {
        newest = newest.filter { $0.value.record.id != id }
        before = before.filter { $0.key != id && $0.value.record.id != id }
    }
}

extension NSScreen {
    /// The same after a restart and in another socket, unlike `displayID`.
    var lastingName: String? {
        guard let id = displayID, let uuid = CGDisplayCreateUUIDFromDisplayID(id)?.takeRetainedValue() else { return nil }
        return CFUUIDCreateString(nil, uuid) as String?
    }
}

extension Library {
    /// The picture before this one and this one in one, saved as a new screenshot. `then` when it is there.
    func pair(_ r: CaptureRecord, then: @escaping (CaptureRecord) -> Void) {
        guard let old = Again.shot(before: r.id)?.record else { return }
        let files = [old, r].map(url(for:))
        Task {
            let made = await Task.detached(priority: .userInitiated) { () -> (CGImage, CGFloat)? in
                let parts = files.compactMap { file -> (CGImage, CGFloat)? in
                    guard let src = CGImageSourceCreateWithURL(file as CFURL, nil), let image = CGImageSourceCreateImageAtIndex(src, 0, nil) else { return nil }
                    return (image, Exporter.scale(of: src) ?? 2)
                }
                guard parts.count == 2 else { return nil }
                return BeforeAfter.picture(before: parts[0].0, after: parts[1].0, scale: parts[1].1).map { ($0, parts[1].1) }
            }.value
            guard let (image, scale) = made else {
                Toast.shared.showError("Could not make before and after", detail: "One of the two pictures was moved, changed or deleted.")
                return
            }
            saveScreenshot(image, scale: scale, app: r.app.map { SourceApp(name: $0, id: r.appID) }, card: false) { record, _ in then(record) }
        }
    }
}
