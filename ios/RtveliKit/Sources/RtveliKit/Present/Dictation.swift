import Foundation

/// Dictating into a message box, without the audio: where it is (asking for permission,
/// listening, stopping…), where the words go, and when to stop. The app feeds it what the
/// recognizer hears and does the steps it returns; the web client does the same in `dictation()`.
///
/// What's heard goes in at the caret (or over the selection) when listening started, with a space
/// either side where it needs one. Each result is everything heard so far, so it replaces the
/// last rather than adding to it. Nothing is sent: stopping leaves the words in the box.
public struct Dictation: Equatable, Sendable {
    public enum Phase: Equatable, Sendable {
        /// Ready: pressing the microphone asks for permission, then listens.
        case idle
        /// Waiting for the person to allow the microphone and speech recognition.
        case asking
        case listening
        /// Told to stop; the last words are still coming.
        case stopping
        /// The microphone or speech recognition was refused: the box says where to turn it on.
        case refused
        /// Pressed while the recognizer couldn't take speech (no network for one that needs it,
        /// say): the box says so, until it can again or the microphone is pressed again.
        case notNow
        /// No recognizer for the language: there's no microphone to show.
        case unavailable
    }

    /// What the app does next.
    public enum Step: Equatable, Sendable {
        case none
        case askPermission
        case start
        case stop
    }

    /// The words in the box and where its caret goes, after something was heard.
    public struct Edit: Equatable, Sendable {
        public var text: String
        /// Where the caret goes, in characters from the start: after the words heard.
        public var caret: Int

        public init(text: String, caret: Int) {
            self.text = text
            self.caret = caret
        }

        /// The caret as an index into `text`.
        public var caretIndex: String.Index { text.index(text.startIndex, offsetBy: min(caret, text.count)) }
    }

    /// A pause this long after words stops listening, as one in speech does.
    public static let silence: TimeInterval = 2
    /// Before the first words, a little longer: people take a moment to start.
    public static let firstWords: TimeInterval = 5
    /// No dictation goes on longer than this.
    public static let longest: TimeInterval = 60

    public private(set) var phase: Phase
    private var before = ""
    private var after = ""
    private var started: Date?
    private var lastHeard: Date?

    public init() {
        phase = .idle
    }

    /// Whether the microphone shows at all.
    public var showsButton: Bool { phase != .unavailable }
    /// Whether it's listening, for the button's pulse and the box's "Listening…".
    public var isListening: Bool { phase == .listening }
    /// Whether to say where to allow the microphone.
    public var isRefused: Bool { phase == .refused }
    /// Whether to say it can't listen just now.
    public var isNotNow: Bool { phase == .notNow }

    /// Pressing the microphone.
    public mutating func press() -> Step {
        switch phase {
        // Asked again after a refusal: it may have been turned on in Settings since.
        case .idle, .refused, .notNow:
            phase = .asking
            return .askPermission
        case .listening:
            phase = .stopping
            return .stop
        case .asking, .stopping, .unavailable:
            return .none
        }
    }

    /// The person answered (or had answered before): both allowed, or not.
    public mutating func answered(allowed: Bool) -> Step {
        guard phase == .asking else { return .none }
        phase = allowed ? .idle : .refused
        return allowed ? .start : .none
    }

    /// The microphone is on: what's heard goes into `text` at `selection` (the end, without one).
    public mutating func began(in text: String, selection: Range<String.Index>?, at now: Date) {
        let range = selection.map { $0.clamped(to: text.startIndex..<text.endIndex) } ?? text.endIndex..<text.endIndex
        before = String(text[..<range.lowerBound])
        after = String(text[range.upperBound...])
        started = now
        lastHeard = nil
        phase = .listening
    }

    /// Everything heard so far; `final` once the recognizer is done. Returns the box's new words,
    /// or nil when there's no longer a place for them.
    public mutating func heard(_ words: String, final: Bool, at now: Date) -> Edit? {
        guard phase == .listening || phase == .stopping else { return nil }
        let trimmed = words.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty { lastHeard = now }
        if final { phase = .idle }
        return Self.insert(trimmed, between: before, and: after)
    }

    /// Listening ended, finished or failed, or the box went away: the words stay where they are.
    /// While permission is being asked, an answer that comes after this starts nothing.
    public mutating func ended() {
        switch phase {
        case .asking, .listening, .stopping, .notNow: phase = .idle
        case .idle, .refused, .unavailable: break
        }
    }

    /// There's no recognizer for the language at all: the microphone goes.
    public mutating func noRecognizer() {
        phase = .unavailable
    }

    /// Allowed, but the recognizer can't take speech just now.
    public mutating func cannotStart() {
        if phase == .idle || phase == .asking { phase = .notNow }
    }

    /// The recognizer can take speech again, or can't for now: while listening, that stops it.
    public mutating func available(_ yes: Bool) -> Step {
        if yes {
            if phase == .notNow { phase = .idle }
            return .none
        }
        guard phase == .listening else { return .none }
        phase = .stopping
        return .stop
    }

    /// Whether to stop on its own by `now`: after a pause in speech, or at the longest.
    public mutating func tick(at now: Date) -> Step {
        guard phase == .listening, let started else { return .none }
        let quiet = lastHeard.map { now.timeIntervalSince($0) >= Self.silence } ?? (now.timeIntervalSince(started) >= Self.firstWords)
        guard quiet || now.timeIntervalSince(started) >= Self.longest else { return .none }
        phase = .stopping
        return .stop
    }

    /// `words` between `before` and `after`, with a space either side where it needs one.
    public static func insert(_ words: String, between before: String, and after: String) -> Edit {
        guard !words.isEmpty else { return Edit(text: before + after, caret: before.count) }
        let lead = before.isEmpty || before.last?.isWhitespace == true ? "" : " "
        let tail = after.isEmpty || after.first.map { $0.isWhitespace || ".,;:!?)".contains($0) } == true ? "" : " "
        let upToCaret = before + lead + words
        return Edit(text: upToCaret + tail + after, caret: upToCaret.count)
    }
}
