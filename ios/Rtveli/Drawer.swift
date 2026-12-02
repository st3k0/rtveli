import RtveliKit
import SwiftUI

/// A panel that slides in from the leading edge over whatever is shown, which dims and blurs
/// behind it. Opened by a button; closed by a tap beside it or by dragging it away.
struct Drawer<Panel: View, Content: View>: View {
    @Binding var isOpen: Bool
    @ViewBuilder var panel: Panel
    @ViewBuilder var content: Content
    /// How far the panel is dragged shut, in points: never positive.
    @GestureState private var drag: CGFloat = 0

    var body: some View {
        content
            .blur(radius: isOpen ? 5 : 0)
            .accessibilityHidden(isOpen)
            .overlay {
                GeometryReader { box in
                    let width = min(320, box.size.width * 0.84)
                    ZStack(alignment: .leading) {
                        Color.black.opacity(isOpen ? 0.4 * (1 + drag / width) : 0)
                            .ignoresSafeArea()
                            .contentShape(Rectangle())
                            .onTapGesture { isOpen = false }
                            .accessibilityLabel(tr("Close"))
                            .accessibilityAddTraits(.isButton)
                            .accessibilityIdentifier("close-menu")
                        panel
                            .frame(width: width)
                            .frame(maxHeight: .infinity, alignment: .top)
                            .background(Color(uiColor: .systemBackground).ignoresSafeArea())
                            .offset(x: isOpen ? drag : -width - 20)
                    }
                    .gesture(
                        DragGesture(minimumDistance: 12)
                            .updating($drag) { value, drag, _ in drag = min(value.translation.width, 0) }
                            .onEnded { value in
                                if value.translation.width < -width / 3 || value.predictedEndTranslation.width < -width / 2 {
                                    isOpen = false
                                }
                            }
                    )
                }
                .allowsHitTesting(isOpen)
            }
            .animation(.snappy(duration: 0.3), value: isOpen)
            .animation(.snappy(duration: 0.3), value: drag == 0)
    }
}

/// The drawer's own page: where you are, the workspace's parts, and who you are.
struct MenuView: View {
    @Environment(WorkspaceStore.self) private var store
    /// Go somewhere: a sheet, or (nil) back to the chats.
    let go: (Destination?) -> Void

    var body: some View {
        let snapshot = store.snapshot
        VStack(alignment: .leading, spacing: 0) {
            header(snapshot)
            ScrollView {
                VStack(spacing: 2) {
                    row(tr("Chats"), "bubble.left.and.bubble.right", id: "menu-chats", unread: unread(snapshot)) { go(nil) }
                    row(tr("Workflows"), "point.3.connected.trianglepath.dotted", id: "menu-workflows", note: count(snapshot?.workflows.count)) {
                        go(.workflows)
                    }
                    row(tr("Usage"), "chart.bar.xaxis", id: "menu-usage", note: spent) { go(.usage) }
                    row(tr("Members"), "person.2", id: "menu-members", note: count(snapshot?.people.count)) { go(.members) }
                    row(tr("Marketplace"), "storefront", id: "menu-market") { go(.market) }
                    Divider().padding(.vertical, 10).padding(.horizontal, 12)
                    row(tr("Settings"), "slider.horizontal.3", id: "open-settings") { go(.settings) }
                }
                .padding(.horizontal, 8)
            }
            footer(snapshot)
        }
    }

    private func header(_ snapshot: Snapshot?) -> some View {
        HStack(spacing: 14) {
            Image("Logo").resizable().scaledToFit()
                .frame(width: 52, height: 52)
                .clipShape(RoundedRectangle(cornerRadius: 14))
                .overlay(alignment: .bottomTrailing) {
                    Circle().fill(store.offline ? Theme.warn : Theme.ok)
                        .frame(width: 13, height: 13)
                        .overlay(Circle().stroke(Color(uiColor: .systemBackground), lineWidth: 2.5))
                        .offset(x: 3, y: 3)
                }
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text("Rtveli").font(Theme.display)
                Text(place(snapshot)).font(Theme.small).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .padding(.horizontal, 20).padding(.top, 14).padding(.bottom, 22)
    }

    /// "This computer · 2 members", or a server's address in the computer's place.
    private func place(_ snapshot: Snapshot?) -> String {
        let place = snapshot?.desktop == true ? tr("This computer") : store.link?.host
        let people = snapshot.map { trn($0.people.count, "{n} member", "{n} members") }
        return [place, people].compactMap { $0 }.joined(separator: " · ")
    }

    private func unread(_ snapshot: Snapshot?) -> Int {
        snapshot?.channels.reduce(0) { $0 + $1.unread } ?? 0
    }

    private func count(_ count: Int?) -> String? {
        count.flatMap { $0 > 0 ? String($0) : nil }
    }

    /// What the last thirty days cost, or their tokens where nothing is priced: thirty days
    /// whatever period the Usage page was left on.
    private var spent: String? {
        guard let total = store.monthSpend, total.tokens.total > 0 else { return nil }
        return total.costMicros.map { dollars($0) } ?? countLabel(total.tokens.total)
    }

    private func row(
        _ title: String, _ symbol: String, id: String, note: String? = nil, unread: Int = 0, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 16) {
                Image(systemName: symbol).font(.body).frame(width: 26)
                Text(title).font(Theme.text)
                Spacer(minLength: 8)
                if unread > 0 {
                    CountPill(count: unread)
                } else if let note {
                    Text(note).font(Theme.small).monospacedDigit().foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 12).padding(.vertical, 13)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier(id)
    }

    @ViewBuilder private func footer(_ snapshot: Snapshot?) -> some View {
        if let me = snapshot?.me {
            HStack(spacing: 12) {
                PersonFace(id: me.id, name: me.name, size: 40)
                VStack(alignment: .leading, spacing: 1) {
                    Text(me.name).font(Theme.strong).lineLimit(1)
                    Text(me.role == .owner ? tr("Owner") : tr("Member")).font(Theme.small).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 20).padding(.vertical, 12)
            .accessibilityElement(children: .combine)
        }
    }
}
