import Foundation

// Threads as the chat shows them: a line under the message each started from (drawn from the
// state, as the desktop's `ui/message.rs` and the web client draw them, not a block of the
// history), and threads' reports back to the main chat. Words as the other clients say them.

extension Snapshot {
    /// A chat's threads, oldest first; archived ones too when `archived`.
    public func threads(in channel: ChannelID, archived: Bool = false) -> [ThreadInfo] {
        threads.filter { $0.channel == channel && (archived || !$0.archived) }
    }

    /// The threads that started from any of `messages`, oldest first, archived ones left out.
    public func threads(under messages: [MessageID], in channel: ChannelID) -> [ThreadInfo] {
        let from = Set(messages)
        return threads(in: channel).filter { from.contains($0.parent) }
    }

    /// The thread that started from `message`, with `agent` when it's given: what Open thread opens.
    public func thread(from message: MessageID, agent: AgentID?) -> ThreadInfo? {
        threads.first { $0.parent == message && !$0.archived && (agent == nil || $0.agent == agent) }
    }

    /// Where a thread stands, as its line under the message says it: "3 replies · Rusa is working".
    public func threadLine(_ thread: ThreadInfo) -> String {
        let name = agentName(thread.agent)
        // Whole sentences, keyed as the desktop's (`ui/thread.rs`), so they translate as one.
        switch thread.state {
        case .working:
            return trn(thread.replies, "{n} reply · {name} is working", "{n} replies · {name} is working", ["name": name])
        case .waiting:
            let limit = agent(thread.agent)?.threadLimit ?? 1
            return trn(limit, "Waiting its turn · {name} works on {n} thread at once", "Waiting its turn · {name} works on {n} threads at once", ["name": name])
        case .asking:
            return trf("{name} asks you something", ["name": name])
        case .stopped:
            return trn(thread.replies, "Stopped · {n} reply", "Stopped · {n} replies")
        case .failed:
            return trf("{name} ran into a problem", ["name": name])
        default:
            let done = trn(thread.replies, "Done · {n} reply", "Done · {n} replies")
            return thread.unread > 0 ? done + " · " + trn(thread.unread, "{n} new", "{n} new") : done
        }
    }

    /// "Rusa · in #harvest", with the thread's branch when it has one of its own.
    public func threadPlace(_ thread: ThreadInfo) -> String {
        let name = agentName(thread.agent)
        let room = channel(thread.channel)
        let line = room?.kind == .direct ? trf("with {name}", ["name": name])
            : trf("{name} · in #{channel}", ["name": name, "channel": room?.name ?? ""])
        return thread.branch.map { line + " · " + $0 } ?? line
    }
}

/// A thread's report back to the main chat, as one line: "Rusa finished “Fix CSV export”:
/// Export now quotes fields with commas."
public func reportLine(_ message: Message) -> String {
    guard case .threadReport(_, let title, let summary, let outcome) = message.body else { return message.body.text ?? "" }
    let name: String =
        switch message.author {
        case .agent(_, let name), .person(_, let name): name
        default: "Rtveli"
        }
    let args = ["name": name, "title": title, "summary": summary]
    switch outcome {
    case "stopped": return trf("{name} stopped “{title}”.", args)
    case "failed": return trf("{name} ran into a problem in “{title}”.", args)
    default:
        return summary.isEmpty ? trf("{name} finished “{title}”.", args) : trf("{name} finished “{title}”: {summary}", args)
    }
}

extension ThreadInfo {
    /// `channel` as the thread's history and strip see it: the thread's sessions, permission
    /// questions and streamed messages in place of the main chat's.
    public func inside(_ channel: ChannelState) -> ChannelState {
        var inside = channel
        inside.sessions = sessions
        inside.permissions = permissions
        inside.streaming = streaming
        inside.asking = state == .asking
        return inside
    }
}
