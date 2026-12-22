import AppKit
import CapioCore
import SwiftUI

/// What the bar shows of a recording.
@MainActor
final class RecordingModel: ObservableObject {
    @Published var elapsed: Double = 0
    @Published var bytes: Int64 = 0
    @Published var level: Float = 0
    @Published var computerLevel: Float = 0
    /// The last second or so of the microphone, newest last.
    @Published private(set) var wave = [Float](repeating: 0, count: 15)
    /// Which sources are recorded at all; `micOn` and `computerOn` say whether they are muted.
    @Published var hasMic = true
    @Published var hasComputer = false
    @Published var micOn = true
    @Published var computerOn = true
    @Published var camOn = false
    @Published var camera: CameraFeed?
    @Published var paused = false
    let kind: CaptureKind
    var actions = RecordingActions()
    private var waveAt = Date.distantPast

    init(kind: CaptureKind) { self.kind = kind }

    func hear(_ l: Float) {
        let heard = paused || !micOn ? 0 : l
        level = heard
        guard Date().timeIntervalSince(waveAt) > 0.055 else { return }
        waveAt = Date()
        wave = wave.dropFirst() + [heard]
    }

    /// For the pictures of the bar.
    func demo(level l: Float, wave w: [Float]) { level = l; wave = w }
}

struct RecordingActions {
    var mic: () -> Void = {}
    var computer: () -> Void = {}
    var camera: () -> Void = {}
    var pause: () -> Void = {}
    var discard: () -> Void = {}
    var stop: () -> Void = {}
}

/// The dot, the time and what the microphone hears. With the pointer away the wave goes too.
struct TimeRow: View {
    @ObservedObject var model: RecordingModel
    let isMini: Bool
    @State private var isBright = false

    var body: some View {
        HStack(spacing: 10) {
            Circle().fill(Color(nsColor: Theme.record)).frame(width: 12, height: 12)
                .scaleEffect(model.paused ? 0.8 : isBright ? 1.18 : 0.85).opacity(model.paused ? 0.35 : 1)
                .animation(Theme.isCalm ? nil : .easeInOut(duration: 0.8).repeatForever(autoreverses: true), value: isBright)
                .onAppear { isBright = true }
            Text(CaptureNaming.duration(model.elapsed)).font(.rounded(17))
                .contentTransition(.numericText()).animation(Theme.spring(0.3), value: Int(model.elapsed))
            if !isMini, model.kind == .screencast, model.hasMic { Wave(levels: model.wave).transition(.opacity) }
        }
        .fixedSize()
        .padding(.leading, 12).padding(.trailing, 12)
        .tip(model.bytes > 0 ? "\(RecordingSize.text(bytes: model.bytes)) so far" : "")
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(model.paused ? "Paused" : "Recording").accessibilityValue(CaptureNaming.duration(model.elapsed))
    }
}

/// The last second or so of the microphone.
private struct Wave: View {
    let levels: [Float]

    var body: some View {
        HStack(spacing: 2.5) {
            ForEach(levels.indices, id: \.self) { i in
                Capsule().fill(Theme.accentLit).frame(width: 3, height: 24).scaleEffect(y: 0.125 + 0.875 * CGFloat(min(max(levels[i], 0), 1)))
            }
        }
        .animation(.linear(duration: 0.06), value: levels)
        .accessibilityHidden(true)
    }
}

/// Pause, the sources, throw away. Stop is the button next to it.
struct ControlsRow: View {
    @ObservedObject var model: RecordingModel

    var body: some View {
        HStack(spacing: 4) {
            GlassButton(symbol: model.paused ? "play.fill" : "pause.fill", tip: model.paused ? "Continue" : "Pause") { model.actions.pause() }.melts(0)
            if model.kind == .screencast {
                if model.hasMic { MicChip(isOn: model.micOn, level: model.level, toggle: model.actions.mic).melts(1) }
                if model.hasComputer {
                    SourceChip(isOn: model.computerOn, name: "Computer sound", toggle: model.actions.computer) {
                        HStack(spacing: 8) {
                            if model.computerOn { Meter(level: model.computerLevel) }
                            Image(systemName: model.computerOn ? "speaker.wave.2" : "speaker.slash").font(.system(size: 15, weight: .medium)).opacity(model.computerOn ? 1 : 0.55)
                        }
                    }
                    .melts(2)
                }
                CameraChip(isOn: model.camOn, feed: model.camera, toggle: model.actions.camera).melts(3)
            }
            GlassButton(symbol: "trash", tip: "Throw away") { model.actions.discard() }.melts(4)
        }
    }
}
