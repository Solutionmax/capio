import AppKit
import AVFoundation
import CapioCore
import SwiftUI

/// What the buttons under a large capture show and do.
@MainActor
final class LookModel: ObservableObject {
    let record: CaptureRecord
    let url: URL
    let tools = DrawModel()
    let player = LookPlayer()
    @Published var hasMarks = false
    let background = BackgroundModel()
    @Published var hasBackground = false
    /// The picture has see through edges of its own.
    @Published var isCut = false
    /// The marks are on the clipboard: closing loses nothing the user did not take along.
    @Published var isCopied = false
    /// "Discard your drawings?" instead of the buttons.
    @Published var asks = false
    /// On its way out.
    @Published var isGone = false
    @Published private(set) var isTicked = false

    var onCopy: () -> Void = {}
    var onDelete: () -> Void = {}
    var onDone: () -> Void = {}
    var onDiscard: () -> Void = {}
    var onTrim: () -> Void = {}

    init(record: CaptureRecord, url: URL) {
        self.record = record
        self.url = url
    }

    /// Something that is not in the file.
    var hasChanges: Bool { hasMarks || hasBackground }
    var hasUnsaved: Bool { hasChanges && !isCopied }

    /// Copied: a tick for a moment.
    func tick() {
        isTicked = true
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.3))
            self?.isTicked = false
        }
    }
}

/// The groups of glass under the picture.
struct LookPods: View {
    @ObservedObject var model: LookModel
    @ObservedObject var background: BackgroundModel
    @State private var isIn = Theme.isCalm
    static let gap: CGFloat = 10

    init(model: LookModel) {
        self.model = model
        background = model.background
    }

    private var kind: CaptureKind { model.record.kind }

    var body: some View {
        VStack(spacing: Self.gap) {
            if background.showsPanel, !model.asks {
                BackgroundPanel(model: background, isCut: model.isCut).transition(.opacity.combined(with: .scale(scale: 0.92, anchor: .bottom)))
            }
            HStack(spacing: 8) {
                if model.asks { question } else { buttons }
            }
        }
        .fixedSize()
        .padding(HUD.room)
        .scaleEffect(isIn && !model.isGone ? 1 : 0.9).offset(y: isIn && !model.isGone ? 0 : 14).opacity(isIn && !model.isGone ? 1 : 0)
        .animation(Theme.spring(0.36, damping: 0.74), value: isIn)
        .animation(Theme.isCalm ? nil : .easeOut(duration: 0.14), value: model.isGone)
        .animation(Theme.spring(0.3), value: model.asks)
        .animation(Theme.spring(0.3), value: model.hasChanges)
        .animation(Theme.spring(0.32, damping: 0.82), value: background.showsPanel)
        .frame(maxHeight: .infinity, alignment: .bottom)
        .task {
            try? await Task.sleep(for: .seconds(0.12))
            isIn = true
        }
    }

    @ViewBuilder private var buttons: some View {
        switch kind {
        case .screenshot: ToolsPod(model: model.tools)
        case .screencast: Pod { PlayerRow(player: model.player) }
        case .gif: EmptyView()
        }
        Pod {
            if kind == .screenshot { GlassButton(symbol: "photo.artframe", tip: "Background  G", isOn: background.showsPanel, soft: true, action: background.toggle) }
            GlassButton(symbol: model.isTicked ? "checkmark" : "square.on.square", tip: "Copy  ⌘C", action: model.onCopy)
            if kind == .screencast { GlassButton(symbol: "scissors", tip: "Trim", action: model.onTrim) }
            GlassButton(symbol: "trash", tip: "Delete  ⌘⌫", action: model.onDelete)
        }
        GoButton(title: model.hasChanges ? "Save" : "Done", key: "⏎", height: HUD.pod, action: model.onDone)
            .tip(model.hasChanges ? "Save as a new screenshot, the original stays as it is" : "Close  esc")
    }

    @ViewBuilder private var question: some View {
        Pod {
            Text(model.hasMarks ? "Discard your drawings?" : "Discard the background?").font(.system(size: 14.5, weight: .semibold)).padding(.horizontal, 12)
            GlassButton(title: "Discard", tip: "Discard  ⌘D", action: model.onDiscard)
        }
        GoButton(title: "Keep editing", key: "⏎", height: HUD.pod) { model.asks = false }
    }
}

/// Plays a video round and round, and knows where it is.
@MainActor
final class LookPlayer: ObservableObject {
    @Published private(set) var isPlaying = false
    /// Seconds.
    @Published private(set) var time: Double = 0
    @Published private(set) var length: Double = 0
    let player = AVPlayer()
    private var clock: Any?
    private var end: NSObjectProtocol?

    func start(_ url: URL) -> AVPlayer {
        let asset = AVURLAsset(url: url), item = AVPlayerItem(asset: asset)
        player.replaceCurrentItem(with: item)
        clock = player.addPeriodicTimeObserver(forInterval: CMTime(value: 1, timescale: 30), queue: .main) { [weak self] t in
            MainActor.assumeIsolated { self?.time = t.seconds }
        }
        end = NotificationCenter.default.addObserver(forName: AVPlayerItem.didPlayToEndTimeNotification, object: item, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.seek(to: 0); self?.player.play() }
        }
        Task { [weak self] in
            if let d = try? await asset.load(.duration).seconds, d.isFinite { self?.length = d }
        }
        if !Theme.isCalm { toggle() }
        return player
    }

    func toggle() {
        isPlaying.toggle()
        if isPlaying { player.play() } else { player.pause() }
    }

    func seek(to t: Double) {
        let to = min(max(t, 0), length)
        time = to
        player.seek(to: CMTime(seconds: to, preferredTimescale: 600), toleranceBefore: .zero, toleranceAfter: .zero)
    }

    func step(_ seconds: Double) { seek(to: time + seconds) }

    func stop() {
        player.pause()
        if let clock { player.removeTimeObserver(clock) }
        if let end { NotificationCenter.default.removeObserver(end) }
        clock = nil; end = nil
        player.replaceCurrentItem(with: nil)
    }
}

/// Play, where it is, and the time.
private struct PlayerRow: View {
    @ObservedObject var player: LookPlayer
    private static let width: CGFloat = 300

    var body: some View {
        GlassButton(symbol: player.isPlaying ? "pause.fill" : "play.fill", tip: player.isPlaying ? "Pause  Space" : "Play  Space", action: player.toggle)
        let share = player.length > 0 ? min(player.time / player.length, 1) : 0
        Capsule().fill(HUD.fill).frame(width: Self.width, height: 6)
            .overlay(alignment: .leading) { Capsule().fill(Theme.accentLit).frame(width: max(Self.width * share, 6)) }
            .overlay(alignment: .leading) { Circle().fill(.white).frame(width: 14, height: 14).shadow(radius: 2, y: 1).offset(x: Self.width * share - 7) }
            .frame(height: HUD.button).contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { player.seek(to: $0.location.x / Self.width * player.length) })
            .accessibilityElement().accessibilityLabel("Position").accessibilityValue(CaptureNaming.duration(player.time))
            .accessibilityAdjustableAction { player.step($0 == .increment ? 1 : -1) }
        Text("\(CaptureNaming.duration(player.time)) / \(CaptureNaming.duration(player.length))").font(.rounded(13)).foregroundStyle(HUD.mute)
            .fixedSize().padding(.horizontal, 10)
    }
}
