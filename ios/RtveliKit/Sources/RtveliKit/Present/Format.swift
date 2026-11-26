import Foundation

// Small things said the same way everywhere: counts, money, sizes, times, who a line is from
// and where a message goes. As the web client says them (`app.js`).

/// "940", "12.4k", "3M".
public func countLabel(_ n: UInt64) -> String {
    func short(_ size: Double, _ unit: String) -> String {
        var text = String(format: "%.1f", Double(n) / size)
        if text.hasSuffix(".0") { text.removeLast(2) }
        return text + unit
    }
    return n < 1000 ? String(n) : n < 1_000_000 ? short(1e3, "k") : short(1e6, "M")
}

/// Millionths of a dollar as money: "$0.031", "$1.20".
public func dollars(_ micros: UInt64) -> String {
    if micros == 0 { return "$0" }
    if micros < 1000 { return "<$0.001" }
    return String(format: micros < 1_000_000 ? "$%.3f" : "$%.2f", Double(micros) / 1e6)
}

/// "12.4k tokens · $0.031"
public func spendLabel(_ spend: Spend) -> String {
    let total = spend.tokens.total
    let tokens = trn(Int(clamping: total), "{n} token", "{n} tokens", ["n": countLabel(total)])
    return spend.costMicros.map { "\(tokens) · \(dollars($0))" } ?? tokens
}

/// "240 KB", "3.1 MB"
public func sizeLabel(_ bytes: Int64) -> String {
    if bytes < 1024 { return trf("{n} B", ["n": String(bytes)]) }
    if bytes < 1024 * 1024 { return trf("{n} KB", ["n": String((bytes + 1023) / 1024)]) }
    return trf("{n} MB", ["n": String(format: "%.1f", Double(bytes) / 1_048_576)])
}

/// Times, in the phone's time zone and the language in use.
public enum Clock {
    static var locale: Locale { I18n.languageID == "en" ? .current : Locale(identifier: I18n.languageID) }

    /// "09:41"
    public static func time(_ at: Timestamp) -> String {
        Date(timestamp: at).formatted(Date.FormatStyle(date: .omitted, time: .shortened).locale(locale))
    }

    /// "Today", "Yesterday", or "Mon 9 Nov".
    public static func day(_ at: Timestamp, now: Date = .now, calendar: Calendar = .current) -> String {
        let date = Date(timestamp: at)
        if calendar.isDate(date, inSameDayAs: now) { return tr("Today") }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: yesterday) {
            return tr("Yesterday")
        }
        return date.formatted(Date.FormatStyle().weekday(.abbreviated).day().month(.abbreviated).locale(locale))
    }

    /// For a list: the time today, the day before that.
    public static func short(_ at: Timestamp, now: Date = .now, calendar: Calendar = .current) -> String {
        calendar.isDate(Date(timestamp: at), inSameDayAs: now) ? time(at) : day(at, now: now, calendar: calendar)
    }

    /// When something is to happen: "09:12" today, "Thu 09:12" another day, in 24 hours, as the
    /// desktop and the web client say it.
    public static func upcoming(_ at: Timestamp, now: Date = .now, calendar: Calendar = .current) -> String {
        let date = Date(timestamp: at)
        let parts = calendar.dateComponents([.hour, .minute, .weekday], from: date)
        let time = String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
        if calendar.isDate(date, inSameDayAs: now) { return time }
        let weekdays = [tr("Sun"), tr("Mon"), tr("Tue"), tr("Wed"), tr("Thu"), tr("Fri"), tr("Sat")]
        let weekday = weekdays[((parts.weekday ?? 1) - 1 + 7) % 7]
        return trf("{weekday} {time}", ["weekday": weekday, "time": time])
    }

    /// The whole of it, for a long press.
    public static func full(_ at: Timestamp) -> String {
        Date(timestamp: at).formatted(Date.FormatStyle(date: .abbreviated, time: .shortened).locale(locale))
    }
}

extension Snapshot {
    public func agentName(_ id: AgentID) -> String {
        agent(id)?.name ?? tr("An agent")
    }

    /// Who wrote what `Author.user` did, in a word or two: the computer this phone is paired
    /// with, where its own person types; on a server, someone at it, who has no name there.
    public var userName: String {
        desktop ? tr("The computer") : tr("Someone")
    }

    /// The same, as the name over a turn in a chat.
    public var userTitle: String {
        desktop ? tr("The computer") : tr("Someone at the server")
    }

    /// A channel's latest entry as a list's line: "Rusa: Fixed it."
    public func previewLine(_ preview: Preview?) -> String {
        guard let preview else { return "" }
        let who: String? =
            switch preview.author {
            case .agent(_, let name): name
            case .person(let id, let name): id == me?.id ? tr("You") : name
            case .user: userName
            case .system, .unknown: nil
            }
        return who.map { "\($0): \(preview.text)" } ?? preview.text
    }

    /// Where what's being written in `channel` goes, as the core routes it.
    public func routeText(_ channel: ChannelState, replyingTo reply: WorkspaceStore.ReplyTarget?) -> String {
        if channel.kind == .group, let reply, let agent = reply.agent, channel.members.contains(agent) {
            return trf("Goes to {name}, whose message it answers. Type @ to reach someone else.", ["name": reply.author])
        }
        if channel.kind == .direct { return trf("Goes to {name}.", ["name": channel.name]) }
        if channel.members.isEmpty { return tr("Nobody's here to answer yet.") }
        if let lead = channel.lead {
            return trf("Goes to {name}, who leads. Type @ to reach someone else.", ["name": agentName(lead)])
        }
        if channel.members.count == 1 {
            return trf("Goes to {name}. Type @ to reach someone else.", ["name": agentName(channel.members[0])])
        }
        return tr("Type @ to ask an agent (@all for everyone) or to name a file.")
    }
}

/// Who wrote something, as a reply names them.
public func authorName(_ author: Author) -> String {
    switch author {
    case .agent(_, let name), .person(_, let name): name
    case .system: "Rtveli"
    case .user, .unknown: tr("You")
    }
}

/// How an agent is, in a word, as the other clients say it.
public func statusWord(_ status: Status) -> String {
    switch status {
    case .idle: tr("idle")
    case .starting: tr("starting")
    case .ready: tr("ready")
    case .working: tr("working")
    case .stopped: tr("stopped")
    default: status.rawValue.lowercased()
    }
}

/// What an agent is on in a chat while it works: the step it's running, from the latest
/// messages, as the desktop's details say it. Nil when no step of its runs.
public func doingNow(_ agent: AgentID, in messages: [Message]) -> String? {
    messages.suffix(80).reversed().lazy.compactMap { message -> String? in
        guard message.author.agentID == agent, let call = message.body.toolCall,
            call.status == .inProgress || call.status == .pending
        else { return nil }
        return toolTitle(call)
    }.first
}

/// A chat's file name when it's exported: its name, with what a file name can't hold taken out.
public func exportName(_ chat: String) -> String {
    let kept = chat.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-")
        .trimmingCharacters(in: .whitespacesAndNewlines.union(CharacterSet(charactersIn: ".")))
    return (kept.isEmpty ? "chat" : kept) + ".md"
}

/// A tool call's status, in words.
public func statusWord(_ status: ToolStatus) -> String {
    switch status {
    case .pending: tr("pending")
    case .inProgress: tr("running")
    case .completed: tr("done")
    case .failed: tr("failed")
    default: status.rawValue
    }
}

extension Schedule {
    private static let week = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"]
    private static let every = [
        "monday": mark("Mondays at {time}"), "tuesday": mark("Tuesdays at {time}"), "wednesday": mark("Wednesdays at {time}"),
        "thursday": mark("Thursdays at {time}"), "friday": mark("Fridays at {time}"), "saturday": mark("Saturdays at {time}"),
        "sunday": mark("Sundays at {time}"),
    ]
    private static let short = [
        "monday": mark("Mon"), "tuesday": mark("Tue"), "wednesday": mark("Wed"), "thursday": mark("Thu"), "friday": mark("Fri"),
        "saturday": mark("Sat"), "sunday": mark("Sun"),
    ]

    /// "Mondays at 09:00", "Weekdays at 09:00", "Every day at 09:00", "Mon, Wed, Fri at 08:15", in
    /// the language in use: what the desktop and the web client (`describe()`) say, by the same keys.
    public var words: String { words(tr) }

    /// The words, each string through `say`: the language in use, or a test's own.
    func words(_ say: (String) -> String) -> String {
        let time = String(format: "%02d:%02d", hour, minute)
        let picked = Self.week.filter(days.contains)
        func at(_ text: String) -> String { fill(say(text), ["time": time]) }
        if picked.isEmpty || picked.count == Self.week.count { return at(mark("Every day at {time}")) }
        if picked.count == 1, let one = Self.every[picked[0]] { return at(one) }
        if picked == Array(Self.week.prefix(5)) { return at(mark("Weekdays at {time}")) }
        let named = picked.compactMap { Self.short[$0] }.map { say($0) }.joined(separator: ", ")
        return fill(say(mark("{days} at {time}")), ["days": named, "time": time])
    }
}

extension Trigger {
    /// What starts the workflow, as the Start card says it on the desktop and the web client
    /// (`start_words`, `startWords()`), by the same keys: "Mondays at 09:00", "New issues labelled
    /// bug in st3k0/rtveli", "When its webhook is called".
    public var words: String { words(tr) }

    /// The words, each string through `say`: the language in use, or a test's own.
    func words(_ say: (String) -> String) -> String {
        switch self {
        case .schedule(let schedule):
            return schedule.words(say)
        case .github(let repo, let event, let label):
            let pulls = event == "pull_request_opened"
            if let label, !label.isEmpty {
                let text = pulls ? mark("New pull requests labelled {label} in {repo}") : mark("New issues labelled {label} in {repo}")
                return fill(say(text), ["label": label, "repo": repo])
            }
            return fill(say(pulls ? mark("New pull requests in {repo}") : mark("New issues in {repo}")), ["repo": repo])
        case .webhook:
            return say(mark("When its webhook is called"))
        case .other:
            return say(mark("Starts in a way this version doesn't know"))
        }
    }

    /// What Start says for a workflow that only Run now starts.
    public static let byHand = mark("When you press Run now")
}

extension WorkflowState {
    /// What starts it, in words: its trigger's, or "When you press Run now".
    public var startWords: String { trigger?.words ?? tr(Trigger.byHand) }

    /// Its GitHub trigger's problem, short, as the desktop's sidebar shows it: "GitHub isn't signed
    /// in", "Can't find st3k0/rtveli". Nil when there's none, or it's paused.
    public var problemWords: String? { problemWords(tr) }

    func problemWords(_ say: (String) -> String) -> String? {
        guard enabled, case .github(let repo, _, _) = trigger, let problem = github?.problem else { return nil }
        switch problem.type {
        case "gh_missing", "signed_out": return say(mark("GitHub isn't signed in"))
        case "repo_not_found": return fill(say(mark("Can't find {repo}")), ["repo": repo])
        default: return nil
        }
    }
}

extension Run {
    /// What started it, first in its steps on the desktop and the web client: "Started by GitHub:
    /// #42 Fix the booking time", "Started by a webhook", "Started by hand", "Started at step 3 by
    /// hand", "Started on schedule". Nil from servers that don't say.
    public var startedWords: String? { startedWords(tr) }

    func startedWords(_ say: (String) -> String) -> String? {
        let summary = event?.summary ?? ""
        switch trigger {
        case "github":
            return summary.isEmpty ? say(mark("Started by GitHub")) : fill(say(mark("Started by GitHub: {summary}")), ["summary": summary])
        case "webhook":
            return summary.isEmpty ? say(mark("Started by a webhook")) : fill(say(mark("Started by a webhook: {summary}")), ["summary": summary])
        case "schedule": return say(mark("Started on schedule"))
        case "manual":
            // Started at a later step: its number then is the first on the path.
            guard fromStep != nil, let number = path?.first?.number else { return say(mark("Started by hand")) }
            return fill(say(mark("Started at step {number} by hand")), ["number": String(number)])
        case nil: return nil
        default: return say(mark("Started some other way"))
        }
    }

    /// The issue or pull request that started it, to open; nil for any other start, or an address
    /// that isn't a web page.
    public var startedLink: URL? {
        guard trigger == "github", let text = event?.fields["url"], text.hasPrefix("https://") else { return nil }
        return URL(string: text)
    }
}
