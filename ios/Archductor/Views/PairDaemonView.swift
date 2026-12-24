import ArchcarKit
import SwiftUI

struct PairDaemonView: View {
    @Environment(\.palette) private var palette
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss

    @State private var label = ""
    @State private var addressText = ""
    @State private var token = ""
    @State private var scanning = false
    @State private var acknowledgedCleartext = false
    @State private var error: String?
    @FocusState private var focusedField: Field?

    private enum Field: Hashable { case label, address, token }

    init() {}

    /// Opened from a Tailscale suggestion: the name and address are known,
    /// only the token (or the pairing code) is still needed.
    init(suggestion: TailscalePeer) {
        _label = State(initialValue: suggestion.hostName)
        _addressText = State(initialValue: suggestion.address.description)
    }

    private var address: DaemonAddress? { DaemonAddress(addressText) }
    private var needsAcknowledgement: Bool { address.map { !$0.isLoopback } ?? false }
    private var canSave: Bool {
        address != nil && !token.isEmpty && (!needsAcknowledgement || acknowledgedCleartext)
    }

    var body: some View {
        NavigationStack {
            ThemedForm {
                Section {
                    Button {
                        scanning = true
                    } label: {
                        Label("Scan pairing code", systemImage: "qrcode.viewfinder")
                    }
                } footer: {
                    Text("Desktop app → Settings → Clients → Show pairing code.")
                }

                Section("Or enter it by hand") {
                    TextField("Name", text: $label)
                        .focused($focusedField, equals: .label)
                    TextField("Address (host or host:port)", text: $addressText)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .keyboardType(.URL)
                        .focused($focusedField, equals: .address)
                    // A plain field, not a secure one. iOS offers to save any
                    // secure field's text as a password, whatever content type
                    // it is given, and that would put a daemon token in the
                    // iCloud-synced keychain: the opposite of the device-only
                    // storage the app uses for it. The desktop shows the
                    // pairing code in the clear as well.
                    TextField("Token", text: $token)
                        .focused($focusedField, equals: .token)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(Typeface.code)
                        .textContentType(.oneTimeCode)
                }

                if needsAcknowledgement {
                    Section {
                        // Short label, long explanation in the footer: a toggle
                        // whose label is three lines of warning is hard to read
                        // and hard to hit.
                        Toggle("I understand the risk", isOn: $acknowledgedCleartext)
                            .accessibilityIdentifier("cleartext-acknowledgement")
                    } footer: {
                        Text("This token is sent unencrypted. Anyone who can reach \(address?.description ?? "this address") can run commands on that machine. Use Tailscale, WireGuard, or a network you trust.")
                    }
                }

                if let error {
                    Section {
                        Text(error)
                            .foregroundStyle(palette.danger)
                            .font(Typeface.secondary)
                    }
                }
            }
            .navigationTitle("Pair daemon")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") { Task { await save() } }
                        .disabled(!canSave)
                }
                // A URL keyboard has no return key that dismisses, and the
                // acknowledgement sits below the fields — without this there is
                // no way to reach it once the keyboard is up.
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button("Done") { focusedField = nil }
                        .accessibilityIdentifier("dismiss-keyboard")
                }
            }
            .sheet(isPresented: $scanning) {
                NavigationStack {
                    QRScannerView { scanned in
                        scanning = false
                        apply(scanned)
                    }
                    .ignoresSafeArea()
                    .navigationTitle("Scan pairing code")
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button("Cancel") { scanning = false }
                        }
                    }
                }
            }
        }
    }

    private func apply(_ scanned: String) {
        do {
            let payload = try PairingPayload.decode(scanned)
            label = payload.label
            addressText = payload.address.description
            token = payload.token
            error = nil
        } catch PairingError.unsupportedVersion(let version) {
            error = "That code is version \(version); this app understands version \(PairingPayload.currentVersion). Update the app."
        } catch _ {
            // Named so the implicit `error` binding does not shadow the state
            // property this is trying to write.
            error = "That does not look like an Archductor pairing code."
        }

    }

    private func save() async {
        guard let address else { return }
        do {
            let daemon = try await model.directory.add(label: label, address: address, token: token)
            await model.refreshSavedList()
            dismiss()
            await model.activate(daemon)
        } catch let failure {
            error = UserFacingMessage.pairingSaveFailureMessage(for: failure)
        }
    }
}
