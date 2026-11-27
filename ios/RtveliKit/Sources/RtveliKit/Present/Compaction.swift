import Foundation

// Compacting an agent's context, in the desktop's words (`ui/details.rs`, `app/compaction.rs`,
// `ui/time.rs`), as the web client says them too: when it was last compacted and how, when it
// compacts by itself, and why it can't be compacted now.

/// How long ago, as the desktop's `ago()`: "just now", "3 min ago", "2 h ago", then the day.
public func ago(_ at: Timestamp, now: Date = .now, calendar: Calendar = .current) -> String {
    let minutes = max(0, Int((now.timeIntervalSince1970 * 1000 - Double(at)) / 60_000))
    if minutes < 1 { return tr("just now") }
    if minutes < 60 { return trf("{n} min ago", ["n": String(minutes)]) }
    if minutes < 1440 { return trf("{n} h ago", ["n": String(minutes / 60)]) }
    return Clock.day(at, now: now, calendar: calendar)
}

/// A count of tokens as the core and the desktop write it: 950, 24k, 1.2M.
public func tokenCount(_ n: Int) -> String {
    if n >= 1_000_000 {
        let tenths = (n + 50_000) / 100_000
        return tenths % 10 == 0 ? "\(tenths / 10)M" : "\(tenths / 10).\(tenths % 10)M"
    }
    return n >= 1000 ? "\((n + 500) / 1000)k" : String(n)
}

/// A session's last compaction: "Compacted 3 min ago: 182k → 24k". `provider` names what the
/// agent runs on, for a compaction its provider did by itself.
public func compactedWords(_ compaction: Compaction, provider: String, now: Date = .now, calendar: Calendar = .current) -> String {
    var args = ["when": ago(compaction.at, now: now, calendar: calendar), "provider": provider]
    var counted = false
    if let before = compaction.before, let after = compaction.after {
        args["before"] = tokenCount(before)
        args["after"] = tokenCount(after)
        counted = true
    }
    switch compaction.how {
    case .notes:
        return trf(counted ? "Started afresh with notes {when}: {before} → {after}" : "Started afresh with notes {when}", args)
    case .provider:
        return trf(
            counted ? "Compacted by {provider} by itself {when}: {before} → {after}" : "Compacted by {provider} by itself {when}", args)
    case .native, .summary:
        return trf(counted ? "Compacted {when}: {before} → {after}" : "Compacted {when}", args)
    }
}

/// When it compacts by itself: "Compacts by itself at 80% full", or never.
public func compactAtWords(_ compactAt: Int?) -> String {
    guard let compactAt else { return tr("Never compacts by itself") }
    return trf("Compacts by itself at {n}% full", ["n": String(compactAt)])
}

/// Why an agent's context can't be compacted in this session now, or nil when it can: in full
/// for a button's hint, or `briefly` under a menu item. The core checks again.
public func compactHeld(name: String, session: SessionState?, briefly: Bool = false) -> String? {
    let status = session?.status ?? .idle
    if session?.compacting == true {
        return briefly ? tr("Already compacting") : trf("{name} is already compacting its context.", ["name": name])
    }
    if status.isBusy {
        return briefly ? tr("Once its turn is over") : trf("{name} is working. It can compact once its turn is over.", ["name": name])
    }
    if status == .idle || status == .stopped {
        return briefly ? tr("Nothing to compact yet") : trf("{name} has no conversation to compact here yet.", ["name": name])
    }
    return nil
}
