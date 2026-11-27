import Foundation

// The history, grouped as the desktop app (`ui::message::blocks`) and the web client (`blocks()`
// in `app.js`) group it: day lines, your own messages, each author's turn with its tool calls
// folded into steps, events, and threads' reports in a row folded into one. Change all three together.

/// One piece of a chat's history.
public enum Block: Equatable, Identifiable, Sendable {
    /// A line that says the day: the time of the first message on it.
    case day(Timestamp)
    /// What the reader wrote.
    case mine(Message)
    /// A handoff, a workflow's step or approval, or anything Rtveli itself said.
    case event(Message)
    /// What one author said and did in a row.
    case turn(Turn)
    /// Threads' reports back to the main chat, in a row whoever wrote them: one when a thread
    /// finished, several when a batch did. Never empty.
    case reports([Message])

    public var id: String {
        switch self {
        case .day(let at): "day-\(at)"
        case .mine(let message), .event(let message): "message-\(message.id)"
        case .turn(let turn): "turn-\(turn.id)"
        case .reports(let reports): "reports-\(reports.first?.id ?? 0)"
        }
    }

    /// The messages it shows.
    public var messageIDs: [MessageID] {
        switch self {
        case .day: []
        case .mine(let message), .event(let message): [message.id]
        case .turn(let turn): turn.messages.map(\.id)
        case .reports(let reports): reports.map(\.id)
        }
    }
}

/// An author's turn: what they said, with runs of tool calls between.
public struct Turn: Equatable, Sendable {
    public var author: Author
    public var at: Timestamp
    public var items: [Item]

    public enum Item: Equatable, Identifiable, Sendable {
        case message(Message)
        /// Tool calls in a row.
        case steps([Message])

        public var id: MessageID {
            switch self {
            case .message(let message): message.id
            case .steps(let steps): steps.first?.id ?? 0
            }
        }
    }

    /// Its first message, which names it.
    public var id: MessageID { items.first?.id ?? 0 }

    public var messages: [Message] {
        items.flatMap { item -> [Message] in
            switch item {
            case .message(let message): [message]
            case .steps(let steps): steps
            }
        }
    }

    /// What the turn spent, once it ended.
    public var spent: Spend? {
        messages.compactMap(\.spent).reduce(nil) { sum, spend in
            guard var sum else { return spend }
            sum.add(spend)
            return sum
        }
    }

    /// The model that answered, when the turn was given one of its own.
    public var model: String? {
        messages.compactMap(\.model).last
    }

    /// The words of the turn, for copying: its replies, a blank line between.
    public var words: String {
        items.compactMap { item -> String? in
            guard case .message(let message) = item, case .agent(let text) = message.body,
                !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            else { return nil }
            return text
        }.joined(separator: "\n\n")
    }
}

/// How long an author may pause before what they say next starts a new turn.
let turnGap: Timestamp = 10 * 60 * 1000

/// Group `messages` (oldest first) for `me`, the reader, with days as `calendar` counts them.
public func blocks(_ messages: [Message], me: PersonID?, calendar: Calendar = .current) -> [Block] {
    var out: [Block] = []
    var day: Timestamp?
    var lastAt: Timestamp = 0
    for message in messages {
        if day.map({ !calendar.isDate(Date(timestamp: $0), inSameDayAs: Date(timestamp: message.at)) }) ?? true {
            day = message.at
            out.append(.day(message.at))
        }
        if case .threadReport = message.body {
            if case .reports(let reports) = out.last {
                out[out.count - 1] = .reports(reports + [message])
            } else {
                out.append(.reports([message]))
            }
        } else if ["handoff", "workflow_step", "approval"].contains(message.body.type) || message.author == .system {
            out.append(.event(message))
        } else if isMine(message, me: me) {
            out.append(.mine(message))
        } else {
            var turn: Turn
            if case .turn(let last) = out.last, last.author.key == message.author.key, message.at - lastAt < turnGap {
                turn = last
                out.removeLast()
            } else {
                turn = Turn(author: message.author, at: message.at, items: [])
            }
            if case .tool = message.body {
                if case .steps(let steps) = turn.items.last {
                    turn.items[turn.items.count - 1] = .steps(steps + [message])
                } else {
                    turn.items.append(.steps([message]))
                }
            } else {
                turn.items.append(.message(message))
            }
            out.append(.turn(turn))
        }
        lastAt = message.at
    }
    return out
}

/// Whether the reader wrote it.
public func isMine(_ message: Message, me: PersonID?) -> Bool {
    if case .person(let id, _) = message.author { id == me } else { false }
}

/// A run of steps as one line: how many, the last one's name, and how they stand.
public struct StepsSummary: Equatable, Sendable {
    public var count: Int
    public var last: String
    public var running: Bool
    public var failed: Int

    public init(_ steps: [Message]) {
        let calls = steps.compactMap(\.body.toolCall)
        count = calls.count
        last = calls.last.map(toolTitle) ?? ""
        running = calls.contains(where: \.isRunning)
        failed = calls.filter { $0.status == .failed }.count
    }
}

/// A tool call's name as shown: an MCP tool reads "tool · server".
public func toolTitle(_ call: ToolCall) -> String {
    let title = call.title
    if title.hasPrefix("mcp__") {
        let rest = title.dropFirst("mcp__".count)
        if let split = rest.range(of: "__"), split.lowerBound > rest.startIndex, split.upperBound < rest.endIndex {
            return "\(rest[split.upperBound...]) · \(rest[..<split.lowerBound])"
        }
    }
    return title.isEmpty ? call.kind : title
}
