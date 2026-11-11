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
