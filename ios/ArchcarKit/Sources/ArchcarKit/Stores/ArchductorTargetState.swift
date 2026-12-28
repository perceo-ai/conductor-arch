import Foundation

/// What a target chip says about the thing it watches. Mirrors
/// `desktop/src/components/ArchductorChips.tsx`: every state comes from data
/// the client already has, never a guess.
public struct ArchductorTargetState: Equatable, Sendable {
    public enum Tone: Equatable, Sendable { case warn, ok, muted }

    public let tone: Tone
    public let label: String

    public init(tone: Tone, label: String) {
        self.tone = tone
        self.label = label
    }

    /// A watched workspace's state, from its inventory row; nil when the
    /// workspace is not in the inventory (archived, deleted, renamed).
    public static func workspace(_ summary: WorkspaceSummary?) -> ArchductorTargetState {
        guard let summary else { return ArchductorTargetState(tone: .muted, label: "not open") }
        return workspace(awaitingInput: summary.awaitingInput, activeSessions: summary.activeSessions)
    }

    public static func workspace(awaitingInput: Bool, activeSessions: Int) -> ArchductorTargetState {
        if awaitingInput { return ArchductorTargetState(tone: .warn, label: "needs input") }
        if activeSessions > 0 { return ArchductorTargetState(tone: .ok, label: "working") }
        return ArchductorTargetState(tone: .muted, label: "idle")
    }

    /// True when the Archductor asked for a decision, or a workspace it
    /// watches is waiting on a person.
    /// The phone's inventory knows this per workspace, not per chat, so a
    /// single-chat target counts through the workspace it lives in.
    public static func needsInput(
        _ archductor: Archductor, workspace: (String) -> WorkspaceSummary?
    ) -> Bool {
        !archductor.decisions.isEmpty || archductor.targets.contains { target in
            switch target {
            case .workspace(let name):
                return workspace(name)?.awaitingInput == true
            case .chat(let name?, _, _):
                return workspace(name)?.awaitingInput == true
            case .chat, .unknown:
                return false
            }
        }
    }
}

/// The agents an Archductor can run on, and their names. Mirrors the
/// desktop's `archductorAgentChoices` and `agentLabel`.
public enum ArchductorAgents {
    /// Used when the daemon's registry is unavailable or offers nothing.
    public static let fallback: [AgentProvider] = [
        AgentProvider(
            providerKey: "claude", displayName: "Claude", launchable: true, managed: true,
            tier: "full", authGuidance: ""),
        AgentProvider(
            providerKey: "codex", displayName: "Codex", launchable: true, managed: true,
            tier: "full", authGuidance: ""),
    ]

    /// Managed, launchable, non-shell providers; the fallback when none.
    public static func choices(from providers: [AgentProvider]) -> [AgentProvider] {
        let managed = providers.filter { $0.launchable && $0.managed && $0.providerKey != "shell" }
        return managed.isEmpty ? fallback : managed
    }

    /// The preferred provider when it is offered, else Claude, else the first.
    public static func defaultChoice(in choices: [AgentProvider], preferred: String? = nil) -> String {
        if let preferred, choices.contains(where: { $0.providerKey == preferred }) { return preferred }
        if choices.contains(where: { $0.providerKey == "claude" }) { return "claude" }
        return choices.first?.providerKey ?? "claude"
    }

    /// Display name for a provider key ("claude" → "Claude").
    public static func label(_ key: String, providers: [AgentProvider] = []) -> String {
        if let known = providers.first(where: { $0.providerKey == key })?.displayName, !known.isEmpty {
            return known
        }
        if let fallback = fallback.first(where: { $0.providerKey == key })?.displayName { return fallback }
        guard let first = key.first else { return "Agent" }
        return first.uppercased() + key.dropFirst()
    }
}
