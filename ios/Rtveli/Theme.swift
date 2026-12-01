import RtveliKit
import SwiftUI

/// The design system, the same as the desktop app's (`ui/style.rs`, with its palette in `retone`)
/// and the web client's (`:root` in `style.css`): two surfaces, a few fills mixed from them, the
/// status colours, corners and the type scale. Change all three together.
enum Theme {
    // Surfaces, with a trace of the grape's hue (300 in oklch).

    /// The window: the list of chats, behind the cards. oklch(0.965 0.005 300), oklch(0.165 0.008 300).
    static let window = Color(light: 0xF4F3F6, dark: 0x0F0E11)
    /// The card a chat and its details sit on. White, and oklch(0.225 0.008 300).
    static let card = Color(light: 0xFFFFFF, dark: 0x1C1B1F)
    /// Text on the card.
    static let ink = Color(light: 0x1A1C1F, dark: 0xEFF0F2)
    static let muted = Color(light: 0x606369, dark: 0xA2A5AA)
    static let faint = Color(light: 0x8D9096, dark: 0x74777C)
    /// A line around a box or between rows. oklch(0.9 0.005 300), and white at 8%.
    static let border = Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: 0.08) : UIColor(rgb: 0xDEDDE1) })

    // Fills: the card with a little of the ink in it (mixed in oklab), so they show on the card in
    // light and dark alike.

    /// Cards and blocks: a box that sits on the card without shouting. 4%.
    static let tone = Color(light: 0xF5F5F5, dark: 0x232226)
    /// Under a finger, where the system's own highlight doesn't apply. 6%.
    static let hover = Color(light: 0xEFEFF0, dark: 0x272529)
    /// The chosen row or segment. 9%.
    static let selected = Color(light: 0xE8E8E8, dark: 0x2C2B2F)
    /// Your own messages, and a small pill's fill (a tag). 9%, as `selected`.
    static let bubble = selected
    /// The empty part of a meter. 10%.
    static let track = Color(light: 0xE5E5E6, dark: 0x2E2D31)

    // The accent, as chosen in Settings (grape, the logo's, unless chosen otherwise), in two
    // tones: a fill white reads on (Send, badges, prominent buttons) and an ink that reads on the
    // card (accent words and icons). The desktop's `accent_tones()` has the same values.

    static var accent: Accent { Accent(rawValue: UserDefaults.standard.string(forKey: Preference.accent) ?? "") ?? .grape }
    static var accentFill: Color { accent.fill }
    static var accentInk: Color { accent.ink }
    /// A chip that's on: the card with 16% of the accent in it.
    static var chosen: Color { accent.fill.opacity(0.18) }

    // States: a colour for the mark or the word, and a tint to fill behind it.

    static let ok = Color(light: 0x007F38, dark: 0x00D463)
    static let info = Color(light: 0x0065CC, dark: 0x7BB3FF)
    static let warn = Color(light: 0x8D5E00, dark: 0xEBA000)
    static let bad = Color(light: 0xC6001F, dark: 0xFF8A82)
    static let okBg = Color(light: 0xD3FBDA, dark: 0x0F3118)
    static let infoBg = Color(light: 0xE4F0FF, dark: 0x132946)
    static let warnBg = Color(light: 0xFFEBD1, dark: 0x3A2400)
    static let badBg = Color(light: 0xFFE9E6, dark: 0x421C19)
    /// The edge of something that waits on you: the warning colour, softened into the line.
    static let waiting = warn.opacity(0.45)

    // Corners.

    /// Chips, inline code, tags.
    static let chipRadius: CGFloat = 6
    /// Rows, inputs, buttons, blocks inside a message.
    static let rowRadius: CGFloat = 8
    /// Cards, the composer, popovers.
    static let cardRadius: CGFloat = 12

    // Sizes.

    /// A one-line block: a step, a group of steps, a diff's header.
    static let row: CGFloat = 32
    /// The face at the top of the details.
    static let hero: CGFloat = 48
    /// The widest a chat's column gets, on an iPad.
    static let column: CGFloat = 760

    // The type scale every client shares: small 11/16, text 13/20, mono 12/18 and title 15, as
    // Dynamic Type styles of those sizes so the phone's own text size still scales them. Text goes
    // through these roles, never a size of its own; `reading` gives the longer texts their line
    // height.

    /// What people read and press: messages, rows, inputs. 13.
    static let text = Font.footnote
    /// Names and row titles.
    static let strong = Font.footnote.weight(.semibold)
    /// Captions, times, counts, badges, statuses, previews, card headers. 11.
    static let small = Font.caption2
    static let smallStrong = Font.caption2.weight(.semibold)
    /// A screen's or a chat's title, and a heading in Markdown. 15.
    static let title = Font.subheadline.weight(.semibold)
    /// Code, diffs, what a tool was given and printed, branches. 12.
    static let mono = Font.caption.monospaced()
    /// The app's name where it introduces itself: signing in, the drawer. The one size above
    /// `title`.
    static let display = Font.title2.bold()
    /// What `text` adds between lines, for 20 over its 18: messages and Markdown.
    static let reading: CGFloat = 2
}

extension UIColor {
    /// A colour by its hex code, 0xRRGGBB.
    convenience init(rgb: UInt32) {
        self.init(
            red: CGFloat((rgb >> 16) & 0xFF) / 255, green: CGFloat((rgb >> 8) & 0xFF) / 255, blue: CGFloat(rgb & 0xFF) / 255, alpha: 1)
    }
}

extension Color {
    /// One colour in the light and another in the dark, by their hex codes.
    init(light: UInt32, dark: UInt32) {
        self.init(uiColor: UIColor { $0.userInterfaceStyle == .dark ? UIColor(rgb: dark) : UIColor(rgb: light) })
    }
}

extension Color {
    init(_ rgb: RGB) {
        self.init(.sRGB, red: rgb.red, green: rgb.green, blue: rgb.blue)
    }
}

/// An agent's avatar: its shape in its colour, shaded, with two eyes that blink when the pointer
/// arrives, or when it's tapped where it asks for that. Drawn from the same parts as the desktop app's and the web client's
/// (`Avatar` in RtveliKit).
struct AgentFace: View {
    let look: Look
    var size: CGFloat = 32
    /// A dot in its corner while it works.
    var busy = false
    /// Whether a tap blinks it. Only where the avatar isn't part of something tappable: any tap
    /// gesture on it, even a simultaneous one, keeps a list row or button around it from taking
    /// the tap.
    var blinksOnTap = false

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// How many times it has blinked: each new one plays the blink once.
    @State private var blinks = 0

    var body: some View {
        Canvas { context, canvas in
            let scale = canvas.width / Avatar.box
            let color = Color(Avatar.color(swatch: look.color))
            // The shape in its own layer, so the shading drawn over it with `sourceAtop` lands only
            // where the shape is, and once where parts overlap: what the other clients' mask does.
            context.drawLayer { layer in
                for part in Avatar.parts(shape: look.shape) {
                    let (path, stroke) = Self.path(part)
                    let scaled = path.applying(CGAffineTransform(scaleX: scale, y: scale))
                    layer.fill(scaled, with: .color(color))
                    if stroke > 0 {
                        layer.stroke(scaled, with: .color(color), style: StrokeStyle(lineWidth: stroke * scale, lineJoin: .round))
                    }
                }
                let side = canvas.width
                let box = Path(CGRect(x: 0, y: 0, width: side, height: side))
                let shading = Avatar.shading
                layer.blendMode = .sourceAtop
                layer.fill(
                    box,
                    with: .linearGradient(
                        Self.gradient(shading.shade), startPoint: CGPoint(x: shading.x1 * side, y: shading.y1 * side),
                        endPoint: CGPoint(x: shading.x2 * side, y: shading.y2 * side)))
                layer.fill(
                    box,
                    with: .radialGradient(
                        Self.gradient(shading.glow), center: CGPoint(x: shading.cx * side, y: shading.cy * side),
                        startRadius: 0, endRadius: shading.r * side))
            }
        }
        .keyframeAnimator(initialValue: 0.0, trigger: blinks) { face, shut in
            face.overlay { Canvas { [look] context, canvas in Self.drawEyes(context, look: look, side: canvas.width, shut: shut) } }
        } keyframes: { _ in
            // As on the desktop: closed over 60 ms, opening from 70 ms, open again by 140.
            LinearKeyframe(1.0, duration: 0.06, timingCurve: .easeIn)
            LinearKeyframe(1.0, duration: 0.01)
            LinearKeyframe(0.0, duration: 0.07, timingCurve: .easeOut)
        }
        .frame(width: size, height: size)
        .onHover { if $0 { blink() } }
        .modifier(BlinkOnTap(on: blinksOnTap, blink: blink))
        .overlay(alignment: .bottomTrailing) {
            if busy {
                Circle().fill(Theme.info)
                    .frame(width: size * 0.3, height: size * 0.3)
                    .overlay(Circle().stroke(Theme.card, lineWidth: 1.5))
            }
        }
        .accessibilityHidden(true)
    }

    private func blink() {
        if !reduceMotion { blinks += 1 }
    }

    /// The eyes, unshaded over the shading. `shut` from 0 (open) to 1 closes each about its middle
    /// to a dot as tall as it is wide.
    nonisolated private static func drawEyes(_ context: GraphicsContext, look: Look, side: CGFloat, shut: Double) {
        let (width, open, gap) = (max(side * 0.085, 1.5), max(side * 0.2, 3), side * 0.14)
        let height = open - (open - width) * shut
        let top = side * Avatar.eyeLine(shape: look.shape) - height / 2
        let left = side / 2 - gap / 2 - width
        let eyes = Avatar.darkEyes(swatch: look.color) ? Color(Avatar.darkEye) : .white
        for x in [left, left + width + gap] {
            let eye = Path(roundedRect: CGRect(x: x, y: top, width: width, height: height), cornerRadius: width / 2)
            context.fill(eye, with: .color(eyes))
        }
    }

    private static func gradient(_ stops: [Avatar.Stop]) -> Gradient {
        Gradient(stops: stops.map { Gradient.Stop(color: Color(white: $0.white, opacity: $0.opacity), location: $0.offset) })
    }

    /// One part as a path in the 24 by 24 box, and how thick to outline it.
    private static func path(_ part: Avatar.Part) -> (Path, CGFloat) {
        switch part {
        case .circle(let cx, let cy, let r):
            return (Path(ellipseIn: CGRect(x: cx - r, y: cy - r, width: 2 * r, height: 2 * r)), 0)
        case .ellipse(let cx, let cy, let rx, let ry):
            return (Path(ellipseIn: CGRect(x: cx - rx, y: cy - ry, width: 2 * rx, height: 2 * ry)), 0)
        case .rect(let x, let y, let width, let height, let radius):
            return (Path(roundedRect: CGRect(x: x, y: y, width: width, height: height), cornerRadius: radius), 0)
        case .path(let steps, let stroke):
            var path = Path()
            for step in steps {
                switch step {
                case .move(let x, let y): path.move(to: CGPoint(x: x, y: y))
                case .line(let x, let y): path.addLine(to: CGPoint(x: x, y: y))
                case .curve(let c1x, let c1y, let c2x, let c2y, let x, let y):
                    path.addCurve(to: CGPoint(x: x, y: y), control1: CGPoint(x: c1x, y: c1y), control2: CGPoint(x: c2x, y: c2y))
                case .arc(let cx, let cy, let r, let from, let to):
                    // On screen y grows downwards, so angles growing are clockwise as seen.
                    path.addArc(center: CGPoint(x: cx, y: cy), radius: r, startAngle: .degrees(from), endAngle: .degrees(to), clockwise: false)
                case .close: path.closeSubpath()
                }
            }
            return (path, stroke)
        }
    }
}

/// A tap that blinks an avatar, added only when asked for: with none, taps go to whatever the
/// avatar sits in.
private struct BlinkOnTap: ViewModifier {
    let on: Bool
    let blink: () -> Void

    func body(content: Content) -> some View {
        if on {
            content.contentShape(Rectangle()).onTapGesture(perform: blink)
        } else {
            content
        }
    }
}

/// A person's avatar: their name's first letter on their colour.
struct PersonFace: View {
    let id: PersonID
    let name: String
    var size: CGFloat = 32

    var body: some View {
        Circle().fill(Color(Avatar.personColor(id: id)))
            .frame(width: size, height: size)
            .overlay {
                Text(Avatar.initial(of: name)).font(.system(size: size * 0.46, weight: .semibold)).foregroundStyle(.white)
            }
            .accessibilityHidden(true)
    }
}

/// An agent's face by its id: as the workspace has it, or (the agent gone) as its id gives.
@MainActor
func agentFace(_ agent: AgentID, in snapshot: Snapshot?, size: CGFloat = 32, busy: Bool = false, blinksOnTap: Bool = false) -> AgentFace {
    AgentFace(look: snapshot?.agent(agent)?.face ?? Avatar.look(forID: agent), size: size, busy: busy, blinksOnTap: blinksOnTap)
}

/// A count of news, as a pill: "3", or "99+".
struct CountPill: View {
    let count: Int

    var body: some View {
        Text(count > 99 ? "99+" : String(count))
            .font(Theme.smallStrong).monospacedDigit()
            .foregroundStyle(.white)
            .padding(.horizontal, 6).padding(.vertical, 2)
            .background(Theme.accentFill, in: Capsule())
    }
}

/// A card: something that asks, or shows a change. One that waits on you has a warmer edge.
struct Card<Content: View>: View {
    var waiting = false
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 8) { content }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .boxed(Theme.cardRadius, edge: waiting ? Theme.waiting : Theme.border)
    }
}

/// A card with a line across its top saying what it is (a hand-off, a workflow's step, an
/// agent asking), and what it's about under it.
struct HeadedCard<Head: View, Content: View>: View {
    var strip: Color?
    var edge: Color = Theme.border
    @ViewBuilder var head: Head
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) { head }
                .font(Theme.small.weight(.medium)).foregroundStyle(strip == nil ? Theme.muted : Theme.ink)
                .padding(.horizontal, 12).padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(strip ?? .clear)
                .overlay(alignment: .bottom) { if strip == nil { Theme.border.frame(height: 1) } }
            VStack(alignment: .leading, spacing: 8) { content }
                .padding(.horizontal, 12).padding(.vertical, 10)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .boxed(Theme.cardRadius, edge: edge)
    }
}

extension View {
    /// The box every block in the chat is drawn in: the card's tone, a line around it, these corners.
    func boxed(_ radius: CGFloat = Theme.rowRadius, fill: Color = Theme.tone, edge: Color = Theme.border) -> some View {
        background(fill, in: RoundedRectangle(cornerRadius: radius))
            .clipShape(RoundedRectangle(cornerRadius: radius))
            .overlay(RoundedRectangle(cornerRadius: radius).strokeBorder(edge, lineWidth: 1))
    }
}

/// How a step went, as a mark that doesn't need its colour to be read: a check, a cross, a
/// spinner while it runs, a ring while it waits. The desktop and the web draw the same.
struct StateMark: View {
    let status: ToolStatus

    var body: some View {
        Group {
            switch status {
            case .completed: Image(systemName: "checkmark").font(.system(size: 11, weight: .semibold)).foregroundStyle(Theme.ok)
            case .failed: Image(systemName: "xmark").font(.system(size: 11, weight: .semibold)).foregroundStyle(Theme.bad)
            case .inProgress: Spinner(size: 11)
            default: Circle().strokeBorder(Theme.faint, lineWidth: 1.5).frame(width: 8, height: 8)
            }
        }
        .frame(width: 14, height: 14)
        .accessibilityHidden(true)
    }
}

/// An arc going round, in the info colour: something running.
struct Spinner: View {
    var size: CGFloat = 12

    var body: some View {
        TimelineView(.animation) { time in
            let turn = time.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 0.8) / 0.8
            ZStack {
                Circle().stroke(Theme.info.opacity(0.3), lineWidth: 1.5)
                Circle().trim(from: 0, to: 0.25).stroke(Theme.info, style: StrokeStyle(lineWidth: 1.5, lineCap: .round))
                    .rotationEffect(.degrees(turn * 360))
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// How an agent is, as a dot and a word in a small pill.
struct StatusTag: View {
    let status: Status

    var body: some View {
        HStack(spacing: 5) {
            Circle().fill(color).frame(width: 6, height: 6)
            Text(statusWord(status))
        }
        .font(Theme.small).foregroundStyle(Theme.muted)
        .padding(.horizontal, 6).frame(minHeight: 18)
        .background(Theme.bubble, in: RoundedRectangle(cornerRadius: Theme.chipRadius))
        .accessibilityIdentifier("status")
    }

    private var color: Color {
        switch status {
        case .ready: Theme.ok
        case .stopped: Theme.bad
        default: status.isBusy ? Theme.info : Theme.faint
        }
    }
}

/// A pill that turns something on or off, or picks one of a few: tinted with the accent while on.
struct ToggleChip<Label: View>: View {
    let on: Bool
    var systemImage: String?
    @ViewBuilder var label: Label

    var body: some View {
        HStack(spacing: 6) {
            if let systemImage {
                Image(systemName: systemImage).imageScale(.small).foregroundStyle(on ? Theme.accentInk : Theme.muted)
            }
            label.lineLimit(1)
        }
        .font(Theme.small.weight(.medium))
        .foregroundStyle(on ? Theme.ink : Theme.muted)
        .padding(.horizontal, 10).frame(minHeight: 26)
        .background(on ? Theme.chosen : .clear, in: Capsule())
        .overlay(Capsule().strokeBorder(on ? Theme.accentInk.opacity(0.45) : Theme.border, lineWidth: 1))
        .contentShape(Capsule())
    }
}

extension PlanLevel {
    /// Green while there's plenty, amber when it runs low, red when it's nearly gone.
    var color: Color {
        switch self {
        case .plenty: Theme.ok
        case .low: Theme.warn
        case .out: Theme.bad
        }
    }
}

/// A provider's mark, so it's known at a glance: the same marks as the desktop app's and the web
/// client's (`ui/logos.rs`), in the brand's colour where it reads on both themes.
struct ProviderMark: View {
    let kind: String
    var size: CGFloat = 16

    private static let known: Set<String> = [
        "claude_code", "codex", "gemini", "opencode", "cursor", "grok", "cline", "hermes", "ollama", "open_ai", "custom",
    ]

    private var tint: Color {
        switch kind {
        case "claude_code": Color(red: 0.858, green: 0.479, blue: 0.345)
        case "gemini": Color(red: 0.571, green: 0.513, blue: 0.862)
        default: .primary
        }
    }

    var body: some View {
        Group {
            if Self.known.contains(kind) {
                Image("provider-\(kind)").resizable().scaledToFit()
            } else {
                Image(systemName: "sparkle").resizable().scaledToFit()
            }
        }
        .frame(width: size, height: size)
        .foregroundStyle(tint)
        .accessibilityHidden(true)
    }
}

/// A Marketplace app's mark, by its id in the catalog: the same marks as the desktop app's and the
/// web client's. Context7 is Upstash's and the reference servers carry the MCP mark; Git and Linear
/// keep their brand colour, Playwright its own colours, and the rest take the text colour.
struct AppMark: View {
    let mark: String
    var size: CGFloat = 20

    /// The mark for an app, or nil when it has none and keeps its letter.
    static func mark(for id: String) -> String? {
        switch id {
        case "github", "git", "linear", "sentry", "sqlite", "playwright": id
        case "context7": "upstash"
        case "filesystem", "fetch", "memory", "sequential-thinking", "time": "mcp"
        default: nil
        }
    }

    private var tint: Color {
        switch mark {
        case "git": Color(red: 0.941, green: 0.235, blue: 0.180)
        case "linear": Color(red: 0.369, green: 0.416, blue: 0.824)
        default: .primary
        }
    }

    var body: some View {
        // Playwright's masks are wide and short: a third larger, they stand as tall as the others.
        let side = mark == "playwright" ? size * 4 / 3 : size
        Image("app-\(mark)").resizable().scaledToFit()
            .frame(width: side, height: side)
            .foregroundStyle(tint)
            .accessibilityHidden(true)
    }
}

/// A provider's mark inside a ring that shows how much of its plan is left: the window that runs
/// out first. No ring at all for a provider that hasn't said.
struct PlanRing: View {
    let usage: ProviderUsage
    var size: CGFloat = 30

    var body: some View {
        let line = max(size * 0.09, 2)
        ZStack {
            Circle().stroke(Theme.track, lineWidth: line)
            if let window = usage.tightest {
                Circle().trim(from: 0, to: window.left / 100)
                    .stroke(window.level.color, style: StrokeStyle(lineWidth: line, lineCap: .round))
                    .rotationEffect(.degrees(-90))
            }
            ProviderMark(kind: usage.kind, size: size * 0.44)
        }
        .padding(line / 2)
        .frame(width: size, height: size)
        .accessibilityElement()
        .accessibilityLabel(providerName(usage.kind) + (usage.tightest.map { ", " + $0.leftText } ?? ""))
    }
}

/// How far along something is, as a bar: a plan's window, a budget.
struct Meter: View {
    /// 0 to 1.
    let fraction: Double
    var tint: Color = Theme.ok

    var body: some View {
        GeometryReader { box in
            ZStack(alignment: .leading) {
                Capsule().fill(Theme.track)
                Capsule().fill(tint).frame(width: max(box.size.width * min(max(fraction, 0), 1), fraction > 0 ? 6 : 0))
            }
        }
        .frame(height: 6)
        .accessibilityHidden(true)
    }
}

/// The accents Settings offers, as the desktop's (`Accent` in prefs.rs) and the web's.
enum Accent: String, CaseIterable, Identifiable {
    case grape, wine, vine, amber, sky, graphite

    var id: String { rawValue }

    /// Its name, translated.
    var label: String {
        switch self {
        case .grape: tr("Grape")
        case .wine: tr("Wine")
        case .vine: tr("Vine")
        case .amber: tr("Amber")
        case .sky: tr("Sky")
        case .graphite: tr("Graphite")
        }
    }

    var fill: Color {
        switch self {
        case .grape: Color(light: 0x7A31CA, dark: 0x7D40C8)
        case .wine: Color(light: 0xB30069, dark: 0xB8196F)
        case .vine: Color(light: 0x007835, dark: 0x007F38)
        case .amber: Color(light: 0x974C00, dark: 0x9F5000)
        case .sky: Color(light: 0x006A9D, dark: 0x0070A6)
        case .graphite: Color(light: 0x333333, dark: 0x585858)
        }
    }

    var ink: Color {
        switch self {
        case .grape: Color(light: 0x7A31CA, dark: 0xC09AFF)
        case .wine: Color(light: 0xB30069, dark: 0xFE82B6)
        case .vine: Color(light: 0x007835, dark: 0x58CD78)
        case .amber: Color(light: 0x974C00, dark: 0xFD923E)
        case .sky: Color(light: 0x006A9D, dark: 0x51BCFF)
        case .graphite: Color(light: 0x333333, dark: 0xE4E4E4)
        }
    }
}
