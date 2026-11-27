import AVFoundation
import RtveliKit
import Speech
import SwiftUI

/// The microphone and the recognizer behind a message box's Dictate button. What to do and where
/// the words go is RtveliKit's `Dictation`; this does the asking, the listening and the writing.
@MainActor @Observable
final class Dictator {
    private(set) var state = Dictation()
    /// Whether the speech heard now goes to Apple's servers, which the box then says.
    private(set) var offDevice = false
    /// Looked up once, the first time the button shows: views are made again and again, and
    /// this is too slow for every one.
    @ObservationIgnored private var recognizer: SFSpeechRecognizer?
    @ObservationIgnored private var lookedUp = false
    @ObservationIgnored private let watcher = AvailabilityWatcher()
    @ObservationIgnored private var listener: Listener?
    @ObservationIgnored private var timer: Task<Void, Never>?
    /// The box being dictated into, its caret, and what was last written there: if the box says
    /// something else now (typed over, sent), what's still heard has no place in it.
    @ObservationIgnored private var box: Binding<String>?
    @ObservationIgnored private var caret: Binding<TextSelection?>?
    @ObservationIgnored private var wrote = ""

    /// Finds the recognizer for the language, off the main thread; without one, the button goes.
    func prepare() async {
        guard !lookedUp else { return }
        lookedUp = true
        let app = I18n.languageID
        let locale = await Task.detached { Self.locale(for: app) }.value
        let recognizer = locale.flatMap { SFSpeechRecognizer(locale: $0) } ?? SFSpeechRecognizer()
        guard let recognizer else { return state.noRecognizer() }
        self.recognizer = recognizer
        watcher.changed = { [weak self] available in
            Task { @MainActor in
                guard let self else { return }
                if self.state.available(available) == .stop { self.stopListening() }
            }
        }
        recognizer.delegate = watcher
    }

    /// Pressing the microphone: ask, then listen into `box` at `caret`; or, listening, stop.
    func press(box: Binding<String>, caret: Binding<TextSelection?>) {
        switch state.press() {
        case .askPermission:
            Task {
                await prepare()
                let allowed = await Self.ask()
                if state.answered(allowed: allowed) == .start { begin(box: box, caret: caret) }
            }
        case .stop: stopListening()
        case .start, .none: break
        }
    }

    /// The box goes away, changes chat, or the app goes to the background: stop at once, and
    /// keep what was written. An answer to the permission question that comes later starts
    /// nothing.
    func abort() {
        guard listener != nil || state.phase == .asking || state.phase == .notNow else { return }
        finished()
    }

    private func begin(box: Binding<String>, caret: Binding<TextSelection?>) {
        guard let recognizer, recognizer.isAvailable else {
            if recognizer == nil, lookedUp { return state.noRecognizer() }
            state.cannotStart()
            // Said briefly: it may well work on the next try.
            Task { [weak self] in
                try? await Task.sleep(for: .seconds(5))
                if self?.state.isNotNow == true { self?.state.ended() }
            }
            return
        }
        let text = box.wrappedValue
        var selection: Range<String.Index>?
        if case .selection(let range)? = caret.wrappedValue?.indices, range.upperBound <= text.endIndex { selection = range }
        state.began(in: text, selection: selection, at: .now)
        self.box = box
        self.caret = caret
        wrote = text
        offDevice = !recognizer.supportsOnDeviceRecognition
        let listener = Listener()
        let tag = listener.tag
        do {
            try listener.start(
                with: recognizer,
                heard: { [weak self] words, final in Task { @MainActor in self?.heard(words, final: final, from: tag) } },
                ended: { [weak self] in Task { @MainActor in self?.ended(tag) } })
        } catch {
            listener.cancel()
            finished()
            return
        }
        self.listener = listener
        // A pause in speech or the longest dictation stops it, as pressing again would.
        timer = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(250))
                guard let self else { return }
                if state.tick(at: .now) == .stop { stopListening() }
            }
        }
    }

    private func heard(_ words: String, final: Bool, from tag: UUID) {
        guard listener?.tag == tag else { return }
        guard let box, box.wrappedValue == wrote else { return finished() }
        if let edit = state.heard(words, final: final, at: .now) {
            box.wrappedValue = edit.text
            wrote = edit.text
            caret?.wrappedValue = TextSelection(insertionPoint: edit.caretIndex)
        }
        if final { finished() }
    }

    /// The recognizer finished, failed or was interrupted: only the one listening now counts.
    private func ended(_ tag: UUID) {
        if listener?.tag == tag { finished() }
    }

    /// The audio stops; the recognizer's last words follow, or after a moment it's given up on.
    private func stopListening() {
        timer?.cancel()
        guard let listener else { return finished() }
        listener.finish()
        let tag = listener.tag
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(2))
            self?.ended(tag)
        }
    }

    private func finished() {
        timer?.cancel()
        timer = nil
        listener?.cancel()
        listener = nil
        box = nil
        caret = nil
        offDevice = false
        state.ended()
    }

    /// Whether the person allows both speech recognition and the microphone, asking where not
    /// asked yet.
    nonisolated private static func ask() async -> Bool {
        let speech = await withCheckedContinuation { done in
            SFSpeechRecognizer.requestAuthorization { done.resume(returning: $0) }
        }
        guard speech == .authorized else { return false }
        return await AVAudioApplication.requestRecordPermission()
    }

    /// The locale to recognize: the app's language (in the system's region where they share the
    /// language); nil to use the system's.
    nonisolated private static func locale(for app: String) -> Locale? {
        let system = Locale.current
        if system.language.languageCode?.identifier == app { return system }
        let fitting = SFSpeechRecognizer.supportedLocales().filter { $0.language.languageCode?.identifier == app }
        let usual = Locale.Language(identifier: app).maximalIdentifier
        let region = Locale.Language(identifier: usual).region
        return fitting.first { $0.region == region } ?? fitting.min { $0.identifier < $1.identifier }
    }
}

/// Hears from the recognizer when it can take speech again, or can't for now.
private final class AvailabilityWatcher: NSObject, SFSpeechRecognizerDelegate {
    var changed: (@Sendable (Bool) -> Void)?

    func speechRecognizer(_ speechRecognizer: SFSpeechRecognizer, availabilityDidChange available: Bool) {
        changed?(available)
    }
}

/// One dictation's audio and recognition. Not on the main actor: the tap runs on the audio
/// thread and the recognizer answers on its own queue, so their closures must not be the main
/// actor's. Let go of, it stops everything, so a box that went away leaves no microphone on and
/// other apps' sound comes back.
private final class Listener {
    /// Which dictation this is, so what an earlier one says late is ignored.
    let tag = UUID()
    private let engine = AVAudioEngine()
    private let request = SFSpeechAudioBufferRecognitionRequest()
    private var task: SFSpeechRecognitionTask?
    private var tapped = false
    private var active = false
    private var interruption: NSObjectProtocol?

    enum Failure: Error { case noMicrophone }

    func start(with recognizer: SFSpeechRecognizer, heard: @escaping @Sendable (String, Bool) -> Void, ended: @escaping @Sendable () -> Void) throws {
        request.shouldReportPartialResults = true
        request.addsPunctuation = true
        // Speech stays on the phone where the phone can do it.
        if recognizer.supportsOnDeviceRecognition { request.requiresOnDeviceRecognition = true }
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.record, mode: .measurement, options: .duckOthers)
        try session.setActive(true, options: .notifyOthersOnDeactivation)
        active = true
        // A call or an alarm takes the microphone: that ends the dictation.
        interruption = NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: session, queue: nil) { note in
            let kind = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init)
            if kind == .began { ended() }
        }
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw Failure.noMicrophone }
        let request = request
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in request.append(buffer) }
        tapped = true
        engine.prepare()
        try engine.start()
        task = recognizer.recognitionTask(with: request) { result, error in
            if let result { heard(result.bestTranscription.formattedString, result.isFinal) }
            if error != nil || result?.isFinal == true { ended() }
        }
    }

    /// No more audio: the recognizer finishes with what it has.
    func finish() {
        engine.stop()
        if tapped { engine.inputNode.removeTap(onBus: 0) }
        tapped = false
        request.endAudio()
    }

    func cancel() {
        finish()
        task?.cancel()
        task = nil
        if let interruption { NotificationCenter.default.removeObserver(interruption) }
        interruption = nil
        if active { try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }
        active = false
    }

    deinit {
        cancel()
    }
}

/// The microphone by Send: dictates into the box, pulsing while it listens. Hidden where there's
/// no recognizer for the language.
struct DictateButton: View {
    @Environment(\.scenePhase) private var scenePhase
    let dictator: Dictator
    let box: Binding<String>
    let caret: Binding<TextSelection?>

    var body: some View {
        if dictator.state.showsButton {
            let on = dictator.state.isListening
            Button {
                dictator.press(box: box, caret: caret)
            } label: {
                Image(systemName: on ? "mic.fill" : "mic")
                    .font(.system(size: 15))
                    .foregroundStyle(on ? Theme.accentInk : Theme.muted)
                    .symbolEffect(.pulse, options: .repeating, isActive: on)
                    .frame(width: 30, height: 30)
                    .background(on ? Theme.chosen : .clear, in: Circle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(tr("Dictate"))
            .accessibilityAddTraits(on ? .isSelected : [])
            .task { await dictator.prepare() }
            .onChange(of: scenePhase) { _, now in
                if now != .active { dictator.abort() }
            }
        }
    }
}

/// Under the box: where to allow the microphone once it was refused, that it can't listen just
/// now, or (while it listens) that the speech goes to Apple where the phone can't do it itself.
struct DictationHint: View {
    let dictator: Dictator

    var body: some View {
        let state = dictator.state
        Group {
            if state.isRefused {
                VStack(alignment: .leading, spacing: 2) {
                    Text(tr("Turn on the microphone and speech recognition for Rtveli in Settings to dictate."))
                        .fixedSize(horizontal: false, vertical: true)
                    if let settings = URL(string: UIApplication.openSettingsURLString) {
                        Link(tr("Open Settings"), destination: settings).foregroundStyle(Theme.accentInk)
                    }
                }
                .foregroundStyle(Theme.warn)
                .accessibilityIdentifier("dictation-refused")
            } else if state.isNotNow {
                Text(tr("Dictation isn't available just now. Try again in a moment."))
                    .foregroundStyle(Theme.warn)
                    .accessibilityIdentifier("dictation-not-now")
            } else if state.isListening, dictator.offDevice {
                Text(tr("Your phone sends this speech to Apple to turn it into text."))
                    .foregroundStyle(Theme.faint)
                    .accessibilityIdentifier("dictation-off-device")
            }
        }
        .font(Theme.small)
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 4)
    }
}
