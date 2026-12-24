import Foundation

/// Mirrors `workspace_intel::Summary`: the handoff note kept for a workspace
/// or for one chat in it.
public struct SavedSummary: Decodable, Sendable, Identifiable, Hashable {
    public let id: Int64
    public let scopeType: String
    public let scopeID: Int64
    public let bodyMarkdown: String
    public let sourceRefs: [String]
    public let updatedAt: String

    public init(
        id: Int64, scopeType: String, scopeID: Int64, bodyMarkdown: String,
        sourceRefs: [String], updatedAt: String
    ) {
        self.id = id
        self.scopeType = scopeType
        self.scopeID = scopeID
        self.bodyMarkdown = bodyMarkdown
        self.sourceRefs = sourceRefs
        self.updatedAt = updatedAt
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case scopeType = "scope_type"
        case scopeID = "scope_id"
        case bodyMarkdown = "body_markdown"
        case sourceRefs = "source_refs"
        case updatedAt = "updated_at"
    }

    /// Who wrote it, in the desktop's words.
    public var author: String {
        if sourceRefs.contains("archductor:agent") { return "Written by an agent" }
        if sourceRefs.allSatisfy({ $0 == "archductor:refresh" }) { return "First draft" }
        return "Edited by a person"
    }
}

/// Mirrors `workspace_intel::Task`: one piece of work tracked on the branch.
public struct TrackedTask: Decodable, Sendable, Identifiable, Hashable {
    public let id: Int64
    public let title: String
    public let body: String
    public let status: String
    public let owner: String?
    public let blockedReason: String?

    public init(
        id: Int64, title: String, body: String = "", status: String, owner: String? = nil,
        blockedReason: String? = nil
    ) {
        self.id = id
        self.title = title
        self.body = body
        self.status = status
        self.owner = owner
        self.blockedReason = blockedReason
    }

    private enum CodingKeys: String, CodingKey {
        case id, title, body, status, owner
        case blockedReason = "blocked_reason"
    }

    public var isOpen: Bool { status != "done" }

    /// The desktop's name for the status.
    public var statusLabel: String {
        switch status {
        case "todo": return "To do"
        case "in_progress": return "In progress"
        case "blocked": return "Blocked"
        case "review": return "In review"
        case "done": return "Done"
        default: return status
        }
    }
}

/// Mirrors `workspace_intel::SessionOverlap`: two agent sessions that touched
/// the same files.
public struct SessionOverlap: Decodable, Sendable, Hashable {
    public let sessionTitle: String
    public let otherSessionTitle: String
    public let paths: [String]

    private enum CodingKeys: String, CodingKey {
        case paths
        case sessionTitle = "session_title"
        case otherSessionTitle = "other_session_title"
    }
}

/// Mirrors `workspace_intel::ContextBriefing`.
public struct ContextBriefing: Decodable, Sendable, Hashable {
    public let bodyMarkdown: String

    public init(bodyMarkdown: String) { self.bodyMarkdown = bodyMarkdown }

    private enum CodingKeys: String, CodingKey {
        case bodyMarkdown = "body_markdown"
    }

    /// What the briefing keeps for the chat it was asked about: the text under
    /// `## Current chat`, up to the next section. Nil when there is none.
    public var currentChat: String? {
        var kept: [Substring] = []
        var inside = false
        for line in bodyMarkdown.split(separator: "\n", omittingEmptySubsequences: false) {
            if line.hasPrefix("## ") {
                if inside { break }
                inside = line.dropFirst(3).trimmingCharacters(in: .whitespaces) == "Current chat"
                continue
            }
            if inside { kept.append(line) }
        }
        let text = kept.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? nil : text
    }
}

/// Mirrors `workspace_intel::SummaryRefreshResult`.
public struct SummaryRefreshResult: Decodable, Sendable, Hashable {
    public let summary: SavedSummary
    public let changed: Bool
}

public struct ListSummariesRequest: ArchcarRequestBody {
    public static let typeName = "list_summaries"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

public struct RefreshSummaryRequest: ArchcarRequestBody {
    public static let typeName = "refresh_summary"
    public let workspace: String
    public let scopeType: String

    public init(workspace: String, scopeType: String = "workspace") {
        self.workspace = workspace
        self.scopeType = scopeType
    }

    private enum CodingKeys: String, CodingKey {
        case workspace
        case scopeType = "scope_type"
    }
}

public struct DraftSummaryRequest: ArchcarRequestBody {
    public static let typeName = "draft_summary"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

public struct SaveSummaryRequest: ArchcarRequestBody {
    public static let typeName = "save_summary"
    public let workspace: String
    public let scopeType: String
    public let bodyMarkdown: String
    public let sourceRefs: [String]

    /// `human:desktop` is the mark the desktop leaves; the phone leaves its own
    /// so the two can be told apart, and both read as "Edited by a person".
    public init(
        workspace: String, scopeType: String = "workspace", bodyMarkdown: String,
        sourceRefs: [String] = ["human:ios"]
    ) {
        self.workspace = workspace
        self.scopeType = scopeType
        self.bodyMarkdown = bodyMarkdown
        self.sourceRefs = sourceRefs
    }

    private enum CodingKeys: String, CodingKey {
        case workspace
        case scopeType = "scope_type"
        case bodyMarkdown = "body_markdown"
        case sourceRefs = "source_refs"
    }
}

public struct ListTasksRequest: ArchcarRequestBody {
    public static let typeName = "list_tasks"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

public struct ListSessionOverlapsRequest: ArchcarRequestBody {
    public static let typeName = "list_session_overlaps"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

public struct GetContextBriefingRequest: ArchcarRequestBody {
    public static let typeName = "get_context_briefing"
    public let workspace: String
    public let threadID: Int64?

    public init(workspace: String, threadID: Int64?) {
        self.workspace = workspace
        self.threadID = threadID
    }

    private enum CodingKeys: String, CodingKey {
        case workspace
        case threadID = "thread_id"
    }
}
