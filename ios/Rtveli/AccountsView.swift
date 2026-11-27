import RtveliKit
import SwiftUI

/// Settings → Accounts: each provider's own sign-in, then the accounts added to it, in the order
/// agents use them, each with where it stands and how much of its plan is used. Owners remove
/// accounts (swipe) and reorder them (Edit); adding and editing one are on the desktop app and the
/// web client. Members see the list without controls.
struct AccountsView: View {
    @Environment(WorkspaceStore.self) private var store
    @State private var removing: AccountState?

    var body: some View {
        let snapshot = store.snapshot
        let owner = snapshot?.isOwner == true
        let kinds = snapshot?.shownAccountKinds ?? []
        List {
            Section {
                EmptyView()
            } footer: {
                VStack(alignment: .leading, spacing: 4) {
                    if owner {
                        Text(tr("Agents use the first account in the list that hasn't reached its plan's limit. When one does, they carry on with the next one, on the same provider."))
                        Text(tr("Add accounts and change how they sign in on the desktop app or the web."))
                    } else {
                        Text(tr("Agents use the first of the server's accounts that hasn't reached its plan's limit. Owners add accounts and choose their order."))
                    }
                }
                .accessibilityIdentifier("accounts-intro")
            }
            if let snapshot {
                ForEach(kinds, id: \.self) { kind in
                    let list = snapshot.accounts(of: kind)
                    Section {
                        ownRow(kind, snapshot)
                        ForEach(list) { state in row(state, list: list, snapshot: snapshot, owner: owner) }
                            .onMove(perform: owner ? { move(list, from: $0, to: $1) } : nil)
                    } header: {
                        Label { Text(providerName(kind)) } icon: { ProviderMark(kind: kind, size: 14) }
                            .accessibilityIdentifier("accounts-kind-\(kind)")
                    } footer: {
                        if owner, list.isEmpty {
                            Text(trf("Have a second {provider} plan? Add it, and agents carry on with it when this one reaches its limit.", ["provider": providerName(kind)]))
                                .accessibilityIdentifier("accounts-none-\(kind)")
                        }
                    }
                }
            }
        }
        .listStyle(.insetGrouped)
        .navigationTitle(tr("Accounts"))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            if owner, !(snapshot?.accounts.isEmpty ?? true) {
                ToolbarItem(placement: .primaryAction) { EditButton().accessibilityIdentifier("accounts-edit") }
            }
        }
        .confirmationDialog(
            trf("Remove “{name}”?", ["name": removing?.account.name ?? ""]),
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible, presenting: removing
        ) { state in
            Button(tr("Remove"), role: .destructive) {
                Task { await store.run(.removeAccount(id: state.id)) }
            }
            .accessibilityIdentifier("account-remove-\(state.id)")
        } message: { state in
            Text(state.inUse ? tr("Agents working on it move to the next account now.") : tr("Agents on it move to the next account."))
        }
    }

    /// The provider's own sign-in: always first, and neither removable nor movable.
    private func ownRow(_ kind: String, _ snapshot: Snapshot) -> some View {
        let own = snapshot.ownSignIn(kind)
        return AccountRow(
            kind: kind, name: snapshot.ownSignInName, line: Accounts.ownSignInLine(kind), warn: false,
            standing: Accounts.standing(limitedUntil: own?.limitedUntil, inUse: own?.inUse ?? false),
            plan: snapshot.plan(kind, account: nil)
        )
        .moveDisabled(true)
        .accessibilityIdentifier("account-own-\(kind)")
    }

    @ViewBuilder
    private func row(_ state: AccountState, list: [AccountState], snapshot: Snapshot, owner: Bool) -> some View {
        let how = Accounts.signIn(state.account, in: snapshot)
        let account = AccountRow(
            kind: state.account.kind, name: state.account.name, line: how.words, warn: how.warn,
            standing: Accounts.standing(limitedUntil: state.limitedUntil, inUse: state.inUse),
            plan: snapshot.plan(state.account.kind, account: state.id)
        )
        .accessibilityIdentifier("account-\(state.id)")
        if owner {
            account
                .swipeActions {
                    Button { removing = state } label: { Label(tr("Remove"), systemImage: "trash") }
                        .tint(Theme.bad)
                }
                .contextMenu {
                    if let to = Accounts.place(of: state.id, up: true, in: list) {
                        Button { Task { await store.run(.moveAccount(id: state.id, to: to)) } } label: {
                            Label(tr("Move up"), systemImage: "arrow.up")
                        }
                    }
                    if let to = Accounts.place(of: state.id, up: false, in: list) {
                        Button { Task { await store.run(.moveAccount(id: state.id, to: to)) } } label: {
                            Label(tr("Move down"), systemImage: "arrow.down")
                        }
                    }
                    Button(role: .destructive) { removing = state } label: { Label(tr("Remove"), systemImage: "trash") }
                }
        } else {
            account.moveDisabled(true)
        }
    }

    private func move(_ list: [AccountState], from source: IndexSet, to destination: Int) {
        guard let (from, to) = Accounts.place(from: source, to: destination) else { return }
        let id = list[from].id
        Task { await store.run(.moveAccount(id: id, to: to)) }
    }
}

/// One account: the provider's mark in a ring of how much of its plan is left, its name and where
/// it stands, how it signs in, and its plan's windows once it has said.
private struct AccountRow: View {
    let kind: String
    let name: String
    let line: String
    let warn: Bool
    let standing: Accounts.Standing
    let plan: ProviderUsage?

    var body: some View {
        HStack(spacing: 12) {
            PlanRing(usage: plan ?? ProviderUsage(kind: kind, windows: []), size: 30)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    Text(name).font(Theme.strong).foregroundStyle(Theme.ink).lineLimit(1)
                    if let words = Accounts.words(standing) {
                        let limited = if case .limited = standing { true } else { false }
                        HStack(spacing: 5) {
                            Circle().fill(limited ? Theme.warn : Theme.ok).frame(width: 7, height: 7)
                            Text(words).font(Theme.small).foregroundStyle(limited ? Theme.warn : Theme.muted).lineLimit(1)
                        }
                    }
                }
                if warn {
                    Label(line, systemImage: "exclamationmark.circle").font(Theme.small).foregroundStyle(Theme.warn)
                } else {
                    Text(line).font(Theme.small).foregroundStyle(Theme.muted).lineLimit(1).truncationMode(.middle)
                }
                if let usage = Accounts.planLine(plan) {
                    Text(usage).font(Theme.small).foregroundStyle(Theme.ink).lineLimit(2)
                }
            }
        }
        .accessibilityElement(children: .combine)
    }
}
