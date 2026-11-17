import RtveliKit
import SwiftUI

/// The colours the app is drawn in, beyond the system's own: the web client's, so the two feel
/// like one thing.
enum Theme {
    static let ok = Color(red: 0.012, green: 0.631, blue: 0.290)
    static let info = Color(red: 0.067, green: 0.467, blue: 0.906)
    static let warn = Color(red: 0.851, green: 0.545, blue: 0.035)
    static let bad = Color(red: 0.918, green: 0.122, blue: 0.184)
    /// Someone else's bubble, a card, a code block.
    static let tone = Color(uiColor: .secondarySystemBackground)
    static let border = Color(uiColor: .separator)
    /// The widest a chat's column gets, on an iPad.
    static let column: CGFloat = 760

    // The type scale every client shares, as Dynamic Type styles so the phone's own text size
    // still scales it. Text goes through these roles, never a size of its own.

    /// What people read: messages, rows, inputs.
    static let text = Font.subheadline
    /// Names and row titles.
    static let strong = Font.subheadline.weight(.semibold)
    /// Captions, times, counts, badges, statuses, previews, card headers.
    static let small = Font.caption
    static let smallStrong = Font.caption.weight(.semibold)
    /// A screen's or a chat's title, and a heading in Markdown.
    static let title = Font.headline
    /// Code, diffs, what a tool was given and printed, branches.
    static let mono = Font.footnote.monospaced()
    /// The app's name where it introduces itself: signing in, the drawer. The one size above
    /// `title`.
    static let display = Font.title2.bold()
}

extension Color {
    init(_ rgb: RGB) {
        self.init(.sRGB, red: rgb.red, green: rgb.green, blue: rgb.blue)
    }
}

/// An agent's avatar: its shape in its colour, with two eyes. Drawn from the same parts as the
/// desktop app's and the web client's (`Avatar` in RtveliKit).
struct AgentFace: View {
    let look: Look
    var size: CGFloat = 32
    /// A dot in its corner while it works.
    var busy = false

    var body: some View {
        Canvas { context, canvas in
            let scale = canvas.width / Avatar.box
            let color = Color(Avatar.color(swatch: look.color))
            for part in Avatar.parts(shape: look.shape) {
                let (path, stroke) = Self.path(part)
                let scaled = path.applying(CGAffineTransform(scaleX: scale, y: scale))
                context.fill(scaled, with: .color(color))
                if stroke > 0 {
                    context.stroke(scaled, with: .color(color), style: StrokeStyle(lineWidth: stroke * scale, lineJoin: .round))
                }
            }
            let side = canvas.width
            let (width, height, gap) = (max(side * 0.085, 1.5), max(side * 0.2, 3), side * 0.14)
            let top = side * Avatar.eyeLine(shape: look.shape) - height / 2
            let left = side / 2 - gap / 2 - width
            let eyes = Avatar.darkEyes(swatch: look.color) ? Color(Avatar.darkEye) : .white
            for x in [left, left + width + gap] {
                let eye = Path(roundedRect: CGRect(x: x, y: top, width: width, height: height), cornerRadius: width / 2)
                context.fill(eye, with: .color(eyes))
            }
        }
        .frame(width: size, height: size)
        .overlay(alignment: .bottomTrailing) {
            if busy {
                Circle().fill(Theme.info)
                    .frame(width: size * 0.3, height: size * 0.3)
                    .overlay(Circle().stroke(Color(uiColor: .systemBackground), lineWidth: 1.5))
            }
        }
        .accessibilityHidden(true)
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
func agentFace(_ agent: AgentID, in snapshot: Snapshot?, size: CGFloat = 32, busy: Bool = false) -> AgentFace {
    AgentFace(look: snapshot?.agent(agent)?.face ?? Avatar.look(forID: agent), size: size, busy: busy)
}

/// A count of news, as a pill: "3", or "99+".
struct CountPill: View {
    let count: Int

    var body: some View {
        Text(count > 99 ? "99+" : String(count))
            .font(Theme.smallStrong).monospacedDigit()
            .foregroundStyle(.white)
            .padding(.horizontal, 6).padding(.vertical, 2)
            .background(Color.accentColor, in: Capsule())
    }
}

/// A card: something that asks, or shows a change.
struct Card<Content: View>: View {
    var waiting = false
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 8) { content }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Theme.tone, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(waiting ? Color.accentColor : Theme.border, lineWidth: waiting ? 1.5 : 0.5))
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

/// A provider's mark inside a ring that shows how much of its plan is left: the window that runs
/// out first. No ring at all for a provider that hasn't said.
struct PlanRing: View {
    let usage: ProviderUsage
    var size: CGFloat = 30

    var body: some View {
        let line = max(size * 0.09, 2)
        ZStack {
            Circle().stroke(Color.primary.opacity(0.14), lineWidth: line)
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
                Capsule().fill(Color.primary.opacity(0.14))
                Capsule().fill(tint).frame(width: max(box.size.width * min(max(fraction, 0), 1), fraction > 0 ? 6 : 0))
            }
        }
        .frame(height: 6)
        .accessibilityHidden(true)
    }
}
