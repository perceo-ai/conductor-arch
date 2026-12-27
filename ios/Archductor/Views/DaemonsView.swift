import ArchcarKit
import SwiftUI

struct DaemonsView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.palette) private var palette
    @AppStorage(AppearancePreference.storageKey) private var appearance = AppearancePreference.dark
    @State private var pairing = false
    @State private var section = SettingsSection.machines
    @State private var machine: MachineSettingsStore?
    @State private var suggestions: [TailscalePeer] = []
    @State private var discoveryNote: String?
    @State private var pairingSuggestion: TailscalePeer?

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                // The page's own header, like Dashboard and History: the
                // system's bar sat on top of the sections in landscape.
                PageHeader(title: "Settings", detail: "This phone, and the machine in use")
                PanelTabStrip(items: SettingsSection.allCases, title: \.rawValue, selection: $section)
                BarRule()
                ScrollView {
                    VStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
                        sectionBody
                    }
                    .padding(.horizontal, Metrics.pageInset)
                    .padding(.vertical, ShellMetrics.gap)
                }
                // On this scroll view alone: its bottom margin would reach
                // the tab strip too, and push the tabs up over the heading.
                .archductorScreen()
            }
            .background(palette.bg)
            .toolbar(.hidden, for: .navigationBar)
            .sheet(isPresented: $pairing) { PairDaemonView() }
            .sheet(item: $pairingSuggestion) { PairDaemonView(suggestion: $0) }
            // Re-asked whenever the active daemon or the saved list changes:
            // both decide which peers are worth offering.
            // The connection is part of the key: switching daemons sets the
            // active one before its session connects, and discovery needs it.
            .task(id: "\(model.activeDaemon?.id ?? "")|\(model.saved.count)|\(model.session != nil)") {
                await discover()
            }
            .refreshable { await discover() }
            // A store per machine: what one reports says nothing of the next.
            .task(id: model.session.map(ObjectIdentifier.init)) {
                machine = model.session.map(MachineSettingsStore.init(session:))
            }
        }
    }

    /// General is the phone's own, as the desktop's is the computer's own;
    /// the rest are read from the machine in use.
    @ViewBuilder
    private var sectionBody: some View {
        switch section {
        case .general:
            appearanceSection
        case .machines:
            daemons
            tailnetSection
            securityNote
        case .agents, .usage, .repository, .advanced:
            if let machine {
                MachineSection(
                    section: section, store: machine, repositories: model.workspaces?.repositories ?? [])
            } else {
                PanelNote("Connect to a machine to see its settings.")
                    .padding(.horizontal, Metrics.rowInset)
            }
        }
    }

    private var daemons: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHeading(text: "Machines")
            VStack(spacing: 0) {
                ForEach(model.saved) { daemon in
                    Button {
                        Task { await model.activate(daemon) }
                    } label: {
                        daemonRow(daemon)
                    }
                    .buttonStyle(RowButtonStyle())
                    .contextMenu {
                        Button("Forget", role: .destructive) {
                            Task {
                                try? await model.directory.remove(id: daemon.id)
                                await model.refreshSavedList()
                            }
                        }
                    }
                    RowDivider()
                }
                Button {
                    pairing = true
                } label: {
                    ActionRowLabel(title: "Add machine…", systemImage: "qrcode.viewfinder")
                }
                .buttonStyle(RowButtonStyle())
            }
            .rowGroup()
        }
    }

    /// Archductor daemons on the active daemon's tailnet, offered for pairing.
    @ViewBuilder
    private var tailnetSection: some View {
        if !suggestions.isEmpty || discoveryNote != nil {
            VStack(alignment: .leading, spacing: 8) {
                SectionHeading(text: "On your tailnet")
                if !suggestions.isEmpty {
                    VStack(spacing: 0) {
                        ForEach(suggestions) { peer in
                            Button {
                                pairingSuggestion = peer
                            } label: {
                                machineRow(name: peer.hostName, address: peer.address.description) {
                                    Text("Pair")
                                        .font(Typeface.secondary.weight(.medium))
                                        .foregroundStyle(palette.accent)
                                }
                            }
                            .buttonStyle(RowButtonStyle())
                            if peer.id != suggestions.last?.id { RowDivider() }
                        }
                    }
                    .rowGroup()
                }
                if let discoveryNote {
                    Text(discoveryNote)
                        .font(Typeface.secondary)
                        .foregroundStyle(palette.textMuted)
                        .padding(.horizontal, Metrics.rowInset)
                }
            }
        }
    }

    private func discover() async {
        guard model.session != nil else {
            suggestions = []
            discoveryNote = nil
            return
        }
        do {
            suggestions = try await model.tailscaleSuggestions()
            discoveryNote = nil
        } catch {
            suggestions = []
            discoveryNote = UserFacingMessage.describing(error)
        }
    }

    private func daemonRow(_ daemon: SavedDaemon) -> some View {
        let active = daemon.id == model.activeDaemon?.id
        return machineRow(name: daemon.label, address: daemon.address.description) {
            if active {
                Image(systemName: "checkmark")
                    .font(Typeface.secondary.weight(.semibold))
                    .foregroundStyle(palette.accent)
                    .accessibilityLabel("In use")
            }
        }
    }

    /// The address is shown, not hidden behind the label: pairing with the
    /// wrong machine should be visible now, not discovered later.
    private func machineRow(
        name: String, address: String, @ViewBuilder trailing: () -> some View
    ) -> some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Text(name)
                    .font(Typeface.bodyStrong)
                    .foregroundStyle(palette.textStrong)
                Text(address)
                    .font(Typeface.monoSmall)
                    .foregroundStyle(palette.textMuted)
            }
            .lineLimit(1)
            Spacer(minLength: 6)
            trailing()
        }
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, Metrics.rowPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }

    private var appearanceSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionHeading(text: "Appearance")
            SegmentedControl(
                options: AppearancePreference.allCases.map { ($0, $0.label) },
                selection: appearance,
                select: { appearance = $0 })
        }
    }

    private var securityNote: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: "lock.open.trianglebadge.exclamationmark")
                .foregroundStyle(palette.warning)
            Text(
                "The pairing token travels unencrypted and gives full control of that machine. Only connect over Tailscale, WireGuard, or a network you trust."
            )
            .lineSpacing(2)
            .foregroundStyle(palette.text)
        }
        .font(Typeface.secondary)
        .padding(Metrics.rowInset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            palette.tint(.warning).fill,
            in: RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
    }
}

/// One of the sections read from the machine in use.
private struct MachineSection: View {
    let section: SettingsSection
    let store: MachineSettingsStore
    let repositories: [RepositorySummary]

    var body: some View {
        switch section {
        case .agents: AgentsSettings(store: store)
        case .usage: UsageSettings(store: store)
        case .repository: RepositorySettings(store: store, repositories: repositories)
        default: AdvancedSettings(store: store)
        }
    }
}
