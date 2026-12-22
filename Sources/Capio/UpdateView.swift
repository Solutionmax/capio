import CapioCore
import SwiftUI

/// A new version: what is new, one button, and the icon itself fills up while it comes in.
struct UpdateView: View {
    static let width: CGFloat = 468, tallest: CGFloat = 650
    /// Between the rows and the foot when there is room, and the edge where rows fade when there is not.
    private static let gap: CGFloat = 36, leastGap: CGFloat = 14

    @ObservedObject var model: UpdateController
    /// How high the window should be.
    var onHeight: (CGFloat) -> Void = { _ in }
    @AppStorage(Prefs.Key.autoInstall) private var autoInstall = false
    @State private var head: CGFloat = 0
    @State private var rows: CGFloat = 0
    @State private var foot: CGFloat = 0

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 0) {
                FillingIcon(level: level).padding(.top, 44).padding(.bottom, 20)
                Text(title).font(.system(size: title.count > 16 ? 23 : 34, weight: .bold)).tracking(title.count > 16 ? -0.5 : -1.2)
                    .frame(minHeight: 40).accessibilityAddTraits(.isHeader)
                Text(line).font(.system(size: 14, weight: .medium)).monospacedDigit().foregroundStyle(Clear.mute).padding(.top, 4).padding(.bottom, 21)
                    .contentTransition(.opacity)
            }
            .multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true).padding(.horizontal, 24)
            .onGeometryChange(for: CGFloat.self, of: \.size.height) { head = $0 }
            if !notes.isEmpty { news }
            Spacer(minLength: 0)
            footer.padding(EdgeInsets(top: 10, leading: 24, bottom: 20, trailing: 24)).onGeometryChange(for: CGFloat.self, of: \.size.height) { foot = $0 }
        }
        .frame(width: Self.width).frame(maxHeight: .infinity, alignment: .top)
        .background(alignment: .top) {
            RadialGradient(colors: [Theme.accentColor.opacity(0.2), .clear], center: UnitPoint(x: 0.5, y: 0.2), startRadius: 0, endRadius: 250).frame(height: 300)
        }
        .followsAccent()
        .onChange(of: height, initial: true) { _, h in if head > 0, foot > 0 { onHeight(h) } }
        .animation(Theme.spring(0.34, damping: 0.9), value: step)
    }

    private var height: CGFloat { min(head + foot + (notes.isEmpty ? 8 : rows + Self.gap), Self.tallest) }

    // MARK: what it says

    private var info: UpdateInfo? {
        switch model.phase {
        case .available(let i), .downloading(let i, _), .ready(let i): return i
        case .checking, .upToDate, .failed: return nil
        }
    }

    private var notes: [UpdateNote] { UpdateNote.all(info?.notes ?? []) }

    /// Which buttons there are.
    private var step: Int {
        switch model.phase {
        case .available: return 0
        case .downloading: return 1
        case .ready: return 2
        case .checking: return 3
        case .upToDate, .failed: return 4
        }
    }

    private var level: CGFloat {
        switch model.phase {
        case .downloading(_, let f): return f
        case .checking: return 0
        default: return 1
        }
    }

    private var title: String {
        switch model.phase {
        case .checking: return "One moment"
        case .available(let i), .downloading(let i, _): return "Capio \(UpdateInfo.short(i.version))"
        case .ready: return "Ready"
        case .upToDate: return "Up to date"
        case .failed(let what, _): return what
        }
    }

    private var line: String {
        switch model.phase {
        case .checking: return "Looking for a new version"
        case .available(let i): return "You have \(UpdateInfo.short(model.current)). \(i.size > 0 ? UpdateInfo.megabytes(i.size) + ", signed" : "Signed") by SolutionMAX"
        case .downloading(_, let f):
            let left = model.timeLeft(at: f)
            return left.isEmpty ? "Downloading. You can keep working" : "Downloading, \(left) left. You can keep working"
        case .ready: return "Restarting takes a second. Nothing you kept is lost"
        case .upToDate: return "Capio \(UpdateInfo.short(model.current)) is the newest version"
        case .failed(_, let why): return why
        }
    }

    // MARK: parts

    private var news: some View {
        ScrollView {
            VStack(spacing: 9) { ForEach(Array(notes.enumerated()), id: \.offset) { i, n in NewsRow(note: n, hasPicture: i < 3).melts(i + 2) } }
                .padding(.horizontal, 24).padding(.bottom, Self.leastGap)
                .onGeometryChange(for: CGFloat.self, of: \.size.height) { rows = $0 - Self.leastGap }
        }
        .scrollIndicators(.automatic).scrollBounceBehavior(.basedOnSize)
        .mask { VStack(spacing: 0) { Color.black; LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: Self.leastGap) } }
    }

    private var footer: some View {
        VStack(spacing: 14) {
            if info != nil {
                HStack(spacing: 12) {
                    Text("Install updates by itself from now on").font(.system(size: 14, weight: .medium))
                    Spacer(minLength: 0)
                    Toggle("Install updates by itself from now on", isOn: $autoInstall).toggleStyle(GlassSwitch())
                }
                .padding(.horizontal, 6)
            }
            HStack(spacing: 9) { buttons }.transition(.opacity)
        }
    }

    @ViewBuilder private var buttons: some View {
        switch model.phase {
        case .available(let i):
            SettingButton("Skip \(UpdateInfo.short(i.version))", height: 48) { model.skip() }.help("Do not offer this version again")
            SettingButton("Later", height: 48) { model.close() }.help("Not now (Esc)").keyboardShortcut(.cancelAction)
            GoButton(title: "Install update", height: 48, isWide: true) { model.install() }.help("Downloads it and checks the signature (Return)").keyboardShortcut(.defaultAction)
        case .downloading(let i, let f):
            SettingButton("Cancel", height: 48) { model.cancelDownload() }.help("Stop downloading (Esc)").keyboardShortcut(.cancelAction)
            LoadBar(level: f, text: i.size > 0 ? "\(UpdateInfo.megabytes(Int(Double(i.size) * f), like: i.size)) of \(UpdateInfo.megabytes(i.size))" : "\(Int(f * 100)) %")
        case .ready:
            SettingButton("When I quit", height: 48) { model.installWhenQuitting() }.help("Installs it when you quit Capio (Esc)").keyboardShortcut(.cancelAction)
            GoButton(title: "Restart now", height: 48, isWide: true) { model.relaunch() }.help("Starts Capio again in the new version (Return)").keyboardShortcut(.defaultAction)
        case .checking:
            SettingButton("Close", height: 48) { model.close() }.help("Close (Esc)").keyboardShortcut(.cancelAction)
        case .upToDate, .failed:
            GoButton(title: "OK", height: 48, isWide: true) { model.close() }.help("Close (Return)").keyboardShortcut(.defaultAction)
        }
    }
}

/// The grey icon fills with the coloured one, with a little swell on top while it does.
private struct FillingIcon: View {
    let level: CGFloat

    var body: some View {
        TimelineView(.animation(paused: Theme.isCalm || level >= 1 || level <= 0)) { time in
            ZStack {
                if level < 1 { AppMark(size: 116, isGrey: true) }
                AppMark(size: 116).mask {
                    Swell(level: level, phase: Theme.isCalm ? 0 : time.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 1_000) * 6.6)
                        .animation(Theme.spring(0.4, damping: 0.95), value: level).padding(-16)
                }
            }
        }
        // It lands: a little jump when it is full.
        .keyframeAnimator(initialValue: 1.0, trigger: level >= 1) { icon, scale in icon.scaleEffect(scale) } keyframes: { _ in
            SpringKeyframe(Theme.isCalm || level < 1 ? 1 : 1.09, duration: 0.18)
            SpringKeyframe(1, duration: 0.4, spring: .init(response: 0.34, dampingRatio: 0.6))
        }
    }
}

/// Everything under a wavy line; 16 points around the icon belong to its shadow.
private struct Swell: Shape {
    var level: CGFloat
    let phase: Double
    var animatableData: CGFloat { get { level } set { level = newValue } }

    func path(in r: CGRect) -> Path {
        guard level < 0.999 else { return Path(r) }
        guard level > 0.001 else { return Path() }
        let icon = r.insetBy(dx: 16, dy: 16), top = icon.maxY - icon.height * level, swell = 4 * sin(level * .pi)
        let points = stride(from: r.minX, through: r.maxX, by: 4).map { x in CGPoint(x: x, y: top + swell * sin((x - icon.minX) / 9.6 * 0.95 + phase)) }
        return Path { p in p.addLines(points + [CGPoint(x: r.maxX, y: r.maxY), CGPoint(x: r.minX, y: r.maxY)]); p.closeSubpath() }
    }
}

/// The big button while it counts.
private struct LoadBar: View {
    let level: CGFloat
    let text: String

    var body: some View {
        Text(text).font(.rounded(15)).foregroundStyle(.white).contentTransition(.numericText())
            .frame(maxWidth: .infinity).frame(height: 48)
            .background {
                GeometryReader { g in
                    Rectangle().fill(Theme.goFill).frame(width: g.size.width * min(max(level, 0), 1)).animation(Theme.spring(0.4, damping: 0.95), value: level)
                }
                .background(Theme.accentTrack).clipShape(Capsule())
            }
            .accessibilityElement().accessibilityLabel("Downloading").accessibilityValue(text)
    }
}

/// One thing that is new.
private struct NewsRow: View {
    let note: UpdateNote
    let hasPicture: Bool

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 20, style: .continuous)
        HStack(spacing: 15) {
            if hasPicture { NewsPicture(topic: note.topic) }
            VStack(alignment: .leading, spacing: 2) {
                if let title = note.title { Text(title).font(.system(size: 14, weight: .semibold)) }
                if !note.text.isEmpty { Text(note.text).settingNote().foregroundStyle(note.title == nil ? Clear.text : Clear.mute) }
            }
            .fixedSize(horizontal: false, vertical: true).padding(.vertical, 2)
            Spacer(minLength: 0)
        }
        .padding(EdgeInsets(top: 9, leading: hasPicture ? 9 : 16, bottom: 9, trailing: 16)).frame(minHeight: hasPicture ? 70 : 44)
        .background(shape.fill(Clear.card)).overlay(shape.strokeBorder(Clear.line, lineWidth: 0.5))
        .accessibilityElement(children: .combine)
    }
}

/// A sign on a coloured tile that says what it is about.
private struct NewsPicture: View {
    let topic: UpdateNote.Topic

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 13, style: .continuous), look = Self.look(topic)
        Image(systemName: look.symbol).font(.system(size: 22, weight: .semibold)).foregroundStyle(.white)
            .shadow(color: .black.opacity(0.2), radius: 3, y: 1.5)
            .frame(width: 78, height: 52)
            .background(LinearGradient(colors: [Color(nsColor: Theme.ns(RGBA(hex: look.top))), Color(nsColor: Theme.ns(RGBA(hex: look.bottom)))], startPoint: .top, endPoint: .bottom))
            .clipShape(shape).overlay(shape.strokeBorder(.white.opacity(0.25), lineWidth: 0.75))
            .accessibilityHidden(true)
    }

    private static func look(_ topic: UpdateNote.Topic) -> (symbol: String, top: UInt32, bottom: UInt32) {
        switch topic {
        case .camera: return ("web.camera", 0xF08A6E, 0xD2553B)
        case .clipboard: return ("list.clipboard", 0x7E7FF5, 0x4B4CD0)
        case .page: return ("arrow.up.and.down.text.horizontal", 0x4FA3B3, 0x1F6475)
        case .sound: return ("waveform", 0x45BE86, 0x17805A)
        case .drawing: return ("scribble.variable", 0xE77AAE, 0xB83F7C)
        case .look: return ("circle.lefthalf.filled", 0x5B7488, 0x223444)
        case .recording: return ("video", 0xE98068, 0xB9432F)
        case .sharing: return ("link", 0x62A8E8, 0x2A6DB8)
        case .keys: return ("keyboard", 0x7F90A3, 0x465668)
        case .updates: return ("arrow.triangle.2.circlepath", 0x3FB59B, 0x137763)
        case .other: return ("sparkles", 0x9C7BEA, 0x6242B8)
        }
    }
}
