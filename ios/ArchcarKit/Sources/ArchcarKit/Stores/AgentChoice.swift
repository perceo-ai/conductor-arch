import Foundation

/// An agent and the model it runs, picked together as on the desktop.
public struct AgentChoice: Hashable, Sendable {
    /// The agent's key in the daemon's registry.
    public let agent: String
    /// Nil for an agent with no choice of model.
    public let model: String?

    public init(agent: String, model: String?) {
        self.agent = agent
        self.model = model
    }

    /// What a form sends: the pair picked in it, else the one this phone used
    /// last, else the first agent the machine offers on its default model.
    public static func resolve(
        picked: AgentChoice?, remembered: AgentChoice?, in providers: [AgentProvider]
    ) -> AgentChoice? {
        for choice in [picked, remembered].compactMap({ $0 })
        where providers.contains(where: { $0.providerKey == choice.agent }) {
            let models = AgentModels.models(for: choice.agent)
            if let model = choice.model, models.contains(model) { return choice }
            // No model, or one this build no longer offers.
            return AgentChoice(agent: choice.agent, model: models.first)
        }
        return providers.first.map {
            AgentChoice(agent: $0.providerKey, model: AgentModels.models(for: $0.providerKey).first)
        }
    }

    /// "Claude Code · Claude Opus 5.5", or the agent alone.
    public func label(in providers: [AgentProvider]) -> String {
        let name = providers.first { $0.providerKey == agent }?.displayName ?? agent.capitalized
        return model.map { "\(name) · \(AgentModels.label($0))" } ?? name
    }

    /// As kept in the phone's preferences: `agent` or `agent/model`.
    public var stored: String { model.map { "\(agent)/\($0)" } ?? agent }

    public init?(stored: String) {
        let parts = stored.split(separator: "/", maxSplits: 1).map(String.init)
        guard let agent = parts.first else { return nil }
        self.init(agent: agent, model: parts.count > 1 ? parts[1] : nil)
    }
}
