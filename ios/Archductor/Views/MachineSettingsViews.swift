import ArchcarKit
import SwiftUI

/// The Settings page's sections, in the desktop's order and under its names.
enum SettingsSection: String, CaseIterable, Identifiable {
    case general = "General"
    case machines = "Machines"
    case agents = "Agents"
    case usage = "Usage"
    case repository = "Repository behavior"
    case advanced = "Advanced"
    var id: String { rawValue }
}

/// A titled card of a settings section.
private struct SettingsCard<Content: View>: View {
    @Environment(\.palette) private var palette
    let title: String
    var detail: String?
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.gap) {
            VStack(alignment: .leading, spacing: ShellMetrics.hair) {
                Text(title)
                    .font(Typeface.bodyStrong)
                    .foregroundStyle(palette.textStrong)
                    .accessibilityAddTraits(.isHeader)
                if let detail { PanelNote(detail) }
            }
            content
        }
        .padding(Metrics.rowInset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .rowGroup()
    }
}

/// A name, a line under it, and something at the trailing edge.
private struct SettingsRow<Trailing: View>: View {
    @Environment(\.palette) private var palette
    let title: String
    let detail: String
    @ViewBuilder let trailing: Trailing

    var body: some View {
        HStack(alignment: .center, spacing: ShellMetrics.gap) {
            VStack(alignment: .leading, spacing: ShellMetrics.hair) {
                Text(title)
                    .font(Typeface.body)
                    .foregroundStyle(palette.text)
                if !detail.isEmpty { PanelNote(detail) }
            }
            Spacer(minLength: ShellMetrics.gap)
            trailing
        }
    }
}

/// Agents: what the machine needs before an agent can work, which agents know
/// Archductor's tools, and the skills installed for them.
struct AgentsSettings: View {
    @Environment(\.palette) private var palette
    let store: MachineSettingsStore

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
            SettingsCard(title: "Readiness", detail: "The tools this machine needs before an agent can work.") {
                if let report = store.readiness {
                    if report.complete { PanelNote("GitHub and at least one coding agent are ready.") }
                    ForEach(report.rows) { row in
                        SettingsRow(
                            title: row.name,
                            detail: "\(row.required ? "Required" : "Optional") · \(row.detail)"
                        ) {
                            TintChip(
                                text: row.stateLabel,
                                kind: row.state == "ready" ? .positive : row.state == "action" ? .warning : .info)
                        }
                    }
                } else {
                    PanelNote(store.errors["readiness"] ?? "Loading…")
                }
                Button(store.isChecking ? "Checking…" : "Check again") {
                    Task { await store.loadAgents(recheck: true) }
                }
                .buttonStyle(QuietButtonStyle())
                .disabled(store.isChecking)
            }
            SettingsCard(title: "Archductor tools for agents") {
                if let clients = store.registrations {
                    ForEach(clients) { client in
                        SettingsRow(title: client.client.capitalized, detail: client.statusLine) {
                            if client.installed {
                                Button(client.registered ? "Remove" : "Register") {
                                    Task {
                                        await store.setRegistered(!client.registered, client: client.client)
                                    }
                                }
                                .buttonStyle(QuietButtonStyle())
                            }
                        }
                    }
                }
                if let error = store.errors["mcp"] {
                    PanelNote(error)
                } else if store.registrations == nil {
                    PanelNote("Loading…")
                }
            }
            SettingsCard(title: "Skills") {
                if let skills = store.skills, !skills.isEmpty {
                    ForEach(skills) { skill in
                        SettingsRow(title: skill.name, detail: skill.description) {
                            Text(skill.providers.joined(separator: ", "))
                                .font(Typeface.micro)
                                .foregroundStyle(palette.textMuted)
                        }
                    }
                } else if store.skills != nil {
                    Text("No skills yet")
                        .font(Typeface.body)
                        .foregroundStyle(palette.text)
                    PanelNote("Skills installed for any agent on this machine show up here.")
                } else {
                    PanelNote(store.errors["skills"] ?? "Loading…")
                }
            }
        }
        .task { await store.loadAgents() }
    }
}

/// Usage: how much of each agent's plan the machine has used, and what happens
/// when it runs out.
struct UsageSettings: View {
    @Environment(\.palette) private var palette
    let store: MachineSettingsStore

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
            PanelNote("How much of each agent's plan this machine has used.")
                .padding(.horizontal, Metrics.rowInset)
            if let providers = store.usage, !providers.isEmpty {
                ForEach(providers) { provider in
                    SettingsCard(
                        title: provider.displayName,
                        detail: provider.headline ?? provider.message ?? provider.plan
                    ) {
                        ForEach(provider.meters, id: \.self) { meter in
                            VStack(alignment: .leading, spacing: ShellMetrics.tight) {
                                SettingsRow(
                                    title: meter.label,
                                    detail: [meter.detail, meter.resetLine()].compactMap { $0 }
                                        .joined(separator: " · ")
                                ) {
                                    Text("\(meter.percentUsed)%")
                                        .font(Typeface.secondaryStrong)
                                        .foregroundStyle(palette.textStrong)
                                }
                                ProgressView(value: Double(min(max(meter.percentUsed, 0), 100)), total: 100)
                                    .tint(meter.percentUsed >= 80 ? palette.warning : palette.accent)
                            }
                        }
                    }
                }
            } else if store.usage != nil {
                SettingsCard(
                    title: "No agents to report on",
                    detail: "Sign in to an agent on this machine to see its plan usage here."
                ) {}
            } else {
                PanelNote(store.errors["usage"] ?? "Loading…")
                    .padding(.horizontal, Metrics.rowInset)
            }
            Button("Check again") { Task { await store.loadUsage(refresh: true) } }
                .buttonStyle(QuietButtonStyle())
            if let alwaysContinue = store.alwaysContinue {
                SettingsCard(
                    title: "When a limit is reached",
                    detail: "When a limit stops a chat, let the agent continue after the reset without asking you. You can still stop each chat from continuing."
                ) {
                    Toggle(
                        "Continue chats after a usage limit",
                        isOn: Binding(
                            get: { alwaysContinue },
                            set: { enabled in Task { await store.setAlwaysContinue(enabled) } }))
                        .font(Typeface.body)
                        .foregroundStyle(palette.text)
                        .tint(palette.accent)
                    if let error = store.errors["continue"] { PanelNote(error) }
                }
            }
        }
        .task { await store.loadAlwaysContinue() }
        .task { await store.loadUsage() }
    }
}

/// Repository behavior: one repository's settings, a layer at a time.
///
/// The desktop lays these out as fields. The phone shows the same settings as
/// the file they are saved in, which is every one of them and nothing more to
/// keep in step.
struct RepositorySettings: View {
    @Environment(\.palette) private var palette
    let store: MachineSettingsStore
    let repositories: [RepositorySummary]
    @State private var repository: String?
    @State private var layer = "repository"
    @State private var text = ""

    private var chosen: String? { repository ?? repositories.first?.name }

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
            if let chosen {
                if repositories.count > 1 {
                    Menu {
                        ForEach(repositories) { item in
                            Button(item.name) { repository = item.name }
                        }
                    } label: {
                        HStack(spacing: ShellMetrics.tight) {
                            Text(chosen)
                            AppIcon.expanded.small
                        }
                    }
                    .buttonStyle(QuietButtonStyle())
                    .accessibilityLabel("Repository")
                }
                SegmentedControl(
                    options: [("repository", "Shared"), ("local", "Only me")],
                    selection: layer,
                    select: { layer = $0 })
                SettingsCard(
                    title: chosen,
                    detail: layer == "repository"
                        ? "Saved in the repository, so everyone who works on it gets them."
                        : "Saved on this machine only. These win over the shared settings."
                ) {
                    if store.settingsText != nil {
                        TextField("", text: $text, axis: .vertical)
                            .lineLimit(6...24)
                            .font(Typeface.monoSmall)
                            .foregroundStyle(palette.codeText)
                            .autocorrectionDisabled()
                            .textInputAutocapitalization(.never)
                            .padding(ShellMetrics.gap)
                            .background(
                                palette.codeSurface,
                                in: RoundedRectangle(cornerRadius: Metrics.radiusMedium, style: .continuous))
                            .accessibilityLabel("Settings file")
                        Button("Save") {
                            Task { _ = await store.saveSettings(repository: chosen, layer: layer, toml: text) }
                        }
                        .buttonStyle(AccentButtonStyle())
                        .disabled(text == store.settingsText)
                    }
                    if let notice = store.settingsNotice { PanelNote(notice) }
                }
                .task(id: "\(chosen)|\(layer)") {
                    await store.loadSettings(repository: chosen, layer: layer)
                    text = store.settingsText ?? ""
                }
            } else {
                PanelNote("No repositories yet").padding(.horizontal, Metrics.rowInset)
            }
        }
    }
}

/// Advanced: updates and repair.
struct AdvancedSettings: View {
    @Environment(\.palette) private var palette
    let store: MachineSettingsStore
    @State private var checking = false

    var body: some View {
        VStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
            SettingsCard(title: "Updates") {
                if let update = store.update {
                    SettingsRow(
                        title: "Version \(update.currentVersion)",
                        detail: update.restartPending
                            ? "An update is installed and waiting for a restart."
                            : update.updateAvailable
                                ? "Version \(update.latestVersion ?? "") is available."
                                : "This machine is up to date."
                    ) { EmptyView() }
                    if let guidance = update.guidance { PanelNote(guidance) }
                    Toggle(
                        "Update automatically",
                        isOn: Binding(
                            get: { update.autoUpdate },
                            set: { enabled in Task { await store.setAutoUpdate(enabled) } }))
                        .font(Typeface.body)
                        .foregroundStyle(palette.text)
                        .tint(palette.accent)
                } else {
                    PanelNote(store.errors["update"] ?? "Loading…")
                }
            }
            SettingsCard(
                title: "Finish interrupted work",
                detail: "Picks up workspace setup, archiving and cleanup that stopped halfway, for example after a crash."
            ) {
                Button(checking ? "Checking…" : "Check now") {
                    Task {
                        checking = true
                        await store.finishInterruptedWork()
                        checking = false
                    }
                }
                .buttonStyle(QuietButtonStyle())
                .disabled(checking)
                if let notice = store.recoveryNotice { PanelNote(notice) }
            }
        }
        .task { await store.loadUpdate() }
    }
}
