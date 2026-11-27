import Foundation

// Providers' accounts as Settings shows them, in the words the desktop and the web client use:
// each provider's own sign-in first, then the accounts added to it, each with where it stands.

extension Snapshot {
    /// The providers that take accounts, in the order the other clients list them.
    public static let accountKinds = ["claude_code", "codex", "gemini", "custom"]

    /// The providers whose accounts show: those that take accounts and that an agent uses (or
    /// falls back to), or that have some already.
    public var shownAccountKinds: [String] {
        Self.accountKinds.filter { kind in
            ownSignIns.contains { $0.kind == kind }
                && (accounts.contains { $0.account.kind == kind }
                    || agents.contains { $0.providerKind == kind || $0.spec?.fallback?["kind"]?.string == kind })
        }
    }

    /// One provider's added accounts, in the order they're used.
    public func accounts(of kind: String) -> [AccountState] { accounts.filter { $0.account.kind == kind } }

    public func ownSignIn(_ kind: String) -> OwnSignIn? { ownSignIns.first { $0.kind == kind } }

    /// The account new sessions on `kind` use now; nil: its own sign-in.
    public func accountInUse(_ kind: String) -> AccountID? {
        accounts.first { $0.account.kind == kind && $0.inUse }?.account.id
    }

    /// One account's plan (nil: the own sign-in's), once a session on it has said.
    public func plan(_ kind: String, account: AccountID?) -> ProviderUsage? {
        planUsage.first { $0.kind == kind && $0.account == account }
    }

    /// Each provider's plan on the account its new sessions use now: one per provider, for the
    /// pill and the plan limits. An older server sends one per provider, without accounts.
    public var planInUse: [ProviderUsage] {
        var seen = Set<String>()
        return planUsage.filter { usage in
            guard !seen.contains(usage.kind) else { return false }
            if !ownSignIns.isEmpty, usage.account != accountInUse(usage.kind) { return false }
            seen.insert(usage.kind)
            return true
        }
    }

    /// The name of the provider's own sign-in: the server's, or that of the computer sharing its
    /// workspace.
    public var ownSignInName: String { desktop ? tr("This computer's sign-in") : tr("The server's sign-in") }
}

public enum Accounts {
    /// Where an account stands: at its limit (which wins: when all are, the one in use still is),
    /// in use, or neither.
    public enum Standing: Equatable, Sendable {
        case limited(until: Timestamp)
        case inUse
        case idle
    }

    public static func standing(limitedUntil: Timestamp?, inUse: Bool) -> Standing {
        if let until = limitedUntil { return .limited(until: until) }
        return inUse ? .inUse : .idle
    }

    /// "In use", "Limit reached · back at 15:00"; nil when neither.
    public static func words(_ standing: Standing, now: Date = .now) -> String? {
        switch standing {
        case .limited(let until): trf("Limit reached · back at {time}", ["time": Clock.upcoming(until, now: now)])
        case .inUse: tr("In use")
        case .idle: nil
        }
    }

    /// How an account signs in, and whether that needs the owner's eye (its token can't be read
    /// where agents run). Members don't see folders' paths or secrets' names.
    public static func signIn(_ account: Account, in snapshot: Snapshot) -> (words: String, warn: Bool) {
        switch account.signIn {
        case .folder(let path):
            return (path.isEmpty ? tr("Own folder") : trf("Own folder · {path}", ["path": path]), false)
        case .secret(let id, let variable):
            guard snapshot.isOwner else { return (tr("A token from Secrets"), false) }
            guard let secret = snapshot.secrets.first(where: { $0.id == id }), !secret.unreadable else {
                return (tr("Its token can't be read here. Set it again in Secrets."), true)
            }
            if let variable {
                return (trf("Token from Secrets: {name}, as {variable}", ["name": secret.name, "variable": variable]), false)
            }
            return (trf("Token from Secrets: {name}", ["name": secret.name]), false)
        case .other:
            return ("", false)
        }
    }

    /// The own sign-in's line under its name.
    public static func ownSignInLine(_ kind: String) -> String {
        kind == "custom" ? tr("The environment its agents already get.") : tr("Whatever you signed in with in a terminal.")
    }

    /// The plan's windows in a line: "5-hour 58% left · Weekly 84% left".
    public static func planLine(_ usage: ProviderUsage?) -> String? {
        guard let usage, !usage.windows.isEmpty else { return nil }
        return usage.windows.map { $0.label + " " + $0.leftText }.joined(separator: " · ")
    }

    /// Where `to` puts an account moved one place up or down among its provider's, or nil at
    /// either end.
    public static func place(of id: AccountID, up: Bool, in list: [AccountState]) -> Int? {
        guard let at = list.firstIndex(where: { $0.id == id }) else { return nil }
        let to = up ? at - 1 : at + 1
        return list.indices.contains(to) ? to : nil
    }

    /// Where `List.onMove` puts the account it moves, as the core counts places: the index among
    /// the rest, after the move.
    public static func place(from source: IndexSet, to destination: Int) -> (from: Int, to: Int)? {
        guard source.count == 1, let from = source.first else { return nil }
        let to = destination > from ? destination - 1 : destination
        return to == from ? nil : (from, to)
    }
}
