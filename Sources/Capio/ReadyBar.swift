import AppKit
import CapioCore
import SwiftUI

/// What the ready bar shows before a screencast or GIF starts. Set by `ReadyStep`.
@MainActor
final class ReadyModel: ObservableObject {
    let kind: CaptureKind
    /// Off in Settings means no computer audio icon at all.
    let computerMode: SystemAudio
    @Published var mic: MicChoice
    @Published var micName: String
    @Published var micMuted = false
    @Published var micLevel: Float = 0
    /// Why there is no microphone level (no access); nil when all is well.
    @Published var micNote: String?
    @Published var computerOn = true
    @Published var computerLevel: Float = 0
    /// Why there is no computer level (the app does not run, the stream did not start).
    @Published var computerNote: String?
    @Published var camOn = false
    @Published var camNote: String?
    @Published var countdown: Int
    @Published var megabytesPerMinute = 0

    init(kind: CaptureKind, mic: MicChoice, micName: String, computerMode: SystemAudio, countdown: Int) {
        self.kind = kind
        self.mic = mic
        self.micName = micName
        self.computerMode = computerMode
        self.countdown = countdown
    }
}

struct ReadyActions {
    var chooseMic: () -> Void = {}
    var toggleMic: () -> Void = {}
    var toggleComputer: () -> Void = {}
    var toggleCamera: () -> Void = {}
    var chooseCamera: () -> Void = {}
    var cycleCountdown: () -> Void = {}
    var cancel: () -> Void = {}
    var start: () -> Void = {}
}

/// The dark bar under the selection in the ready step: what will be recorded, the countdown, Cancel and Record.
struct ReadyBar: View {
    @ObservedObject var model: ReadyModel
    let actions: ReadyActions

    var body: some View {
        HStack(spacing: 12) {
            if model.kind == .gif { gifPart } else { videoPart }
            countdownChip
            Button(action: actions.cancel) {
                Text("Cancel").font(.system(size: 13, weight: .semibold)).foregroundStyle(.white.opacity(0.75)).padding(.horizontal, 6)
                    .frame(height: 32).contentShape(Rectangle())
            }
            .buttonStyle(.plain).help("Back to the selection (Esc)").padding(.leading, 14)
            Button(action: actions.start) { goLabel }
                .buttonStyle(.plain).help(model.kind == .gif ? "Start the GIF (Return)" : "Start recording (Return)")
        }
        .fixedSize()
        .foregroundStyle(.white)
        .padding(.leading, 16).padding(.trailing, 6)
        .frame(height: 52)
        .background(Capsule().fill(Color(red: 0x1F / 255.0, green: 0x20 / 255.0, blue: 0x24 / 255.0)))
        .overlay(Capsule().stroke(.white.opacity(0.1), lineWidth: 0.5))
        .shadow(color: .black.opacity(0.55), radius: 12, y: 8)
        .padding(EdgeInsets(top: 6, leading: 14, bottom: 22, trailing: 14))
        .environment(\.colorScheme, .dark)
    }

    @ViewBuilder private var videoPart: some View {
        ReadyIcon(help: micHelp, action: actions.toggleMic) {
            Image(systemName: !model.mic.isOn || model.micMuted ? "mic.slash.fill" : "mic.fill")
                .foregroundStyle(model.micNote == nil ? Color.white : Color.orange)
        }
        Button(action: actions.chooseMic) {
            HStack(spacing: 4) {
                Text(model.micName).font(.system(size: 13, weight: .medium)).lineLimit(1).truncationMode(.middle)
                    .frame(maxWidth: 170, alignment: .leading)
                Image(systemName: "chevron.up.chevron.down").font(.system(size: 9, weight: .bold)).opacity(0.7)
            }
            .foregroundStyle(.white.opacity(0.85)).frame(height: 32).contentShape(Rectangle())
        }
        .buttonStyle(.plain).help("Choose the microphone")
        .padding(.leading, -8)
        if model.mic.isOn, model.micNote == nil { LevelMeter(level: model.micMuted ? 0 : model.micLevel) }
        separator
        if model.computerMode != .off {
            ReadyIcon(help: computerHelp, action: actions.toggleComputer) {
                Image(systemName: model.computerOn ? "speaker.wave.2.fill" : "speaker.slash.fill")
                    .foregroundStyle(model.computerNote == nil ? Color.white : Color.orange)
            }
            if model.computerOn, model.computerNote == nil {
                LevelMeter(level: model.computerLevel, color: SoundColors.computer).padding(.leading, -8)
            }
            separator
        }
        ReadyIcon(help: model.camNote ?? (model.camOn ? "Webcam on, click to hide it" : "Webcam off, click to show it"), action: actions.toggleCamera) {
            Image(systemName: model.camOn ? "video.fill" : "video.slash.fill")
                .foregroundStyle(model.camOn ? SoundColors.microphone : model.camNote == nil ? Color.white : Color.orange)
        }
        Button(action: actions.chooseCamera) {
            Image(systemName: "chevron.down").font(.system(size: 9, weight: .bold)).opacity(0.7)
                .foregroundStyle(.white.opacity(0.85)).frame(width: 16, height: 32).contentShape(Rectangle())
        }
        .buttonStyle(.plain).help("Choose the camera")
        .padding(.leading, -10)
        Text("≈ \(model.megabytesPerMinute) MB/min")
            .font(.system(size: 12, weight: .semibold, design: .monospaced)).foregroundStyle(.white.opacity(0.65))
            .help("About this much a minute, for this area and your settings")
    }

    @ViewBuilder private var gifPart: some View {
        Text("GIF").font(.system(size: 13, weight: .heavy)).tracking(0.4)
            .padding(.horizontal, 8).padding(.vertical, 4)
            .background(RoundedRectangle(cornerRadius: 7).fill(Theme.accentColor))
        Text("No sound in a GIF").font(.system(size: 12.5, weight: .medium)).foregroundStyle(.white.opacity(0.55))
    }

    private var separator: some View {
        Rectangle().fill(.white.opacity(0.2)).frame(width: 1, height: 22)
    }

    private var countdownChip: some View {
        Button(action: actions.cycleCountdown) {
            HStack(spacing: 6) {
                Image(systemName: "timer").font(.system(size: 13, weight: .semibold))
                Text(Countdown.title(model.countdown)).font(.system(size: 12.5, weight: .semibold)).monospacedDigit()
            }
            .padding(.horizontal, 10).frame(height: 28)
            .background(Capsule().fill(.white.opacity(0.12)))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain).help("Countdown before the start: click for Off, 3, 5 or 10 seconds")
    }

    private var goLabel: some View {
        HStack(spacing: 8) {
            Circle().fill(.white).frame(width: 11, height: 11)
            Text(model.kind == .gif ? "Start GIF" : "Record").font(.system(size: 14.5, weight: .bold)).lineLimit(1)
            Image(systemName: "return").font(.system(size: 12, weight: .bold))
                .frame(width: 26, height: 24)
                .background(RoundedRectangle(cornerRadius: 6).fill(.white.opacity(0.22)))
        }
        .padding(.leading, 14).padding(.trailing, 8).frame(height: 40)
        .background(Capsule().fill(Color(nsColor: .systemRed)))
        .contentShape(Capsule())
    }

    private var micHelp: String {
        if let note = model.micNote { return note }
        if !model.mic.isOn { return "Microphone off, click to turn it on" }
        return model.micMuted ? "Microphone muted, click to turn it on" : "Microphone on, click to mute"
    }

    private var computerHelp: String {
        if let note = model.computerNote { return note }
        return model.computerOn ? "Computer audio on, click to mute" : "Computer audio muted, click to turn it on"
    }
}

/// An icon button in the ready bar, a soft circle on hover.
private struct ReadyIcon<Label: View>: View {
    let help: String
    let action: () -> Void
    @ViewBuilder let label: () -> Label
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            label().font(.system(size: 15, weight: .semibold)).frame(width: 32, height: 32)
                .background(Circle().fill(.white.opacity(hover ? 0.14 : 0)))
                .contentShape(Circle())
        }
        .buttonStyle(.plain).help(help).onHover { hover = $0 }
    }
}

/// Holds the ready bar in the overlay. A click on its empty parts stays here, so it cannot start a new selection.
final class ReadyBarView: NSView {
    private let host: NSHostingView<ReadyBar>

    init(model: ReadyModel, actions: ReadyActions) {
        host = NSHostingView(rootView: ReadyBar(model: model, actions: actions))
        super.init(frame: .zero)
        addSubview(host)
        fit()
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    override var isFlipped: Bool { true }

    /// As large as the bar wants to be right now.
    func fit() {
        let size = host.fittingSize
        host.frame = CGRect(origin: .zero, size: size)
        frame.size = size
    }

    override func mouseDown(with event: NSEvent) {}
}
