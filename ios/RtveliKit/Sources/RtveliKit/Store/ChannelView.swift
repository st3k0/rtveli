import Foundation

/// What the app holds of one channel's messages, oldest first, and how up to date it is. Kept
/// current by merging what the server says changed (`fetchMessages` in `app.js`,
/// `ChannelMessages::merge_into` in the core).
public struct ChannelView: Equatable, Sendable {
    public let channel: ChannelID
    /// The thread they're from; nil: the main chat.
    public let thread: ThreadID?
    /// The run of the server these are from; revisions start again with a new one.
    public private(set) var epoch: UInt64
    public private(set) var rev: UInt64
    public private(set) var messages: [Message]
    /// Whether older messages come before these.
    public private(set) var earlier: Bool
    /// How many older messages were loaded in front. Once any were, nothing drops off the
    /// front: the reader went back to read them.
    public private(set) var loadedEarlier = 0

    /// The most messages kept, until older pages are loaded.
    public static let kept = 300

    /// A channel's latest messages, as the server sent them whole.
    public init(_ answer: ChannelMessages) {
        channel = answer.channel
        thread = answer.thread
        epoch = answer.epoch
        rev = answer.rev
        messages = answer.messages
        earlier = answer.earlier
    }

    /// What to tell the server we have, to get only what changed since.
    public var seen: Seen { Seen(epoch: epoch, rev: rev) }

    /// This view brought up to date with `answer`. Nil when the answer is changes against a run
    /// of the server this view isn't from: ask again for everything.
    public func merging(_ answer: ChannelMessages) -> ChannelView? {
        guard answer.channel == channel, answer.thread == thread else { return nil }
        if answer.complete {
            var fresh = ChannelView(answer)
            // Older pages loaded before the server started over on the same run stay in front.
            if loadedEarlier > 0, answer.epoch == epoch, let first = fresh.messages.first?.id {
                fresh.messages = messages.filter { $0.id < first } + fresh.messages
                fresh.earlier = earlier
                fresh.loadedEarlier = loadedEarlier
            }
            return fresh
        }
        guard answer.epoch == epoch else { return nil }
        var merged = self
        for message in answer.messages {
            let at = merged.messages.partitioningIndex { $0.id >= message.id }
            if at < merged.messages.count, merged.messages[at].id == message.id {
                merged.messages[at] = message
            } else {
                merged.messages.insert(message, at: at)
            }
        }
        merged.rev = max(rev, answer.rev)
        if loadedEarlier == 0, merged.messages.count > Self.kept {
            merged.messages.removeFirst(merged.messages.count - Self.kept)
            merged.earlier = true
        }
        return merged
    }

    /// Put a page of older messages in front. False when the view moved on since the page was
    /// asked for (it was fetched from before `before`), and the page no longer fits.
    public mutating func prepend(_ page: EarlierMessages, before: MessageID) -> Bool {
        guard messages.first?.id == before else { return false }
        messages = page.messages + messages
        earlier = page.more
        loadedEarlier += page.messages.count
        return true
    }
}

extension Array {
    /// The first index whose element `belongs` to the second part, in an array where every
    /// element of the first part comes before any of the second.
    func partitioningIndex(where belongs: (Element) -> Bool) -> Int {
        var (low, high) = (0, count)
        while low < high {
            let mid = (low + high) / 2
            if belongs(self[mid]) { high = mid } else { low = mid + 1 }
        }
        return low
    }
}
