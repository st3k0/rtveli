import RtveliKit
import SwiftUI
import VisionKit

/// Signing in: paste an invite link, scan its QR code, or open it (the app takes
/// `rtveli://…` links).
struct ConnectView: View {
    @Environment(WorkspaceStore.self) private var store
    @State private var link = ""
    @State private var scanning = false
    @FocusState private var typing: Bool

    private var connecting: Bool { store.phase == .connecting }

    var body: some View {
        ScrollView {
            VStack(spacing: 20) {
                Image("Logo").resizable().scaledToFit().frame(width: 96, height: 96).accessibilityHidden(true)
                Text(verbatim: "Rtveli").font(Theme.display)
                Text(tr("Open the invite link you were given, or paste it here.")).font(Theme.text).multilineTextAlignment(.center).foregroundStyle(.secondary)

                VStack(spacing: 12) {
                    TextField(tr("Invite link"), text: $link, axis: .vertical)
                        .lineLimit(1...3)
                        .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL).textContentType(.URL)
                        .submitLabel(.go)
                        .focused($typing)
                        .padding(12)
                        .background(Theme.tone, in: RoundedRectangle(cornerRadius: 12))
                        .onChange(of: link) { _, text in
                            // Return signs in; a link has no line breaks of its own.
                            if text.contains("\n") {
                                link = text.replacingOccurrences(of: "\n", with: "")
                                signIn()
                            }
                        }
                        .accessibilityIdentifier("connect-link")

                    if let error = store.signInError {
                        Text(error).font(Theme.text).foregroundStyle(Theme.bad).frame(maxWidth: .infinity, alignment: .leading)
                            .accessibilityIdentifier("connect-error")
                    }

                    Button(action: signIn) {
                        HStack {
                            if connecting { ProgressView().tint(.white) }
                            Text(connecting ? tr("Signing in…") : tr("Sign in")).fontWeight(.semibold)
                        }
                        .frame(maxWidth: .infinity).padding(.vertical, 6)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(connecting || link.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("connect-sign-in")

                    HStack(spacing: 12) {
                        // The system's own paste button: it reads the clipboard without asking first.
                        PasteButton(payloadType: String.self) { pasted in
                            guard let text = pasted.first else { return }
                            Task { @MainActor in link = text.trimmingCharacters(in: .whitespacesAndNewlines) }
                        }
                        .buttonBorderShape(.capsule)
                        if LinkScanner.canScan {
                            Button { scanning = true } label: {
                                Label(tr("Scan a code"), systemImage: "qrcode.viewfinder").frame(maxWidth: .infinity)
                            }
                        }
                    }
                    .buttonStyle(.bordered)
                    .disabled(connecting)
                }

                Text(tr("Rtveli runs your agents on a server or on your computer. This app talks to them from here: an owner there makes your link."))
                    .font(Theme.small).foregroundStyle(.secondary).multilineTextAlignment(.center)
            }
            .padding(24)
            .frame(maxWidth: 440)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .sheet(isPresented: $scanning) {
            NavigationStack {
                LinkScanner { scanned in
                    scanning = false
                    link = scanned
                    signIn()
                }
                .ignoresSafeArea()
                .navigationTitle(tr("Scan the link's code"))
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button(tr("Cancel")) { scanning = false } }
                }
            }
        }
    }

    private func signIn() {
        typing = false
        Task { await store.signIn(link) }
    }
}

/// The camera, looking for a QR code that holds an invite link.
struct LinkScanner: UIViewControllerRepresentable {
    /// Called once, with the first code that reads as a link.
    let found: (String) -> Void

    @MainActor static var canScan: Bool { DataScannerViewController.isSupported && DataScannerViewController.isAvailable }

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(
            recognizedDataTypes: [.barcode(symbologies: [.qr])], qualityLevel: .balanced, isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        try? scanner.startScanning()
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(found: found) }

    @MainActor
    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let found: (String) -> Void
        private var done = false

        init(found: @escaping (String) -> Void) {
            self.found = found
        }

        func dataScanner(_ scanner: DataScannerViewController, didAdd added: [RecognizedItem], allItems: [RecognizedItem]) {
            for item in added {
                guard !done, case .barcode(let code) = item, let text = code.payloadStringValue,
                    (try? InviteLink(parsing: text)) != nil
                else { continue }
                done = true
                scanner.stopScanning()
                found(text)
            }
        }
    }
}
