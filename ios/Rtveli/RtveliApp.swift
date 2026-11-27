import RtveliKit
import SwiftUI
@preconcurrency import UserNotifications

/// Rtveli for iPhone and iPad: a client of a running Rtveli, on a server or a computer nearby.
/// Views here read the store and call its actions; everything else lives in RtveliKit.
@main
struct RtveliApp: App {
    @State private var store = WorkspaceStore()
    @Environment(\.scenePhase) private var scenePhase
    @AppStorage(Preference.language) private var language = ""
    @AppStorage(Preference.accent) private var accent = Accent.grape.rawValue

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(store)
                // Prominent buttons and system controls take the accent's fill, white reads on it.
                .tint((Accent(rawValue: accent) ?? .grape).fill)
                .onOpenURL { url in
                    // An invite link under the app's own scheme: rtveli://host/#token=…
                    Task { await store.signIn(url.absoluteString) }
                }
                .task {
                    Notifier.shared.open = { channel, thread in
                        store.open(channel)
                        // A thread's news opens the thread, over its chat.
                        if let thread { store.openThread(thread) }
                    }
                    store.onAlert = { alert in Notifier.shared.show(alert) }
                    store.isLooking = scenePhase == .active
                    await store.setLanguage(chosen: language.isEmpty ? nil : language, system: Locale.preferredLanguages)
                    store.start()
                }
                .onChange(of: scenePhase) { _, phase in
                    store.isLooking = phase == .active
                    if phase == .active {
                        Notifier.shared.stopLingering()
                        store.refreshSoon()
                    }
                    if phase == .background {
                        // What's being written is kept, to find again if iOS closes the app.
                        store.keepDrafts()
                        Notifier.shared.lingerInBackground()
                    }
                }
                .onChange(of: language) { _, chosen in
                    Task { await store.setLanguage(chosen: chosen.isEmpty ? nil : chosen, system: Locale.preferredLanguages) }
                }
        }
    }
}

/// What the app remembers on this phone, by its key.
enum Preference {
    /// The language chosen in Settings; empty for the phone's own.
    static let language = "language"
    /// Whether to notify while the app is in the background.
    static let notify = "notify"
    /// The accent chosen in Settings (`Accent`'s raw value); grape when unset.
    static let accent = "accent"
}

/// Signing in, or the workspace.
struct RootView: View {
    @Environment(WorkspaceStore.self) private var store

    var body: some View {
        Group {
            switch store.phase {
            case .signedOut, .connecting: ConnectView()
            case .ready: WorkspaceView()
            }
        }
        // Every word is looked up as it's drawn: a new language draws everything again.
        .id(store.languageID)
        .animation(.default, value: store.phase)
    }
}

/// Notifications while the app is in the background: an agent asking, a workflow waiting, a
/// reply once its turn is over. They come only while the app still runs, which iOS allows for
/// a short while after it leaves the screen; the server has no way to reach a phone that sleeps.
@MainActor
final class Notifier: NSObject, UNUserNotificationCenterDelegate {
    static let shared = Notifier()

    /// Opens a chat, or a thread over it, when its notification is pressed.
    var open: ((ChannelID, ThreadID?) -> Void)?

    override private init() {
        super.init()
        UNUserNotificationCenter.current().delegate = self
    }

    /// Ask the person to allow notifications. False when they said no.
    func allow() async -> Bool {
        (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) ?? false
    }

    func show(_ alert: RtveliKit.Alert) {
        guard UserDefaults.standard.bool(forKey: Preference.notify) else { return }
        let content = UNMutableNotificationContent()
        content.title = alert.title
        content.body = alert.body
        content.sound = .default
        content.userInfo = alert.thread.map { ["channel": alert.channel, "thread": $0] } ?? ["channel": alert.channel]
        // One per chat: the latest replaces the one before.
        let request = UNNotificationRequest(identifier: "rtveli-\(alert.channel)", content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request)
    }

    private var lingering = UIBackgroundTaskIdentifier.invalid

    /// Keep following the server for as long as iOS lets an app that left the screen.
    func lingerInBackground() {
        stopLingering()
        lingering = UIApplication.shared.beginBackgroundTask { [weak self] in
            MainActor.assumeIsolated { self?.stopLingering() }
        }
    }

    func stopLingering() {
        guard lingering != .invalid else { return }
        UIApplication.shared.endBackgroundTask(lingering)
        lingering = .invalid
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let info = response.notification.request.content.userInfo
        guard let channel = info["channel"] as? ChannelID else { return }
        let thread = info["thread"] as? ThreadID
        await MainActor.run { Notifier.shared.open?(channel, thread) }
    }

    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        // In front, the chat itself shows what happened.
        []
    }
}
