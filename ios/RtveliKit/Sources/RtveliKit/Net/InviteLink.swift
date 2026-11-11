import Foundation

/// A server and the token that signs one person in there: `https://rtveli.example.com/#token=…`.
/// The same link the web client opens and the desktop app pastes (`crates/rtveli-remote/src/link.rs`).
public struct InviteLink: Hashable, Sendable {
    /// `https://rtveli.example.com`, without a trailing slash.
    public let server: String
    public let token: String

    public enum Problem: Error, Equatable, Sendable {
        /// Not an invite link at all.
        case notALink
        /// Plain http to a name out on the internet, which iOS doesn't let an app open.
        case insecureHost
    }

    /// Read a link as people paste or scan it. `rtveli://host/#token=…` (and `rtveli-http://`
    /// for plain http) are the same link under the app's own scheme, so it opens the app.
    public init(parsing text: String) throws(Problem) {
        var text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.hasPrefix("rtveli://") {
            text = "https://" + text.dropFirst("rtveli://".count)
        } else if text.hasPrefix("rtveli-http://") {
            text = "http://" + text.dropFirst("rtveli-http://".count)
        }
        guard let mark = text.range(of: "#token=") else { throw .notALink }
        let token = text[mark.upperBound...].trimmingCharacters(in: .whitespaces)
        guard !token.isEmpty, token.unicodeScalars.allSatisfy({ $0.isASCII && CharacterSet.alphanumerics.contains($0) })
        else { throw .notALink }
        var server = String(text[..<mark.lowerBound])
        while server.hasSuffix("/") { server.removeLast() }
        let rest: Substring
        if server.hasPrefix("https://") {
            rest = server.dropFirst("https://".count)
        } else if server.hasPrefix("http://") {
            rest = server.dropFirst("http://".count)
        } else {
            throw .notALink
        }
        guard !rest.isEmpty, !rest.contains(where: \.isWhitespace), URL(string: server)?.host() != nil
        else { throw .notALink }
        self.server = server
        self.token = token
    }

    init(server: String, token: String) {
        self.server = server
        self.token = token
    }

    /// The address without its scheme, as people say it: `rtveli.example.com`.
    public var host: String {
        server.range(of: "://").map { String(server[$0.upperBound...]) } ?? server
    }

    public var isSecure: Bool { server.hasPrefix("https://") }

    /// Whether iOS lets the app talk to it: any https address; over plain http only a computer
    /// nearby, named by its IP address, a bare name or a `.local` name (the app allows local
    /// networking and nothing more).
    public var isReachable: Bool {
        if isSecure { return true }
        guard let name = URL(string: server)?.host()?.lowercased() else { return false }
        if name.hasSuffix(".local") || !name.contains(".") { return true }
        // An IPv6 address, or four numbers.
        if name.contains(":") { return true }
        let parts = name.split(separator: ".", omittingEmptySubsequences: false)
        return parts.count == 4 && parts.allSatisfy { UInt8($0) != nil }
    }

    /// The events WebSocket's address. The token goes in a header, not here.
    public var eventsURL: URL? {
        let socket = isSecure ? "wss://" + server.dropFirst("https://".count) : "ws://" + server.dropFirst("http://".count)
        return URL(string: socket + "/api/events")
    }

    /// The link as the server printed it.
    public var text: String { "\(server)/#token=\(token)" }
}

/// Never print the token by accident.
extension InviteLink: CustomStringConvertible, CustomDebugStringConvertible {
    public var description: String { "InviteLink(\(server))" }
    public var debugDescription: String { description }
}
