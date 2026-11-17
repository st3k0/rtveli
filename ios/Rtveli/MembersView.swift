import RtveliKit
import SwiftUI

/// The people of the workspace, and which of them you are.
struct MembersView: View {
    @Environment(WorkspaceStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let snapshot = store.snapshot
        let people = snapshot?.people ?? []
        NavigationStack {
            List(people) { person in
                HStack(spacing: 12) {
                    PersonFace(id: person.id, name: person.name, size: 36)
                    Text(person.name).font(Theme.text)
                    if person.id == snapshot?.me?.id {
                        Text(tr("You")).font(Theme.smallStrong).foregroundStyle(.secondary)
                            .padding(.horizontal, 7).padding(.vertical, 2)
                            .background(Theme.tone, in: Capsule())
                    }
                    Spacer(minLength: 8)
                    Text(person.role == .owner ? tr("Owner") : tr("Member")).font(Theme.text).foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
            }
            .overlay {
                if people.isEmpty { ContentUnavailableView(tr("Nothing here."), systemImage: "person.2") }
            }
            .navigationTitle(tr("Members"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button(tr("Done")) { dismiss() } }
            }
        }
    }
}
