import AppKit
import CapioCore
import SwiftUI

/// The blue of the computer's sound, next to the green of the microphone.
enum SoundColors {
    static let microphone = Color.green
    static let computer = Color(red: 0x7D / 255.0, green: 0xA8 / 255.0, blue: 1)
}

/// The dark pill while recording: time and size so far, the sound and webcam toggles, pause, trim and Stop.
struct RecordingBar: View {
    @ObservedObject var model: RecordingModel
    let mic: () -> Void
    let camera: () -> Void
    let pause: () -> Void
    let stop: () -> Void
    var computer: () -> Void = {}
    var trim: () -> Void = {}
    @State private var blink = false

    var body: some View {
        HStack(spacing: 4) {
            Circle().fill(Color.red).frame(width: 9, height: 9)
                .opacity(model.paused || blink ? 0.35 : 1)
                .animation(.easeInOut(duration: 0.7).repeatForever(autoreverses: true), value: blink)
                .onAppear { blink = true }
                .padding(.leading, 14)
            Text(model.saving ? "Saving…" : CaptureNaming.duration(model.elapsed))
                .font(.system(size: 14, weight: .semibold, design: .monospaced)).monospacedDigit()
                .padding(.leading, 8)
            if !model.saving {
                Text(RecordingSize.text(bytes: model.bytes))
                    .font(.system(size: 12, weight: .semibold, design: .monospaced))
                    .foregroundStyle(.white.opacity(0.7))
                    .frame(minWidth: 46, alignment: .leading)
                    .padding(.leading, 6)
                    .help("Size so far")
            }
            Rectangle().fill(.white.opacity(0.22)).frame(width: 0.5, height: 22).padding(.horizontal, 6)
            if model.kind == .screencast {
                if model.hasMic {
                    BarButton(help: model.micOn ? "Microphone on, click to mute" : "Microphone muted, click to turn on", action: mic) {
                        HStack(spacing: 6) {
                            Image(systemName: model.micOn ? "mic.fill" : "mic.slash.fill")
                            if model.micOn { LevelMeter(level: model.level) }
                        }
                    }
                }
                if model.hasComputer {
                    BarButton(help: model.computerOn ? "Computer audio on, click to mute" : "Computer audio muted, click to turn on",
                              action: computer) {
                        HStack(spacing: 6) {
                            Image(systemName: model.computerOn ? "speaker.wave.2.fill" : "speaker.slash.fill")
                            if model.computerOn { LevelMeter(level: model.computerLevel, color: SoundColors.computer) }
                        }
                    }
                }
                BarButton(help: model.camOn ? "Hide webcam" : "Show webcam", action: camera) {
                    Image(systemName: model.camOn ? "video.fill" : "video.slash.fill")
                        .foregroundStyle(model.camOn ? SoundColors.microphone : Color.white)
                }
            }
            BarButton(help: model.paused ? "Resume" : "Pause", action: pause) {
                Image(systemName: model.paused ? "play.fill" : "pause.fill")
            }
            if model.kind == .screencast {
                ScissorsButton(action: trim).disabled(model.saving).padding(.leading, 2)
            }
            Button(action: stop) {
                HStack(spacing: 6) {
                    RoundedRectangle(cornerRadius: 2.5).fill(.white).frame(width: 10, height: 10)
                    Text("Stop").font(.system(size: 13, weight: .semibold)).lineLimit(1)
                }
                .fixedSize()
                .padding(.horizontal, 13).frame(height: 36)
                .background(Capsule().fill(Color(nsColor: .systemRed)))
            }
            .buttonStyle(.plain).help("Stop and save (⌃⌘4)").disabled(model.saving).padding(.leading, 4)
        }
        .fixedSize()
        .foregroundStyle(.white)
        .padding(.trailing, 5)
        .frame(height: 46)
        .background(Capsule().fill(Color(white: 0.1, opacity: 0.82)))
        .overlay(Capsule().stroke(.white.opacity(0.12), lineWidth: 0.5))
        .shadow(color: .black.opacity(0.4), radius: 14, y: 6)
        .padding(14)
        .environment(\.colorScheme, .dark)
    }
}

/// Stop, then straight into Trim Video.
private struct ScissorsButton: View {
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: "scissors").font(.system(size: 14, weight: .semibold))
                .frame(width: 34, height: 34)
                .background(Circle().fill(.white.opacity(hover ? 0.24 : 0.14)))
        }
        .buttonStyle(.plain).help("Stop and trim").onHover { hover = $0 }
        .accessibilityLabel("Stop and trim")
    }
}

struct BarButton<Label: View>: View {
    let help: String
    let action: () -> Void
    @ViewBuilder let label: () -> Label
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            label().font(.system(size: 15, weight: .semibold)).padding(.horizontal, 10).frame(minWidth: 36, minHeight: 36)
                .background(Capsule().fill(.white.opacity(hover ? 0.14 : 0)))
        }
        .buttonStyle(.plain).help(help).onHover { hover = $0 }
    }
}

struct LevelMeter: View {
    let level: Float
    var color: Color = SoundColors.microphone

    var body: some View {
        HStack(alignment: .bottom, spacing: 2) {
            ForEach(0..<4) { i in
                RoundedRectangle(cornerRadius: 1.5)
                    .fill(Float(i) / 4 < level ? color : Color.white.opacity(0.25))
                    .frame(width: 3, height: CGFloat(5 + i * 3))
            }
        }
        .animation(.easeOut(duration: 0.12), value: level)
    }
}
