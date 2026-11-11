import Foundation

/// Runs a refresh whenever one is asked for, one at a time: requests that arrive while one runs
/// make one more, not one each. While an agent streams, the server says "changed" many times a
/// second; a pass at most every `gap` keeps a server across the internet from sending
/// everything each time. A slow timer asks too, in case the events socket is blocked somewhere.
@MainActor
public final class RefreshLoop {
    private let gap: Duration
    private let fallback: Duration
    private let work: @MainActor () async -> Void
    private var running = false
    private var again = false
    private var timer: Task<Void, Never>?

    public init(
        gap: Duration = .milliseconds(150), fallback: Duration = .seconds(15), work: @escaping @MainActor () async -> Void
    ) {
        self.gap = gap
        self.fallback = fallback
        self.work = work
    }

    /// Refresh soon: now, or once the pass under way is over.
    public func request() {
        if running {
            again = true
            return
        }
        running = true
        Task { await drain() }
    }

    private func drain() async {
        repeat {
            again = false
            let started = ContinuousClock.now
            await work()
            let spent = ContinuousClock.now - started
            if spent < gap { try? await Task.sleep(for: gap - spent) }
        } while again
        running = false
    }

    /// Ask every `fallback` from now on, until `stop`.
    public func start() {
        timer?.cancel()
        timer = Task { [weak self, fallback] in
            while !Task.isCancelled {
                try? await Task.sleep(for: fallback)
                if Task.isCancelled { return }
                self?.request()
            }
        }
    }

    public func stop() {
        timer?.cancel()
        timer = nil
    }
}
