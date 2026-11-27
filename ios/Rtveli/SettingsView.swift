import RtveliKit
import SwiftUI
import UserNotifications

/// Settings: who you are and where, the language, notifications, help, and signing out.
struct SettingsView: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @AppStorage(Preference.language) private var language = ""
    @AppStorage(Preference.notify) private var notify = false
    @AppStorage(Preference.accent) private var accent = Accent.grape.rawValue
    @State private var blocked = false
    @State private var confirming = false

    private var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    }

    var body: some View {
        NavigationStack {
            Form {
                Section(tr("Workspace")) {
                    if let me = store.snapshot?.me {
                        LabeledContent(tr("Signed in as")) {
                            Text(me.name + " · " + (me.role == .owner ? tr("owner") : tr("member")))
                        }
                    }
                    if let link = store.link {
                        LabeledContent(tr("Address")) { Text(link.host).textSelection(.enabled) }
                        if !link.isSecure {
                            Label(tr("This connection isn't encrypted. Use it only on a network you trust."), systemImage: "lock.open")
                                .font(Theme.small).foregroundStyle(.secondary)
                        }
                    }
                }

                if let snapshot = store.snapshot, snapshot.isOwner {
                    let unreadable = snapshot.secrets.filter(\.unreadable).count
                    Section {
                        NavigationLink {
                            SecretsView()
                        } label: {
                            LabeledContent {
                                if unreadable > 0 {
                                    Label(String(unreadable), systemImage: "exclamationmark.circle").foregroundStyle(Theme.warn)
                                        .accessibilityLabel(
                                            trn(unreadable, "{count} secret needs setting again.", "{count} secrets need setting again.", ["count": String(unreadable)]))
                                } else if !snapshot.secrets.isEmpty {
                                    Text(String(snapshot.secrets.count))
                                }
                            } label: {
                                Label(tr("Secrets"), systemImage: "key")
                            }
                        }
                        .accessibilityIdentifier("settings-secrets")
                    } footer: {
                        Text(tr("API keys and tokens your agents use, kept encrypted on the server."))
                    }
                }

                if let snapshot = store.snapshot, !snapshot.shownAccountKinds.isEmpty {
                    let limited = snapshot.accounts.contains { $0.limitedUntil != nil } || snapshot.ownSignIns.contains { $0.limitedUntil != nil }
                    Section {
                        NavigationLink {
                            AccountsView()
                        } label: {
                            LabeledContent {
                                if limited {
                                    Image(systemName: "exclamationmark.circle").foregroundStyle(Theme.warn)
                                        .accessibilityLabel(tr("An account reached its plan's limit."))
                                } else if !snapshot.accounts.isEmpty {
                                    Text(String(snapshot.accounts.count))
                                }
                            } label: {
                                Label(tr("Accounts"), systemImage: "person.2")
                            }
                        }
                        .accessibilityIdentifier("settings-accounts")
                    } footer: {
                        Text(tr("More than one account on a provider: agents move to the next when one reaches its plan's limit."))
                    }
                }

                Section {
                    Picker(tr("Accent"), selection: $accent) {
                        ForEach(Accent.allCases) { choice in
                            Label { Text(choice.label) } icon: { Image(systemName: "circle.fill").foregroundStyle(choice.fill) }
                                .tag(choice.rawValue)
                        }
                    }
                    .accessibilityIdentifier("accent")
                } footer: {
                    Text(tr("The colour of buttons, links and what's chosen."))
                }

                Section {
                    Picker(tr("Language"), selection: $language) {
                        Text(tr("As the phone is")).tag("")
                        ForEach(store.languages) { Text($0.name).tag($0.id) }
                    }
                } footer: {
                    if store.languages.count < 2 { Text(tr("Rtveli is in English for now.")) }
                }

                Section {
                    Toggle(tr("Notifications"), isOn: $notify)
                        .onChange(of: notify) { _, on in
                            guard on else { return }
                            Task {
                                // Asked for once; after a no, only the phone's Settings can change it.
                                if await Notifier.shared.allow() {
                                    blocked = false
                                } else {
                                    notify = false
                                    blocked = true
                                }
                            }
                        }
                } footer: {
                    Text(
                        blocked
                            ? tr("Notifications are off for Rtveli in the phone's Settings. Allow them there first.")
                            : tr("You're told when an agent asks, a workflow waits for approval, or an agent replies or fails. Only while Rtveli is open, or for a short while after you leave it: a server can't wake a phone yet."))
                }

                Section {
                    if let docs = Help.docsURL {
                        Link(destination: docs) { Label(tr("Documentation"), systemImage: "book") }
                            .accessibilityIdentifier("help-docs")
                    }
                    if let issue = Help.issueURL(version: version, system: UIDevice.current.systemName + " " + UIDevice.current.systemVersion) {
                        Link(destination: issue) { Label(tr("Report a problem"), systemImage: "ladybug") }
                            .accessibilityIdentifier("help-report")
                    }
                    NavigationLink { WhatsNewView() } label: { Label(tr("What's new"), systemImage: "gift") }
                        .accessibilityIdentifier("help-whats-new")
                } header: {
                    Text(tr("Help"))
                } footer: {
                    Text(tr("Provider and app marks from Simple Icons (CC0), and Playwright's logo (© Microsoft, from playwright.dev, CC BY 4.0, cropped); they are their owners' trademarks."))
                }

                Section {
                    Button(tr("Sign out"), role: .destructive) { confirming = true }
                        .accessibilityIdentifier("sign-out")
                } footer: {
                    Text(trf("Rtveli {version}", ["version": version]))
                }
            }
            .navigationTitle(tr("Settings"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(tr("Done")) { dismiss() } }
            }
            .confirmationDialog(tr("Sign out of this workspace?"), isPresented: $confirming, titleVisibility: .visible) {
                Button(tr("Sign out"), role: .destructive) {
                    dismiss()
                    store.signOut()
                }
            } message: {
                Text(tr("This phone forgets the link. Open it again to come back."))
            }
        }
    }
}

/// What changed lately, newest first: the same page the other clients show, from the server.
private struct WhatsNewView: View {
    @Environment(WorkspaceStore.self) private var store

    var body: some View {
        ScrollView {
            if let text = store.whatsNew {
                MarkdownView(text: text, streaming: false)
                    .padding(16)
                    .accessibilityIdentifier("whats-new")
            }
        }
        .overlay { if store.whatsNew == nil { ProgressView() } }
        .background(Theme.card)
        .navigationTitle(tr("What's new"))
        .navigationBarTitleDisplayMode(.inline)
        .task { await store.loadWhatsNew() }
    }
}
