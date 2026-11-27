import Foundation

// After an `@`: the channel's agents and the files in their folders. After a `/` that starts
// the message: skills. As the web client's (`mentionAt`, `suggestions`, `acceptSuggestion` in
// `app.js`).

/// The sign the caret is after, and what's been typed since.
public struct MentionQuery: Equatable, Sendable {
    /// From the sign through what's typed.
    public var range: Range<String.Index>
    public var typed: String
    /// A `/` starting the message, rather than an `@`.
    public var isSkill: Bool
}

/// The mention being typed at `caret`, if one is.
public func mentionQuery(in text: String, caret: String.Index) -> MentionQuery? {
    guard caret <= text.endIndex else { return nil }
    let before = text[..<caret]
    if before.hasPrefix("/"), !before.contains(where: \.isWhitespace) {
        return MentionQuery(range: text.startIndex..<caret, typed: String(before.dropFirst()), isSkill: true)
    }
    guard let at = before.lastIndex(of: "@") else { return nil }
    let typed = before[before.index(after: at)...]
    guard !typed.contains(where: \.isWhitespace) else { return nil }
    if at > text.startIndex {
        let previous = text[text.index(before: at)]
        guard previous.isWhitespace || "([{".contains(previous) else { return nil }
    }
    return MentionQuery(range: at..<caret, typed: String(typed), isSkill: false)
}

/// Something to put in the message in the query's place.
public struct Suggestion: Equatable, Identifiable, Sendable {
    public enum Kind: Equatable, Sendable {
        case agent(AgentID)
        case everyone
        case file
        case skill
    }

    public var kind: Kind
    /// What goes in after the sign: a name, "all", a path.
    public var text: String
    public var detail: String

    public var sign: String { kind == .skill ? "/" : "@" }
    public var id: String { sign + text }
}

/// What to offer for `query` in `channel`: at most eight, agents first.
public func suggestions(
    for query: MentionQuery, in channel: ChannelState, snapshot: Snapshot, files: [String]
) -> [Suggestion] {
    let typed = query.typed.lowercased()
    if query.isSkill {
        return snapshot.skills.filter { $0.name.hasPrefix(typed) }.prefix(8).map {
            Suggestion(kind: .skill, text: $0.name, detail: $0.description.isEmpty ? tr("Skill") : $0.description)
        }
    }
    var out: [Suggestion] = []
    if channel.kind == .group {
        for id in channel.members {
            guard let name = snapshot.agent(id)?.name, name.lowercased().hasPrefix(typed) else { continue }
            out.append(Suggestion(kind: .agent(id), text: name, detail: tr("Agent")))
        }
        if channel.members.count > 1, "all".hasPrefix(typed) {
            out.append(Suggestion(kind: .everyone, text: "all", detail: tr("Everyone here")))
        }
    }
    if !typed.isEmpty {
        let ranked = files.compactMap { path in fileRank(path, typed).map { (path, $0) } }
            .sorted { ($0.1, $0.0.count) < ($1.1, $1.0.count) }
        out += ranked.prefix(8).map { Suggestion(kind: .file, text: $0.0, detail: tr("File")) }
    }
    return Array(out.prefix(8))
}

/// How well a path answers what's typed: its name starting with it is best. Nil: not at all.
func fileRank(_ path: String, _ typed: String) -> Int? {
    let lower = path.lowercased()
    let name = lower.split(separator: "/").last.map(String.init) ?? lower
    if name.hasPrefix(typed) { return 0 }
    if name.contains(typed) { return 1 }
    if lower.contains(typed) { return 2 }
    // Its letters, in order, anywhere in the path.
    var rest = typed[...]
    for character in lower where character == rest.first {
        rest = rest.dropFirst()
        if rest.isEmpty { return 3 }
    }
    return nil
}

/// `text` with `suggestion` in the query's place and a space after it, and where the caret goes.
public func accept(_ suggestion: Suggestion, for query: MentionQuery, in text: String) -> (text: String, caret: String.Index) {
    let rest = text[query.range.upperBound...].drop(while: \.isWhitespace)
    let head = text[..<query.range.lowerBound] + suggestion.sign + suggestion.text + " "
    let all = String(head + rest)
    return (all, all.index(all.startIndex, offsetBy: head.count))
}

/// The handles `text` mentions, in order, each once (compared ignoring case): `@`, at the start
/// or after a space or punctuation, then a letter and letters, digits, `-` or `_`. `@src/x.rs`
/// and `@notes.md` name files, not agents. As the core's `mentions` (`rtveli-model`).
public func mentions(in text: String) -> [String] {
    var found: [String] = []
    let chars = Array(text)
    let handleChar = { (c: Character) in c.isLetter || c.isNumber || c == "-" || c == "_" }
    var i = 0
    while i < chars.count {
        let starts = chars[i] == "@" && (i == 0 || !(chars[i - 1].isLetter || chars[i - 1].isNumber || chars[i - 1] == "_" || chars[i - 1] == "-"))
        guard starts, i + 1 < chars.count, chars[i + 1].isLetter else {
            i += 1
            continue
        }
        var end = i + 1
        while end < chars.count, handleChar(chars[end]) { end += 1 }
        let next = end < chars.count ? chars[end] : nil
        let isPath = next == "/" || (next == "." && end + 1 < chars.count && (chars[end + 1].isLetter || chars[end + 1].isNumber))
        if !isPath {
            var handle = String(chars[(i + 1)..<end])
            while handle.last == "-" || handle.last == "_" { handle.removeLast() }
            if !found.contains(where: { $0.lowercased() == handle.lowercased() }) { found.append(handle) }
        }
        i = end
    }
    return found
}

/// The one agent a message being written goes to, for a model picked for it alone, as the
/// desktop app (`chip_agent`) and the web client (`chipAgent`) work it out: the one it mentions,
/// the only one here, the one a reply answers, or the lead. Nil when it goes to several (or
/// `@all`), or to nobody.
public func chipAgent(
    in channel: ChannelState, text: String, replyingTo reply: WorkspaceStore.ReplyTarget?, snapshot: Snapshot
) -> AgentID? {
    let named = mentions(in: text).map { $0.lowercased() }
    if named.contains("all") { return nil }
    let mentioned = channel.members.filter { id in
        snapshot.agent(id).map { named.contains($0.name.lowercased()) } ?? false
    }
    if mentioned.count > 1 { return nil }
    if let one = mentioned.first { return one }
    if channel.members.count == 1 { return channel.members[0] }
    if let agent = reply?.agent, channel.members.contains(agent) { return agent }
    return channel.lead
}

/// The agents a message being written goes to, as the core routes it (and the web client's
/// `askedAgents`): those picked to ask at once, everyone for `@all`, those it mentions, or the
/// one `chipAgent` finds.
public func askedAgents(
    in channel: ChannelState, text: String, replyingTo reply: WorkspaceStore.ReplyTarget?, several: [AgentID]?, snapshot: Snapshot
) -> [AgentID] {
    if let several { return several }
    let named = mentions(in: text).map { $0.lowercased() }
    if named.contains("all") { return channel.members }
    let mentioned = channel.members.filter { id in snapshot.agent(id).map { named.contains($0.name.lowercased()) } ?? false }
    if !mentioned.isEmpty { return mentioned }
    return chipAgent(in: channel, text: text, replyingTo: reply, snapshot: snapshot).map { [$0] } ?? []
}

extension AgentState {
    /// Only owners may ask it something; members read its chats.
    public var ownersOnly: Bool { spec?.askedBy == "owners" }
}

extension Snapshot {
    /// For a member: the agent only owners may ask that what's being written in `channel` would
    /// reach (a direct chat's own, whatever's typed), or nil. The core refuses such a message
    /// ("Only owners may ask Rusa."), so the box says so before it's sent.
    public func ownersOnly(in channel: ChannelState, draft: WorkspaceStore.Draft) -> AgentState? {
        guard !isOwner else { return nil }
        let asked =
            channel.kind == .direct
            ? Array(channel.members.prefix(1))
            : askedAgents(in: channel, text: draft.text, replyingTo: draft.replyingTo, several: draft.several, snapshot: self)
        return asked.lazy.compactMap { self.agent($0) }.first { $0.ownersOnly }
    }
}

/// What the box says when it can't ask `agent`.
public func ownersOnlyLine(_ agent: AgentState) -> String {
    trf("Only owners may ask {name}.", ["name": agent.name])
}

extension Snapshot {
    /// For a member: whether `agent` is one only owners may ask. Its plans, questions,
    /// permissions and branch are the owners' to answer too, and its waiting work theirs to run.
    public func ownersOnly(_ agent: AgentID?) -> Bool {
        guard let agent, !isOwner else { return false }
        return self.agent(agent)?.ownersOnly == true
    }

    /// For a member: the agent only owners may ask among a workflow's steps, which running it would ask.
    public func ownersOnly(in workflow: WorkflowState) -> AgentState? {
        workflow.stepAgents.values.sorted().first { self.ownersOnly($0) }.flatMap { self.agent($0) }
    }
}

/// Where a card's answers would be, for a member and an agent only owners may ask.
public func ownersAnswerLine(_ name: String) -> String {
    trf("Only owners may answer {name}.", ["name": name])
}

extension Snapshot {
    /// For a member: the agent only owners may ask that a thread's box would reach (a thread is
    /// with its one agent, whatever's typed), or nil.
    public func ownersOnly(in target: WorkspaceStore.ThreadTarget) -> AgentState? {
        let agent: AgentID? =
            switch target {
            case .thread(let id): thread(id)?.agent
            case .new(_, _, let agent): agent
            }
        return ownersOnly(agent) ? agent.flatMap { self.agent($0) } : nil
    }
}
