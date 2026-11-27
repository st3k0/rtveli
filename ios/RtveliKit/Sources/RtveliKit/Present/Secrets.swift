import Foundation

/// How the vault reads, as the desktop's Settings → Secrets and the ask card say it.
public enum Secrets {
    /// Unreadable ones first (they need setting again), then by name.
    public static func sorted(_ secrets: [Secret]) -> [Secret] {
        secrets.sorted { ($0.unreadable ? 0 : 1, $0.name) < ($1.unreadable ? 0 : 1, $1.name) }
    }

    /// Who can use it: "Every agent", one or two names, "Rusa, Dato and 2 more", or, when every
    /// agent it was kept for is gone, "No agent can use it" (`nobody` true).
    public static func scope(_ scope: SecretScope, in snapshot: Snapshot) -> (words: String, nobody: Bool) {
        guard case .agents(let ids) = scope else { return (tr("Every agent"), false) }
        let names = ids.compactMap { snapshot.agent($0)?.name }
        switch names.count {
        case 0: return (tr("No agent can use it"), true)
        case 1, 2: return (names.joined(separator: ", "), false)
        default:
            let more = names.count - 2
            let words = trn(
                more, "{names} and {count} more", "{names} and {count} more",
                ["names": names.prefix(2).joined(separator: ", "), "count": String(more)])
            return (words, false)
        }
    }

    /// A row's line under its name: `••••3f9a · Every agent · Set by Mk, Today`.
    public static func meta(_ secret: Secret, in snapshot: Snapshot, now: Date = .now) -> String {
        let set = trf("Set by {name}, {when}", ["name": secret.setBy, "when": Clock.day(secret.updatedAt, now: now)])
        return [secret.hint, scope(secret.scope, in: snapshot).words, set].joined(separator: " · ")
    }

    /// The name problem in the core's words, translated.
    public static func words(for problem: Secret.NameProblem, name: String) -> String {
        switch problem {
        case .badName: tr("A name uses capital letters, digits and _, and doesn't start with a digit.")
        case .reserved: trf("{name} is set by the system. Pick another name.", ["name": name])
        case .taken: trf("A secret named “{name}” already exists.", ["name": name])
        }
    }

    /// An answered ask, in one line without the value: "You set GITHUB_TOKEN for Rusa.",
    /// "You kept GITHUB_TOKEN for Rusa.", "Mirian said no to GITHUB_TOKEN."
    public static func answered(_ answer: SecretAnswer, secret: String, agent: String, me: String?) -> String {
        let mine = answer.by == me
        if answer.kept {
            return mine ? trf("You kept {secret} for {agent}.", ["secret": secret, "agent": agent])
                : trf("{name} kept {secret} for {agent}.", ["name": answer.by, "secret": secret, "agent": agent])
        }
        switch (answer.set, mine) {
        case (true, true): return trf("You set {secret} for {agent}.", ["secret": secret, "agent": agent])
        case (true, false): return trf("{name} set {secret} for {agent}.", ["name": answer.by, "secret": secret, "agent": agent])
        case (false, true): return trf("You said no to {secret}.", ["secret": secret])
        case (false, false): return trf("{name} said no to {secret}.", ["name": answer.by, "secret": secret])
        }
    }
}
