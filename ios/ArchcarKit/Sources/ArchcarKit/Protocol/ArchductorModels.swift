import Foundation

/// What an Archductor watches. The daemon may be newer than the app, so a kind
/// this build has never heard of decodes to `.unknown` rather than failing the
/// whole list.
public enum ArchductorTarget: Decodable, Equatable, Sendable, Hashable {
    case workspace(name: String)
    /// `title` is absent when the daemon could not resolve the thread.
    case chat(workspace: String?, threadID: Int64, title: String?)
    case unknown(kind: String)

    private enum CodingKeys: String, CodingKey {
        case kind, workspace, title
        case threadID = "thread_id"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "workspace":
            self = .workspace(name: try c.decode(String.self, forKey: .workspace))
        case "chat":
            self = .chat(
                workspace: try c.decodeIfPresent(String.self, forKey: .workspace),
                threadID: try c.decode(Int64.self, forKey: .threadID),
                title: try c.decodeIfPresent(String.self, forKey: .title))
        default:
            self = .unknown(kind: kind)
        }
    }
}

/// What a client sends to say what an Archductor should watch.
public enum ArchductorTargetSpec: Encodable, Equatable, Sendable {
    case workspace(String)
    case chat(threadID: Int64)

    private enum CodingKeys: String, CodingKey {
        case kind, workspace
        case threadID = "thread_id"
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .workspace(let name):
            try c.encode("workspace", forKey: .kind)
            try c.encode(name, forKey: .workspace)
        case .chat(let threadID):
            try c.encode("chat", forKey: .kind)
            try c.encode(threadID, forKey: .threadID)
        }
    }
}

/// Something an Archductor asks the person to decide.
public struct ArchductorDecision: Decodable, Equatable, Sendable, Identifiable, Hashable {
    public let id: Int64
    public let question: String
    public let detail: String?
    /// Answers to choose from. The person can always write their own.
    public let options: [String]

    public init(id: Int64, question: String, detail: String? = nil, options: [String] = []) {
        self.id = id
        self.question = question
        self.detail = detail
        self.options = options
    }

    private enum CodingKeys: String, CodingKey {
        case id, question, detail, options
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        question = try c.decode(String.self, forKey: .question)
        detail = try c.decodeIfPresent(String.self, forKey: .detail)
        options = try c.decodeIfPresent([String].self, forKey: .options) ?? []
    }
}

/// What the person does with a decision.
public enum DecisionReply: Encodable, Equatable, Sendable {
    case answer(String)
    /// Leaves the decision open.
    case comment(String)
    case ignore

    private enum CodingKeys: String, CodingKey {
        case kind, text
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .answer(let text):
            try c.encode("answer", forKey: .kind)
            try c.encode(text, forKey: .text)
        case .comment(let text):
            try c.encode("comment", forKey: .kind)
            try c.encode(text, forKey: .text)
        case .ignore:
            try c.encode("ignore", forKey: .kind)
        }
    }
}

/// A manager chat that belongs to no workspace.
///
/// Its chat is an ordinary thread living in a hidden workspace named by
/// `workspace` (e.g. `@archductors`), so opening it is the usual
/// `ChatStore(session:, workspace: archductor.workspace)` +
/// `select(threadID: archductor.threadID)`. That workspace is never in the
/// inventory.
public struct Archductor: Decodable, Equatable, Sendable, Identifiable, Hashable {
    /// The hidden workspace every Archductor's chat lives in. An internal
    /// name, never shown to a person.
    public static let homeWorkspace = "@archductors"

    public let id: Int64
    public let threadID: Int64
    public let name: String
    public let provider: String
    public let workspace: String
    public let targets: [ArchductorTarget]
    public let watchPaused: Bool
    /// What it still waits for the person to decide, oldest first.
    public let decisions: [ArchductorDecision]
    public let directory: String?
    /// Epoch seconds as a string; format through `RelativeTime`.
    public let createdAt: String
    public let updatedAt: String
    /// Whether its agent is up and can act on what it is told. Nil from a
    /// daemon that does not say, which counts as not known to be running.
    public let running: Bool?

    public init(
        id: Int64, threadID: Int64, name: String, provider: String, workspace: String,
        targets: [ArchductorTarget], watchPaused: Bool, directory: String?,
        createdAt: String, updatedAt: String, running: Bool? = nil,
        decisions: [ArchductorDecision] = []
    ) {
        self.id = id
        self.threadID = threadID
        self.name = name
        self.provider = provider
        self.workspace = workspace
        self.targets = targets
        self.watchPaused = watchPaused
        self.decisions = decisions
        self.directory = directory
        self.createdAt = createdAt
        self.updatedAt = updatedAt
        self.running = running
    }

    private enum CodingKeys: String, CodingKey {
        case id, name, provider, workspace, targets, decisions, directory, running
        case threadID = "thread_id"
        case watchPaused = "watch_paused"
        case createdAt = "created_at"
        case updatedAt = "updated_at"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(Int64.self, forKey: .id)
        threadID = try c.decode(Int64.self, forKey: .threadID)
        name = try c.decode(String.self, forKey: .name)
        provider = try c.decode(String.self, forKey: .provider)
        workspace = try c.decode(String.self, forKey: .workspace)
        targets = try c.decodeIfPresent([ArchductorTarget].self, forKey: .targets) ?? []
        watchPaused = try c.decodeIfPresent(Bool.self, forKey: .watchPaused) ?? false
        decisions = try c.decodeIfPresent([ArchductorDecision].self, forKey: .decisions) ?? []
        directory = try c.decodeIfPresent(String.self, forKey: .directory)
        createdAt = try c.decodeIfPresent(String.self, forKey: .createdAt) ?? ""
        updatedAt = try c.decodeIfPresent(String.self, forKey: .updatedAt) ?? ""
        running = try c.decodeIfPresent(Bool.self, forKey: .running)
    }

    /// "paused", or "watching N" counting the targets this build understands.
    public var watchSummary: String {
        if watchPaused { return "paused" }
        let known = targets.filter { if case .unknown = $0 { false } else { true } }.count
        return "watching \(known)"
    }

    /// Workspaces whose names start with this are hidden daemon-internal homes
    /// (like `@archductors`), never user workspaces.
    public static let hiddenWorkspacePrefix = "@"

    public static func isHiddenWorkspace(_ name: String) -> Bool {
        name.hasPrefix(hiddenWorkspacePrefix)
    }
}

public struct ListArchductorsRequest: ArchcarRequestBody {
    public static let typeName = "list_archductors"
    public init() {}
}

public struct GetArchductorRequest: ArchcarRequestBody {
    public static let typeName = "get_archductor"
    public let id: Int64
    public init(id: Int64) { self.id = id }
}

public struct SetArchductorWatchPausedRequest: ArchcarRequestBody {
    public static let typeName = "set_archductor_watch_paused"
    public let id: Int64
    public let paused: Bool
    public init(id: Int64, paused: Bool) {
        self.id = id
        self.paused = paused
    }
}

public struct ReplyToDecisionRequest: ArchcarRequestBody {
    public static let typeName = "reply_to_decision"
    public let decisionID: Int64
    public let reply: DecisionReply
    public init(decisionID: Int64, reply: DecisionReply) {
        self.decisionID = decisionID
        self.reply = reply
    }

    private enum CodingKeys: String, CodingKey {
        case reply
        case decisionID = "decision_id"
    }
}

public struct CreateArchductorRequest: ArchcarRequestBody {
    public static let typeName = "create_archductor"
    public let name: String
    public let provider: String?
    public let targets: [ArchductorTargetSpec]?
    public let message: String?

    public init(
        name: String, provider: String? = nil, targets: [ArchductorTargetSpec]? = nil,
        message: String? = nil
    ) {
        self.name = name
        self.provider = provider
        self.targets = targets
        self.message = message
    }
}

public struct RenameArchductorRequest: ArchcarRequestBody {
    public static let typeName = "rename_archductor"
    public let id: Int64
    public let name: String
    public init(id: Int64, name: String) {
        self.id = id
        self.name = name
    }
}

public struct DeleteArchductorRequest: ArchcarRequestBody {
    public static let typeName = "delete_archductor"
    public let id: Int64
    public init(id: Int64) { self.id = id }
}

public struct SetArchductorTargetsRequest: ArchcarRequestBody {
    public static let typeName = "set_archductor_targets"
    public let id: Int64
    public let targets: [ArchductorTargetSpec]
    public init(id: Int64, targets: [ArchductorTargetSpec]) {
        self.id = id
        self.targets = targets
    }
}
