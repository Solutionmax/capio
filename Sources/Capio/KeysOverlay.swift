import AppKit
import CapioCore
import Carbon.HIToolbox
import SwiftUI

/// The keys you press, in the video: caps on a dark pill at the bottom middle of the area. It is there from the start of a recording with
/// nothing in it, because only windows that are on the screen by then come in the picture.
///
/// Nothing of it is kept: a key is on the pill for a moment and then gone. Never while macOS keeps typing to itself, and never in a
/// password field.
@MainActor
final class KeysOverlay {
    let panel: NSPanel
    var isPaused = false
    let model = KeysModel()
    private let choice: KeysChoice
    private var reader = KeyReader()
    private var monitor: Any?
    private var clearing: Timer?

    /// macOS gives the keys of other apps only with Accessibility.
    static var isAllowed: Bool { !isDemoDenied && AXIsProcessTrusted() }
    /// Scenes: as on a Mac where it is not allowed yet.
    static var isDemoDenied = false

    /// `area` in Cocoa screen coordinates.
    init(area: NSRect, choice: KeysChoice) {
        self.choice = choice
        let scale = KeysPill.scale(width: area.width, height: area.height), height = min(area.height, KeysView.room * scale)
        panel = NSPanel(contentRect: NSRect(x: area.minX, y: area.minY, width: area.width, height: height), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.ignoresMouseEvents = true
        panel.level = .statusBar
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        panel.setAccessibilityElement(false)
        let host = NSHostingView(rootView: KeysView(model: model, scale: scale))
        host.sizingOptions = []
        panel.contentView = host
        panel.orderFrontRegardless()
    }

    /// From here on every key in another app comes by.
    func listen() {
        guard monitor == nil else { return }
        monitor = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { [weak self] e in
            MainActor.assumeIsolated { self?.hear(e) }
        }
    }

    private func hear(_ e: NSEvent) {
        guard !isPaused, !IsSecureEventInputEnabled() else { reader = KeyReader(); return }
        guard let press = reader.read(e, choice: choice) else { return }
        if case .text = press, Self.isInPasswordField() { return }
        show(press, isHeld: e.isARepeat)
    }

    func show(_ press: PressedKey, isHeld: Bool = false) {
        change { $0.add(press, at: ProcessInfo.processInfo.systemUptime, isHeld: isHeld) }
        clearing?.invalidate()
        clearing = Timer.scheduledTimer(withTimeInterval: KeysPill.stays + 0.02, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.change { $0.clear(at: ProcessInfo.processInfo.systemUptime) } }
        }
    }

    private func change(_ body: (inout KeysPill) -> Void) {
        var next = model.pill
        body(&next)
        withAnimation(Theme.spring(0.3, damping: 0.74)) {
            model.pill = next
            model.objectWillChange.send() // see BarModel.change
        }
    }

    func stop() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        clearing?.invalidate()
        panel.orderOut(nil)
    }

    /// macOS locks the keyboard for most password fields; this is for an app that does not ask it to. An app that is slow to answer is not
    /// waited for: its letters stay out of the video.
    private static func isInPasswordField() -> Bool {
        let system = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(system, 0.05)
        var field: CFTypeRef?, kind: CFTypeRef?
        let answer = AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute as CFString, &field)
        guard answer == .success, let field, CFGetTypeID(field) == AXUIElementGetTypeID() else { return answer == .cannotComplete }
        AXUIElementSetMessagingTimeout(field as! AXUIElement, 0.05)
        let what = AXUIElementCopyAttributeValue(field as! AXUIElement, kAXSubroleAttribute as CFString, &kind)
        return what == .cannotComplete || (what == .success && kind as? String == kAXSecureTextFieldSubrole)
    }
}

/// From what macOS says about a key to what is shown.
struct KeyReader {
    /// A dead key that was pressed: it goes with the next letter.
    private var accent: String?

    mutating func read(_ e: NSEvent, choice: KeysChoice) -> PressedKey? {
        let flags = e.modifierFlags
        // With Command some layouts have other letters: a Russian one has the C of Copy, a Dvorak one can have those of QWERTY.
        let plain = e.characters(byApplyingModifiers: flags.contains(.command) ? .command : []) ?? "", typed = e.characters ?? ""
        let before = accent
        accent = nil
        if typed.isEmpty, flags.isDisjoint(with: [.command, .control]), let dead = Self.deadKey(e), !dead.isEmpty {
            if choice == .all { accent = dead }
            return nil
        }
        let press = PressedKey.read(code: Int(e.keyCode), typed: typed, plain: plain, flags: UInt(flags.rawValue), choice: choice)
        if let before, case .text(let letter) = press { return .text(PressedKey.joined(accent: before, letter)) }
        return press
    }

    /// The accent on a key that types nothing by itself.
    private static func deadKey(_ e: NSEvent) -> String? {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(), let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData) else { return nil }
        let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
        var held: UInt32 = 0, count = 0, out = [UniChar](repeating: 0, count: 4)
        let modifiers = (e.modifierFlags.contains(.shift) ? shiftKey : 0) | (e.modifierFlags.contains(.option) ? optionKey : 0)
        let status = data.withUnsafeBytes { bytes -> OSStatus in
            guard let layout = bytes.bindMemory(to: UCKeyboardLayout.self).baseAddress else { return OSStatus(paramErr) }
            return UCKeyTranslate(layout, e.keyCode, UInt16(kUCKeyActionDown), UInt32(modifiers >> 8) & 0xFF, UInt32(LMGetKbdType()), OptionBits(kUCKeyTranslateNoDeadKeysMask), &held, out.count, &count, &out)
        }
        return status == noErr && count > 0 ? String(utf16CodeUnits: out, count: count) : nil
    }
}

@MainActor
final class KeysModel: ObservableObject {
    @Published var pill = KeysPill()
}

/// Dark by itself and not through a blur: in a recording there is nothing behind the window to blur.
struct KeysView: View {
    @ObservedObject var model: KeysModel
    let scale: CGFloat
    /// The height of the window at scale 1: the pill, the space under it and its shadow.
    static let room: CGFloat = 130
    private static let height: CGFloat = 58, cap: CGFloat = 38

    var body: some View {
        ZStack(alignment: .bottom) {
            Color.clear
            if !model.pill.isEmpty {
                pill.padding(.bottom, 26 * scale).padding(.horizontal, 16 * scale)
                    .transition(Theme.isCalm ? .opacity : .scale(scale: 0.86, anchor: .bottom).combined(with: .opacity))
            }
        }
        .environment(\.colorScheme, .dark)
    }

    private var pill: some View {
        HStack(spacing: 14 * scale) {
            ForEach(model.pill.items) { item in
                HStack(spacing: 5 * scale) {
                    switch item.press {
                    case .caps(let caps): ForEach(caps.indices, id: \.self) { Keycap(text: caps[$0], size: Self.cap * scale) }
                    case .text(let s): Text(s).font(.system(size: 21 * scale, weight: .semibold, design: .rounded)).lineLimit(1).truncationMode(.head).padding(.horizontal, 5 * scale)
                    }
                    if item.count > 1 {
                        Text("×\(item.count)").font(.rounded(18 * scale, .bold)).foregroundStyle(Theme.accentLit).contentTransition(.numericText()).fixedSize().padding(.horizontal, 4 * scale)
                    }
                }
                .transition(Theme.isCalm ? .opacity : .scale(scale: 0.7).combined(with: .opacity))
            }
        }
        .foregroundStyle(HUD.ink)
        .padding(.horizontal, (Self.height - Self.cap) / 2 * scale).frame(height: Self.height * scale)
        .background {
            let shape = RoundedRectangle(cornerRadius: 20 * scale, style: .continuous)
            shape.fill(LinearGradient(colors: [Color(red: 46 / 255, green: 54 / 255, blue: 63 / 255), Color(red: 20 / 255, green: 26 / 255, blue: 33 / 255)], startPoint: .top, endPoint: .bottom).opacity(0.98))
                .overlay(shape.strokeBorder(LinearGradient(colors: [.white.opacity(0.42), .white.opacity(0.12)], startPoint: .top, endPoint: .bottom), lineWidth: max(0.75, scale)))
                .shadow(color: .black.opacity(0.35), radius: 14 * scale, y: 7 * scale)
        }
    }
}

private struct Keycap: View {
    let text: String
    let size: CGFloat

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: size * 0.26, style: .continuous)
        Text(text).font(.system(size: size * (text.count > 1 ? 0.42 : 0.54), weight: .semibold, design: .rounded)).fixedSize()
            .padding(.horizontal, text.count > 1 ? size * 0.3 : 0).frame(minWidth: size, minHeight: size)
            .background(shape.fill(LinearGradient(colors: [.white.opacity(0.24), .white.opacity(0.13)], startPoint: .top, endPoint: .bottom)))
            .overlay(shape.strokeBorder(.white.opacity(0.2), lineWidth: max(0.5, size / 50)))
            .shadow(color: .black.opacity(0.4), radius: 0, y: size * 0.045)
    }
}
