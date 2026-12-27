import ArchcarKit
import SwiftUI

/// The agents a form offers and the one picked, with the last pick kept on
/// this phone.
@MainActor
@Observable
final class AgentPick {
    private static let storageKey = "archductor.newChat.agent"

    /// Nil until the machine has answered.
    private(set) var providers: [AgentProvider]?
    private var picked: AgentChoice?
    private let remembered = UserDefaults.standard.string(forKey: AgentPick.storageKey)
        .flatMap(AgentChoice.init(stored:))

    var choice: AgentChoice? {
        AgentChoice.resolve(picked: picked, remembered: remembered, in: providers ?? [])
    }

    var label: String? { choice?.label(in: providers ?? []) }

    /// A task sent before the agents are known would go to nobody.
    func loading(for source: NewWorkspaceForm.Source) -> Bool { source == .prompt && providers == nil }

    func load(from session: DaemonSession?) async {
        guard providers == nil, let session else { return }
        providers = await AgentProviderCatalog.launchable(session: session)
    }

    func pick(_ choice: AgentChoice) { picked = choice }

    func remember(_ choice: AgentChoice) {
        UserDefaults.standard.set(choice.stored, forKey: Self.storageKey)
    }
}

/// The desktop's one "Agent and model" choice: picking a model picks its
/// agent. Each agent's models are a submenu, since all of them in one list
/// is more than a phone's screen.
struct AgentModelField: View {
    @Environment(\.palette) private var palette
    let agents: AgentPick

    var body: some View {
        LabeledField(label: "Agent and model") {
            if let providers = agents.providers {
                Menu {
                    ForEach(providers) { provider in
                        let models = AgentModels.models(for: provider.providerKey)
                        if models.isEmpty {
                            item(provider.displayName, AgentChoice(agent: provider.providerKey, model: nil))
                        } else {
                            Menu(provider.displayName) {
                                ForEach(models, id: \.self) { model in
                                    item(
                                        AgentModels.label(model),
                                        AgentChoice(agent: provider.providerKey, model: model))
                                }
                            }
                        }
                    }
                } label: {
                    HStack(spacing: ShellMetrics.gap) {
                        Text(agents.label ?? "Choose an agent").lineLimit(1)
                        Spacer(minLength: 0)
                        AppIcon.expanded.small.foregroundStyle(palette.textMuted)
                    }
                    .contentShape(Rectangle())
                }
                .accessibilityLabel("Agent and model: \(agents.label ?? "none")")
                .accessibilityIdentifier("agent-and-model")
            } else {
                Text("Loading agents…").foregroundStyle(palette.textMuted)
            }
        }
    }

    private func item(_ title: String, _ choice: AgentChoice) -> some View {
        Button {
            agents.pick(choice)
        } label: {
            if choice == agents.choice {
                Label(title, systemImage: AppIcon.menuCheck)
            } else {
                Text(title)
            }
        }
    }
}

/// A field as the desktop's dialogs draw one: its name, the control in a
/// bordered box, and a line of help.
struct LabeledField<Control: View>: View {
    @Environment(\.palette) private var palette
    let label: String
    var help: String?
    @ViewBuilder let control: Control

    var body: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.tight) {
            Text(label)
                .font(Typeface.secondaryStrong)
                .foregroundStyle(palette.textMuted)
            control
                .textFieldStyle(.plain)
                .font(Typeface.body)
                .foregroundStyle(palette.textStrong)
                .padding(.horizontal, Metrics.rowInset)
                .padding(.vertical, ShellMetrics.gap)
                .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
                .panel(fill: \.raised, radius: Metrics.radiusMedium)
            if let help {
                Text(help)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}
