import Foundation
import Security
import os

/// Where the invite link is kept between starts.
public protocol CredentialStore: Sendable {
    func load() -> InviteLink?
    /// False when it couldn't be kept; the app then works until it's closed.
    @discardableResult func save(_ link: InviteLink) -> Bool
    func clear()
}

/// The link in the Keychain: it is a password, and is kept like one.
public struct KeychainCredentialStore: CredentialStore {
    let service: String
    private static let account = "workspace"

    public init(service: String = "run.rtveli.Rtveli.link") {
        self.service = service
    }

    private struct Kept: Codable {
        var server: String
        var token: String
    }

    private var query: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecAttrAccount as String: Self.account]
    }

    public func load() -> InviteLink? {
        var query = query
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var found: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data,
            let kept = try? JSONDecoder().decode(Kept.self, from: data)
        else { return nil }
        return InviteLink(server: kept.server, token: kept.token)
    }

    @discardableResult
    public func save(_ link: InviteLink) -> Bool {
        guard let data = try? JSONEncoder().encode(Kept(server: link.server, token: link.token)) else { return false }
        SecItemDelete(query as CFDictionary)
        var item = query
        item[kSecValueData as String] = data
        // Readable after the first unlock, so a notification's tap can open the chat; never
        // copied to another device.
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(item as CFDictionary, nil) == errSecSuccess
    }

    public func clear() {
        SecItemDelete(query as CFDictionary)
    }
}

/// The link in memory, for tests and previews.
public final class MemoryCredentialStore: CredentialStore {
    private let kept: OSAllocatedUnfairLock<InviteLink?>

    public init(_ link: InviteLink? = nil) {
        kept = OSAllocatedUnfairLock(initialState: link)
    }

    public func load() -> InviteLink? { kept.withLock { $0 } }

    @discardableResult
    public func save(_ link: InviteLink) -> Bool {
        kept.withLock { $0 = link }
        return true
    }

    public func clear() { kept.withLock { $0 = nil } }
}

/// A language's words as last fetched from a server, so the app speaks it at once on its next
/// start. Kept per server, in the caches folder: losing it only costs a fetch.
public struct WordsCache: Sendable {
    let folder: URL?

    public init(folder: URL? = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first) {
        self.folder = folder?.appending(path: "words", directoryHint: .isDirectory)
    }

    private func file(host: String, language: String) -> URL? {
        let safe = (host + "-" + language).map { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "." ? $0 : "_" }
        return folder?.appending(path: String(safe) + ".json")
    }

    public func load(host: String, language: String) -> Data? {
        file(host: host, language: language).flatMap { try? Data(contentsOf: $0) }
    }

    public func save(_ words: Data, host: String, language: String) {
        guard let folder, let file = file(host: host, language: language) else { return }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? words.write(to: file, options: .atomic)
    }
}
