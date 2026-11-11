import Foundation

/// What the server's events socket tells the app.
public enum EventSignal: Equatable, Sendable {
    /// Something may have changed: fetch what's shown. Also said on connecting, for whatever
    /// happened while away.
    case changed
    /// The socket dropped; it is tried again by itself.
    case lost
    /// The link no longer signs anyone in. Nothing follows.
    case unauthorized
}

/// A server's "something changed" signals. `WebSocketEvents` listens to a real one.
public protocol EventSource: Sendable {
    /// The signals, until the stream is let go.
    func signals() -> AsyncStream<EventSignal>
}

/// The server's `/api/events` WebSocket: every frame means the state may have changed. It says
/// nothing more, so clients fetch what they show (`crates/rtveli-remote/src/watch.rs` does the
/// same for the desktop app). Reconnects after a short wait when it drops.
public struct WebSocketEvents: EventSource {
    let link: InviteLink
    /// How long to wait before connecting again after losing the server.
    var retry: Duration = .seconds(2)

    public init(link: InviteLink) {
        self.link = link
    }

    public func signals() -> AsyncStream<EventSignal> {
        AsyncStream { continuation in
            let listening = Task {
                let session = URLSession(configuration: .ephemeral)
                defer { session.invalidateAndCancel() }
                while !Task.isCancelled {
                    guard let url = link.eventsURL, link.isReachable else { break }
                    var request = URLRequest(url: url)
                    // In a header, so the token stays out of the address (and out of logs).
                    request.setValue("Bearer \(link.token)", forHTTPHeaderField: "Authorization")
                    let socket = session.webSocketTask(with: request)
                    socket.resume()
                    let unauthorized = await withTaskCancellationHandler {
                        await follow(socket, continuation)
                    } onCancel: {
                        socket.cancel(with: .goingAway, reason: nil)
                    }
                    socket.cancel(with: .goingAway, reason: nil)
                    if unauthorized || Task.isCancelled { break }
                    continuation.yield(.lost)
                    try? await Task.sleep(for: retry)
                }
                continuation.finish()
            }
            continuation.onTermination = { _ in listening.cancel() }
        }
    }

    /// One connection, until it drops. Returns whether the server refused the token.
    private func follow(_ socket: URLSessionWebSocketTask, _ continuation: AsyncStream<EventSignal>.Continuation) async -> Bool {
        do {
            // A ping comes back once the socket is open: from then on nothing is missed.
            try await ping(socket)
            continuation.yield(.changed)
            while !Task.isCancelled {
                _ = try await socket.receive()
                continuation.yield(.changed)
            }
        } catch {
            if (socket.response as? HTTPURLResponse)?.statusCode == 401 {
                continuation.yield(.unauthorized)
                return true
            }
        }
        return false
    }

    private func ping(_ socket: URLSessionWebSocketTask) async throws {
        try await withCheckedThrowingContinuation { (waiting: CheckedContinuation<Void, Error>) in
            socket.sendPing { error in
                if let error { waiting.resume(throwing: error) } else { waiting.resume() }
            }
        }
    }
}
