import AppKit
import CapioCore

/// What 1.1 adds to a capture: only the text, and the same area once more.
extension CaptureController {
    /// One click on a block of text or a code, or a drag, and it is copied.
    func grabText() { start(mode: .text, quick: true) }

    func sameArea() {
        guard canStart() else { return }
        guard let last = Again.find() else {
            let keys = Prefs.shortcuts
            let how = keys[.area].map { "Press \($0.display) and select one." } ?? "Pick Select an area in the menu."
            Toast.shared.showInfo("Choose an area first", detail: how + (keys[.again].map { " \($0.display) takes it again." } ?? ""))
            return
        }
        start(mode: .capture, again: last)
    }
}
