import Foundation

/// Why a request didn't work, in words for the person using the app.
public enum APIError: Error, Equatable, Sendable {
    /// The server couldn't be reached at all.
    case offline
    /// The link no longer signs anyone in; the message is the server's.
    case unauthorized(String)
    /// The server answered no; the message is its own.
    case refused(String)
    /// Too many requests; try again after this many seconds.
    case rateLimited(seconds: Int)
    /// Plain http to an address iOS doesn't let the app open.
    case insecureHost

    public var message: String {
        switch self {
        case .offline: tr("Can't reach Rtveli. Trying again…")
        case .unauthorized(let message), .refused(let message): message
        case .rateLimited(let seconds):
            trn(seconds, "Too many requests. Try again in {n} second.", "Too many requests. Try again in {n} seconds.")
        case .insecureHost:
            tr("Plain http works only for a computer on your own network, by its IP address or .local name. Anywhere else needs an https address.")
        }
    }
}

/// What the app asks of a server. `APIClient` speaks to a real one; tests use a fake.
public protocol WorkspaceAPI: Sendable {
    func state() async throws(APIError) -> Snapshot
    /// A channel's messages: only what changed since `seen`, when the server can tell.
    func messages(channel: ChannelID, seen: Seen?) async throws(APIError) -> ChannelMessages
    /// The page of messages before `before`.
    func earlier(channel: ChannelID, before: MessageID) async throws(APIError) -> EarlierMessages
    /// A thread's messages, as a channel's: only what changed since `seen`, when the server can tell.
    func messages(thread: ThreadID, seen: Seen?) async throws(APIError) -> ChannelMessages
    /// The page of a thread's messages before `before`.
    func earlier(thread: ThreadID, before: MessageID) async throws(APIError) -> EarlierMessages
    func run(_ command: Command) async throws(APIError) -> Outcome
    /// The files people can mention with `@` in a channel.
    func files(channel: ChannelID) async throws(APIError) -> [String]
    /// Keep a file on the server, to attach to a message.
    func attach(name: String, data: Data) async throws(APIError) -> Attachment
    /// An attached file's bytes.
    func attachment(_ id: AttachmentID) async throws(APIError) -> Data
    /// Whether the server still has an attached file, without fetching it.
    func attachmentExists(_ id: AttachmentID) async throws(APIError) -> Bool
    /// A chat as Markdown, as the server writes it for Export chat….
    func exportChat(channel: ChannelID) async throws(APIError) -> Data
    /// What was spent over the last 7, 30 or 90 days, and the budgets. An older server answers
    /// with thirty days whatever it's asked.
    func usage(days: UsageRange) async throws(APIError) -> UsageReport
    func languages() async throws(APIError) -> [Language]
    /// A language's words, as the server's file.
    func words(language: String) async throws(APIError) -> Data
    /// The Marketplace's catalog: apps, ready-made agents and skills.
    func catalog() async throws(APIError) -> Catalog
    /// What changed lately, newest first, as Markdown.
    func whatsNew() async throws(APIError) -> String
    /// A Mermaid diagram or maths drawn by the server; nil when it doesn't draw (it shows as its
    /// source). A busy server is `rateLimited`.
    func render(_ request: RenderRequest) async throws(APIError) -> Drawing?
}

extension WorkspaceAPI {
    /// A server that draws nothing: everything shows as its source.
    public func render(_ request: RenderRequest) async throws(APIError) -> Drawing? { nil }
}

/// What to draw: the body of `POST /api/render`. Always a PNG, at `scale` pixels to a point.
public struct RenderRequest: Hashable, Sendable, Encodable {
    public enum Kind: String, Hashable, Sendable, Encodable {
        case mermaid, math
    }

    public var kind: Kind
    public var source: String
    /// Maths in display style.
    public var display: Bool
    public var dark: Bool
    /// 1 to 4.
    public var scale: Double
    let format = "png"

    public init(kind: Kind, source: String, display: Bool = false, dark: Bool, scale: Double) {
        self.kind = kind
        self.source = source
        self.display = display
        self.dark = dark
        self.scale = min(max(scale, 1), 4)
    }
}

/// A drawing: a PNG, and for maths where its baseline is, as a fraction of its height from the top.
public struct Drawing: Equatable, Sendable {
    public var png: Data
    public var baseline: Double?
    /// The pixels to a point it was drawn at, when the server drew it smaller than asked (a big
    /// diagram); nil when as asked.
    public var scale: Double? = nil

    /// Its pixels to a point: as drawn, or as `request` asked.
    public func scale(asked request: RenderRequest) -> Double {
        if let scale, scale > 0 { scale } else { request.scale }
    }
}

/// One request and its answer. `URLSession` in the app; a script in tests.
public protocol HTTPTransport: Sendable {
    func send(_ request: URLRequest) async throws(APIError) -> (Data, HTTPURLResponse)
}

/// The server's HTTP API, with a person's token (`crates/rtveli-server/src/api.rs`).
public struct APIClient: WorkspaceAPI {
    public let link: InviteLink
    let transport: any HTTPTransport

    /// The longest a request may wait for the server. Commands answer as soon as the core took
    /// them, not when agents finish.
    static let timeout: TimeInterval = 15

    public init(link: InviteLink, transport: any HTTPTransport = URLSessionTransport()) {
        self.link = link
        self.transport = transport
    }

    public func state() async throws(APIError) -> Snapshot {
        try await json(request("GET", "/api/state"))
    }

    public func messages(channel: ChannelID, seen: Seen?) async throws(APIError) -> ChannelMessages {
        var query: [URLQueryItem] = []
        if let seen {
            query = [.init(name: "epoch", value: String(seen.epoch)), .init(name: "since", value: String(seen.rev))]
        }
        return try await json(request("GET", "/api/channels/\(channel)", query: query))
    }

    public func earlier(channel: ChannelID, before: MessageID) async throws(APIError) -> EarlierMessages {
        try await json(request("GET", "/api/channels/\(channel)/earlier", query: [.init(name: "before", value: String(before))]))
    }

    public func messages(thread: ThreadID, seen: Seen?) async throws(APIError) -> ChannelMessages {
        var query: [URLQueryItem] = []
        if let seen {
            query = [.init(name: "epoch", value: String(seen.epoch)), .init(name: "since", value: String(seen.rev))]
        }
        return try await json(request("GET", "/api/threads/\(thread)", query: query))
    }

    public func earlier(thread: ThreadID, before: MessageID) async throws(APIError) -> EarlierMessages {
        try await json(request("GET", "/api/threads/\(thread)/earlier", query: [.init(name: "before", value: String(before))]))
    }

    public func run(_ command: Command) async throws(APIError) -> Outcome {
        struct Answer: Decodable {
            var outcome: Outcome
        }
        guard let body = try? JSONEncoder().encode(command) else { throw .refused("HTTP 400") }
        var request = try request("POST", "/api/command")
        request.httpBody = body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let answer: Answer = try await json(request)
        return answer.outcome
    }

    public func files(channel: ChannelID) async throws(APIError) -> [String] {
        try await json(request("GET", "/api/channels/\(channel)/files"))
    }

    public func attach(name: String, data: Data) async throws(APIError) -> Attachment {
        var request = try request("POST", "/api/attachments", query: [.init(name: "name", value: name)])
        request.httpBody = data
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.timeoutInterval = 120
        return try await json(request)
    }

    public func attachment(_ id: AttachmentID) async throws(APIError) -> Data {
        var request = try request("GET", "/api/attachments/\(id)")
        request.timeoutInterval = 120
        return try await data(request)
    }

    public func attachmentExists(_ id: AttachmentID) async throws(APIError) -> Bool {
        let (_, response) = try await transport.send(try request("HEAD", "/api/attachments/\(id)"))
        switch response.statusCode {
        case 200..<300: return true
        case 404: return false
        case 401: throw .unauthorized(tr("Please sign in again."))
        default: throw .refused("HTTP \(response.statusCode)")
        }
    }

    public func exportChat(channel: ChannelID) async throws(APIError) -> Data {
        var request = try request("GET", "/api/channels/\(channel)/export")
        request.timeoutInterval = 60
        return try await data(request)
    }

    public func usage(days: UsageRange) async throws(APIError) -> UsageReport {
        try await json(request("GET", "/api/usage", query: [.init(name: "days", value: String(days.days))]))
    }

    public func languages() async throws(APIError) -> [Language] {
        try await json(request("GET", "/locales.json"))
    }

    public func words(language: String) async throws(APIError) -> Data {
        try await data(request("GET", "/locales/\(language).json"))
    }

    public func catalog() async throws(APIError) -> Catalog {
        try await json(request("GET", "/catalog.json"))
    }

    public func whatsNew() async throws(APIError) -> String {
        String(decoding: try await data(request("GET", "/whats-new.md")), as: UTF8.self)
    }

    public func render(_ drawing: RenderRequest) async throws(APIError) -> Drawing? {
        guard let body = try? JSONEncoder().encode(drawing) else { return nil }
        var request = try request("POST", "/api/render")
        request.httpBody = body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let (data, response) = try await transport.send(request)
        switch response.statusCode {
        case 200..<300:
            return Drawing(
                png: data, baseline: response.value(forHTTPHeaderField: "X-Baseline").flatMap { Double($0) },
                scale: response.value(forHTTPHeaderField: "X-Scale").flatMap { Double($0) })
        // Doesn't draw, too long, or not asked right: it shows as its source.
        case 400, 413, 422: return nil
        case 401: throw .unauthorized(tr("Please sign in again."))
        // Busy, or too many requests: asked again in a moment.
        case 429, 503:
            let wait = response.value(forHTTPHeaderField: "Retry-After").flatMap { Int($0) } ?? 1
            throw .rateLimited(seconds: max(wait, 1))
        default: throw .refused("HTTP \(response.statusCode)")
        }
    }

    /// A request to `path` on the server, signed with the token.
    func request(_ method: String, _ path: String, query: [URLQueryItem] = []) throws(APIError) -> URLRequest {
        guard link.isReachable else { throw .insecureHost }
        guard var parts = URLComponents(string: link.server + path) else { throw .offline }
        if !query.isEmpty {
            parts.queryItems = query
            // A `+` in a query means a space to the server; a file's name may have one.
            parts.percentEncodedQuery = parts.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        }
        guard let url = parts.url else { throw .offline }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: Self.timeout)
        request.httpMethod = method
        request.setValue("Bearer \(link.token)", forHTTPHeaderField: "Authorization")
        return request
    }

    /// A successful answer's body, or the server's own reason for refusing.
    private func data(_ request: URLRequest) async throws(APIError) -> Data {
        let (data, response) = try await transport.send(request)
        if (200..<300).contains(response.statusCode) { return data }
        struct Refusal: Decodable {
            var error: String
        }
        let said = (try? JSONDecoder().decode(Refusal.self, from: data))?.error
        switch response.statusCode {
        case 401: throw .unauthorized(said ?? tr("Please sign in again."))
        case 429:
            let wait = response.value(forHTTPHeaderField: "Retry-After").flatMap { Int($0) } ?? 1
            throw .rateLimited(seconds: max(wait, 1))
        default: throw .refused(said ?? "HTTP \(response.statusCode)")
        }
    }

    private func json<T: Decodable>(_ request: URLRequest) async throws(APIError) -> T {
        let data = try await data(request)
        do {
            return try JSONDecoder().decode(T.self, from: data)
        } catch {
            throw .refused(tr("The server answered in a way this app doesn't understand. It may need updating."))
        }
    }
}

/// Requests over the network, keeping nothing: no cookies, no cache.
public struct URLSessionTransport: HTTPTransport {
    let session: URLSession

    public init() {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.httpShouldSetCookies = false
        configuration.waitsForConnectivity = false
        session = URLSession(configuration: configuration)
    }

    public func send(_ request: URLRequest) async throws(APIError) -> (Data, HTTPURLResponse) {
        do {
            let (data, response) = try await session.data(for: request)
            guard let http = response as? HTTPURLResponse else { throw APIError.offline }
            return (data, http)
        } catch let error as APIError {
            throw error
        } catch let error as URLError where error.code == .appTransportSecurityRequiresSecureConnection {
            throw .insecureHost
        } catch {
            throw .offline
        }
    }
}
