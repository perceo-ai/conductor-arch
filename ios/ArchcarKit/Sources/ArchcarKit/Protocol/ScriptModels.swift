import Foundation

/// Which of a workspace's two scripts: the one that prepares it, or the one
/// that runs the app.
public enum WorkspaceScriptKind: String, Codable, Sendable, CaseIterable {
    case setup, run
}

/// Mirrors `ArchcarRunScript`.
public struct RunScript: Decodable, Sendable, Identifiable, Hashable {
    public let id: String
    public let command: String
    public let runnableHere: Bool
    public let unavailableReason: String?

    private enum CodingKeys: String, CodingKey {
        case id, command
        case runnableHere = "runnable_here"
        case unavailableReason = "unavailable_reason"
    }
}

/// Mirrors `ArchcarProcessSummary`.
public struct WorkspaceProcess: Decodable, Sendable, Hashable {
    public let id: Int64
    public let kind: String
    public let status: String
}

public struct GetWorkspaceScriptPromptRequest: ArchcarRequestBody {
    public static let typeName = "get_workspace_script_prompt"
    public let workspace: String
    public let kind: WorkspaceScriptKind

    public init(workspace: String, kind: WorkspaceScriptKind) {
        self.workspace = workspace
        self.kind = kind
    }
}

public struct GetWorkspaceRunScriptsRequest: ArchcarRequestBody {
    public static let typeName = "get_workspace_run_scripts"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

public struct StartWorkspaceSetupRequest: ArchcarRequestBody {
    public static let typeName = "start_workspace_setup"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

public struct StartWorkspaceRunRequest: ArchcarRequestBody {
    public static let typeName = "start_workspace_run"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

public struct StopWorkspaceRunRequest: ArchcarRequestBody {
    public static let typeName = "stop_workspace_run"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

public struct GetRunLogRequest: ArchcarRequestBody {
    public static let typeName = "get_run_log"
    public let workspace: String
    public init(workspace: String) { self.workspace = workspace }
}

/// The settings in force for a repository, as the daemon resolves them.
public struct GetSettingsRequest: ArchcarRequestBody {
    public static let typeName = "get_settings"
    public let repository: String?
    public init(repository: String?) { self.repository = repository }
}
