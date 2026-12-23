import AppKit
import CapioCore
import SwiftUI

/// The sources of a video or GIF that is being set up: which are on, how loud they are, and what to do when they are
/// pressed. Set by `ReadyStep`.
@MainActor
final class ReadyModel: ObservableObject {
    let kind: CaptureKind
    @Published var mic: MicChoice
    /// Off for this recording only; the choice stays.
    @Published var micMuted = false
    @Published var micLevel: Float = 0
    /// Why there is no level (no access); nil when all is well.
    @Published var micNote: String?
    @Published var computer: SystemAudio
    @Published var computerMuted = false
    @Published var computerNote: String?
    @Published var camOn = false
    @Published var camNote: String?
    /// The small live picture in the camera button.
    @Published var camera: CameraFeed?
    @Published var countdown: Int
    /// Which keys the video shows.
    @Published var keys: KeysChoice
    @Published var keysNote: String?
    var actions = ReadyActions()

    init(kind: CaptureKind, mic: MicChoice, computer: SystemAudio, countdown: Int, keys: KeysChoice = .off) {
        self.keys = keys
        self.kind = kind
        self.mic = mic
        self.computer = computer
        self.countdown = countdown
    }

    var micOn: Bool { mic.isOn && !micMuted }
    var computerOn: Bool { computer != .off && !computerMuted }
}

struct ReadyActions {
    var toggleMic: () -> Void = {}
    var toggleComputer: () -> Void = {}
    var toggleCamera: () -> Void = {}
    var toggleKeys: () -> Void = {}
    // The menus open above the button; the point is its top left corner on the screen.
    var chooseMic: (NSPoint) -> Void = { _ in }
    var chooseComputer: (NSPoint) -> Void = { _ in }
    var chooseCamera: (NSPoint) -> Void = { _ in }
    var chooseKeys: (NSPoint) -> Void = { _ in }
    var chooseCountdown: (NSPoint) -> Void = { _ in }
}

/// Microphone, computer sound, camera, keys and countdown. A GIF only has the last two.
struct SourcesRow: View {
    @ObservedObject var model: ReadyModel

    var body: some View {
        HStack(spacing: 6) {
            if model.kind == .screencast {
                MicChip(isOn: model.micOn, level: model.micLevel, note: model.micNote, toggle: model.actions.toggleMic, choose: model.actions.chooseMic).melts(0)
                SourceChip(isOn: model.computerOn, name: "Computer sound", note: model.computerNote, toggle: model.actions.toggleComputer,
                           choose: model.actions.chooseComputer) { SourceIcon(on: "speaker.wave.2", off: "speaker.slash", isOn: model.computerOn) }.melts(1)
                CameraChip(isOn: model.camOn, feed: model.camera, note: model.camNote, toggle: model.actions.toggleCamera, choose: model.actions.chooseCamera).melts(2)
            }
            KeysChip(keys: model.keys, note: model.keysNote, toggle: model.actions.toggleKeys, choose: model.actions.chooseKeys).melts(3)
            WaitChip(seconds: model.countdown, choose: model.actions.chooseCountdown).melts(4)
        }
    }
}

struct MicChip: View {
    let isOn: Bool
    let level: Float
    var note: String?
    let toggle: () -> Void
    var choose: ((NSPoint) -> Void)?

    var body: some View {
        SourceChip(isOn: isOn, name: "Microphone", note: note, toggle: toggle, choose: choose) {
            HStack(spacing: 8) {
                if isOn { Meter(level: level) }
                SourceIcon(on: "mic", off: "mic.slash", isOn: isOn)
            }
        }
    }
}

struct CameraChip: View {
    let isOn: Bool
    let feed: CameraFeed?
    var note: String?
    let toggle: () -> Void
    var choose: ((NSPoint) -> Void)?

    var body: some View {
        SourceChip(isOn: isOn, name: "Camera", note: note, inset: isOn ? 5 : 11, toggle: toggle, choose: choose) {
            if isOn, let feed {
                CameraPicture(feed: feed).frame(width: 28, height: 28).clipShape(Circle())
                    .overlay(Circle().strokeBorder(.white.opacity(0.9), lineWidth: 1.5))
            } else {
                SourceIcon(on: "person.crop.circle", off: "video.slash", isOn: isOn)
            }
        }
    }
}

struct KeysChip: View {
    let keys: KeysChoice
    var note: String?
    let toggle: () -> Void
    var choose: ((NSPoint) -> Void)?

    var body: some View {
        SourceChip(isOn: keys != .off, name: "Keys", tip: tip, note: note, toggle: toggle, choose: choose) {
            Image(systemName: "keyboard").font(.system(size: 15, weight: .medium)).opacity(keys == .off ? 0.55 : 1).frame(width: 22)
        }
    }

    private var tip: String {
        switch keys {
        case .off: return "Your keys are not in the video"
        case .shortcuts: return "The shortcuts you press are in the video"
        case .all: return "All keys you press are in the video"
        }
    }
}

private struct SourceIcon: View {
    let on: String, off: String, isOn: Bool

    var body: some View {
        Image(systemName: isOn ? on : off).font(.system(size: 15, weight: .medium)).opacity(isOn ? 1 : 0.55).frame(width: 20)
            .contentTransition(.symbolEffect(.replace))
    }
}

/// One source: press for on or off, the arrow next to it chooses which one. On is a light patch, off has none.
struct SourceChip<Label: View>: View {
    let isOn: Bool
    let name: String
    /// Instead of the name with on or off.
    var tip: String?
    /// What is wrong with it, shown as the tip and as a small mark.
    var note: String?
    var inset: CGFloat = 11
    let toggle: () -> Void
    var choose: ((NSPoint) -> Void)?
    @ViewBuilder let label: () -> Label

    var body: some View {
        HStack(spacing: 0) {
            Button(action: toggle) {
                label().padding(.horizontal, inset).frame(minWidth: HUD.button, minHeight: HUD.button)
                    .overlay(alignment: .topTrailing) {
                        if note != nil { Image(systemName: "exclamationmark.circle.fill").font(.system(size: 11)).foregroundStyle(.white, Color(nsColor: Theme.record)).offset(x: -3, y: 4) }
                    }
            }
            .buttonStyle(GlassStyle())
            .tip(note ?? tip ?? "\(name) is \(isOn ? "on" : "off")").accessibilityLabel(name).accessibilityValue(isOn ? "On" : "Off")
            if let choose { MenuArrow(tip: "Choose \(name.lowercased())", action: choose) }
        }
        .background(Capsule().fill(isOn ? HUD.fill : .clear))
        .animation(Theme.spring(0.24), value: isOn)
    }
}

private struct WaitChip: View {
    let seconds: Int
    let choose: (NSPoint) -> Void
    @State private var spot = ScreenSpot()

    var body: some View {
        Button { choose(spot.top) } label: {
            HStack(spacing: 7) {
                Image(systemName: "timer").font(.system(size: 15, weight: .medium))
                Text(Countdown.title(seconds)).font(.rounded(14)).fixedSize()
            }
            .padding(.leading, 11).padding(.trailing, 14).frame(height: HUD.button)
        }
        .buttonStyle(GlassStyle())
        .background(Capsule().fill(HUD.fill)).background(spot.view)
        .tip("Countdown", isLabel: true).accessibilityLabel("Countdown").accessibilityValue(seconds == 0 ? "Off" : "\(seconds) seconds")
    }
}

/// The small arrow that opens a menu.
private struct MenuArrow: View {
    let tip: String
    let action: (NSPoint) -> Void
    @State private var spot = ScreenSpot()

    var body: some View {
        Button { action(spot.top) } label: {
            Image(systemName: "chevron.down").font(.system(size: 10.5, weight: .bold)).opacity(0.75).frame(width: 28, height: HUD.button)
        }
        .buttonStyle(GlassStyle()).background(spot.view).tip(tip, isLabel: true).accessibilityLabel(tip)
    }
}

/// Five bars that go up and down with a voice, the middle one most.
struct Meter: View {
    let level: Float

    var body: some View {
        HStack(spacing: 2.5) {
            ForEach(0..<5, id: \.self) { i in
                let v = min(max(CGFloat(level) * 1.5 - CGFloat(abs(i - 2)) * 0.24, 0), 1)
                Capsule().fill(Theme.accentLit).frame(width: 3, height: 18).scaleEffect(y: 0.17 + 0.83 * v)
            }
        }
        .animation(.easeOut(duration: 0.1), value: level)
        .accessibilityHidden(true)
    }
}

/// Where a SwiftUI view is on the screen, for a menu or a panel next to it.
@MainActor
final class ScreenSpot {
    fileprivate lazy var anchor = NSView()

    /// Behind the view whose place it tells.
    var view: some View { Anchor(anchor: anchor).allowsHitTesting(false).accessibilityHidden(true) }

    /// In Cocoa screen coordinates.
    var rect: NSRect { anchor.window?.convertToScreen(anchor.convert(anchor.bounds, to: nil)) ?? NSRect(origin: NSEvent.mouseLocation, size: .zero) }
    var top: NSPoint { NSPoint(x: rect.minX, y: rect.maxY) }
    var window: NSWindow? { anchor.window }

    private struct Anchor: NSViewRepresentable {
        let anchor: NSView
        func makeNSView(context: Context) -> NSView { anchor }
        func updateNSView(_ v: NSView, context: Context) {}
    }
}
