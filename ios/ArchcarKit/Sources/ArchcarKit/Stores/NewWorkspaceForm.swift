import Foundation

/// The first message of a new workspace, and who gets it.
public struct FirstMessage: Equatable, Sendable {
    public let text: String
    public let agent: AgentChoice

    public init(text: String, agent: AgentChoice) {
        self.text = text
        self.agent = agent
    }
}

/// What the new-workspace screen holds: the desktop dialog's four sources,
/// their fields, and what pressing the button will make. The words are the
/// desktop's (`strings/dialogs.rs`).
public struct NewWorkspaceForm: Equatable, Sendable {
    public enum Source: String, CaseIterable, Identifiable, Sendable {
        case prompt, branch, github, linear
        public var id: String { rawValue }

        public var name: String {
            switch self {
            case .prompt: "Prompt"
            case .branch: "Branch"
            case .github: "GitHub"
            case .linear: "Linear"
            }
        }

        public var detail: String {
            switch self {
            case .prompt: "Describe the task and let the agent name the workspace."
            case .branch: "Name the workspace and choose the branch it starts from."
            case .github: "Start from an open issue or pull request."
            case .linear: "Start from a Linear issue."
            }
        }

        /// Whether the source is known to work. Nothing tells the phone about
        /// the machine's GitHub or Linear sign-in before a create is tried.
        public var isReady: Bool { self == .prompt || self == .branch }

        /// The desktop's button says "Start workspace"; beside a title that
        /// already says "New workspace", an upright phone has room for the verb.
        public var submitLabel: String { self == .prompt ? "Start" : "Create" }
    }

    public enum Work: String, CaseIterable, Sendable {
        case issue = "Issue"
        case pullRequest = "Pull request"
    }

    public struct SummaryRow: Equatable, Sendable {
        public let label: String
        public let value: String
    }

    public var source: Source = .prompt
    public var task = ""
    public var name = ""
    public var branch = ""
    public var base = ""
    public var work: Work = .issue
    public var number = ""
    public var issue = ""

    public init() {}

    private static func trimmed(_ text: String) -> String {
        text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// The issue or pull request typed: "12" or "#12".
    private var workNumber: Int? {
        let typed = Self.trimmed(number)
        guard let value = Int(typed.hasPrefix("#") ? String(typed.dropFirst()) : typed), value > 0
        else { return nil }
        return value
    }

    /// What to ask the daemon for; nil while the source is missing something.
    public var request: WorkspacesStore.CreateRequest? {
        switch source {
        case .prompt:
            // Blank, so the daemon picks a codename and the agent renames
            // both from its first reply.
            return .branch(name: "", branch: "", baseRef: nil)
        case .branch:
            let base = Self.trimmed(base)
            return .branch(
                name: Self.trimmed(name), branch: Self.trimmed(branch), baseRef: base.isEmpty ? nil : base)
        case .github:
            guard let workNumber else { return nil }
            return work == .issue ? .issue(number: workNumber) : .pullRequest(number: workNumber)
        case .linear:
            let issue = Self.trimmed(issue)
            return issue.isEmpty ? nil : .linear(id: issue)
        }
    }

    public func firstMessage(to agent: AgentChoice?) -> FirstMessage? {
        let text = Self.trimmed(task)
        guard source == .prompt, !text.isEmpty, let agent else { return nil }
        return FirstMessage(text: text, agent: agent)
    }

    public func summary(agent: String?) -> [SummaryRow] {
        func orNamed(_ text: String) -> String {
            let text = Self.trimmed(text)
            return text.isEmpty ? "Named for you" : text
        }
        switch source {
        case .prompt:
            let sent = Self.trimmed(task).isEmpty ? nil : agent.map { "Sent to \($0)" }
            return [
                SummaryRow(label: "Workspace", value: "Named for you"),
                SummaryRow(label: "First message", value: sent ?? "None"),
            ]
        case .branch:
            let base = Self.trimmed(base)
            return [
                SummaryRow(label: "Workspace", value: orNamed(name)),
                SummaryRow(label: "Branch", value: orNamed(branch)),
                SummaryRow(
                    label: "Base",
                    value: base.isEmpty ? "The default branch, fetched from the remote" : base),
            ]
        case .github:
            return [SummaryRow(
                label: "From", value: workNumber.map { "\(work.rawValue) #\($0)" } ?? "Nothing selected yet")]
        case .linear:
            let issue = Self.trimmed(issue)
            return [SummaryRow(label: "From", value: issue.isEmpty ? "Nothing selected yet" : issue)]
        }
    }
}
