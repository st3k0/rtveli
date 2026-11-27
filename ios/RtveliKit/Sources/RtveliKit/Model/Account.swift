import Foundation

// More than one account on a provider, as `crates/rtveli-model/src/account.rs` and
// `crates/rtveli-core/src/workspace.rs` write them: a second Claude plan, another ChatGPT plan for
// Codex. Agents use the provider's own sign-in first, then its accounts in order, moving to the
// next when one hits its plan's limit.

public typealias AccountID = Int64

/// An account added to a provider, besides its own sign-in.
public struct Account: Codable, Hashable, Sendable, Identifiable {
    public var id: AccountID
    /// The provider it signs in to: "claude_code", "codex", "gemini", "custom".
    public var kind: String
    /// "Work": unique per provider, ignoring case.
    public var name: String
    public var signIn: SignIn

    enum CodingKeys: String, CodingKey {
        case id, kind, name
        case signIn = "sign_in"
    }

    public init(id: AccountID, kind: String, name: String, signIn: SignIn) {
        self.id = id
        self.kind = kind
        self.name = name
        self.signIn = signIn
    }
}

/// How an account signs in.
public enum SignIn: Codable, Hashable, Sendable {
    /// Its own settings folder, where the provider's program keeps a separate sign-in. A server
    /// sends members an empty path; an empty one sent to the server gets a folder of its own.
    case folder(path: String)
    /// A token or key from Secrets, in the variable the provider reads (nil: the provider's own;
    /// a custom command names one).
    case secret(SecretID, variable: String? = nil)
    /// One this app doesn't know, by its name.
    case other(String)

    enum CodingKeys: String, CodingKey { case kind, path, secret, variable }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        switch try c.decode(String.self, forKey: .kind) {
        case "folder": self = .folder(path: try c.decodeIfPresent(String.self, forKey: .path) ?? "")
        case "secret":
            self = .secret(try c.decode(SecretID.self, forKey: .secret), variable: try c.decodeIfPresent(String.self, forKey: .variable))
        case let kind: self = .other(kind)
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .folder(let path):
            try c.encode("folder", forKey: .kind)
            try c.encode(path, forKey: .path)
        case .secret(let secret, let variable):
            try c.encode("secret", forKey: .kind)
            try c.encode(secret, forKey: .secret)
            try c.encodeIfPresent(variable, forKey: .variable)
        case .other(let kind):
            try c.encode(kind, forKey: .kind)
        }
    }
}

/// What to run to sign in to an account's folder: a line saying so (English, to translate), then
/// the command.
public struct SignInCommand: Decodable, Hashable, Sendable {
    public var leadIn: String
    public var command: String

    enum CodingKeys: String, CodingKey {
        case command
        case leadIn = "lead_in"
    }

    public init(leadIn: String, command: String) {
        self.leadIn = leadIn
        self.command = command
    }
}

/// An account and where it stands.
public struct AccountState: Decodable, Hashable, Sendable, Identifiable {
    public var account: Account
    /// While it's at its plan's limit: when that ends.
    public var limitedUntil: Timestamp?
    /// New sessions on its provider use it now.
    public var inUse: Bool
    /// For an account in its own folder: what to run to sign in there. Owners only.
    public var signInCommand: SignInCommand?

    public var id: AccountID { account.id }

    enum CodingKeys: String, CodingKey {
        case account
        case limitedUntil = "limited_until"
        case inUse = "in_use"
        case signInCommand = "sign_in_command"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        account = try c.decode(Account.self, forKey: .account)
        limitedUntil = try c.decodeIfPresent(Timestamp.self, forKey: .limitedUntil)
        inUse = try c.decodeIfPresent(Bool.self, forKey: .inUse) ?? false
        signInCommand = try? c.decodeIfPresent(SignInCommand.self, forKey: .signInCommand)
    }

    public init(account: Account, limitedUntil: Timestamp? = nil, inUse: Bool = false, signInCommand: SignInCommand? = nil) {
        self.account = account
        self.limitedUntil = limitedUntil
        self.inUse = inUse
        self.signInCommand = signInCommand
    }
}

/// A provider's own sign-in (the server's, or the computer's sharing its workspace): first in its
/// list, before the accounts added to it. One for each provider that takes accounts.
public struct OwnSignIn: Decodable, Hashable, Sendable {
    public var kind: String
    public var limitedUntil: Timestamp?
    public var inUse: Bool

    enum CodingKeys: String, CodingKey {
        case kind
        case limitedUntil = "limited_until"
        case inUse = "in_use"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        kind = try c.decode(String.self, forKey: .kind)
        limitedUntil = try c.decodeIfPresent(Timestamp.self, forKey: .limitedUntil)
        inUse = try c.decodeIfPresent(Bool.self, forKey: .inUse) ?? false
    }

    public init(kind: String, limitedUntil: Timestamp? = nil, inUse: Bool = false) {
        self.kind = kind
        self.limitedUntil = limitedUntil
        self.inUse = inUse
    }
}
