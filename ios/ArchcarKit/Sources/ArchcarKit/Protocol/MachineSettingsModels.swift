import Foundation

// What the Settings page reads from the machine it is connected to.

/// Mirrors `doctor::SetupRow`: one tool the machine needs.
public struct SetupRow: Decodable, Sendable, Hashable, Identifiable {
    public let name: String
    public let detail: String
    public let state: String
    public let required: Bool

    public var id: String { name }

    /// The desktop's pill for the state.
    public var stateLabel: String {
        switch state {
        case "ready": return "Ready"
        case "action": return "Needs attention"
        default: return "Not set up"
        }
    }
}

/// Mirrors `doctor::SetupReport`.
public struct SetupReport: Decodable, Sendable, Hashable {
    public let rows: [SetupRow]
    public let complete: Bool
    public let refreshError: String?

    private enum CodingKeys: String, CodingKey {
        case rows, complete
        case refreshError = "refresh_error"
    }
}

/// Mirrors `McpClientRegistration`: whether one agent knows Archductor's tools.
public struct McpClientRegistration: Decodable, Sendable, Hashable, Identifiable {
    public let client: String
    public let installed: Bool
    public let registered: Bool

    public var id: String { client }

    public var statusLine: String {
        if !installed { return "This agent is not installed on this machine." }
        return registered ? "Registered with this agent." : "Not registered with this agent."
    }
}

/// Mirrors `skills::Skill`.
public struct InstalledSkill: Decodable, Sendable, Hashable, Identifiable {
    public let name: String
    public let description: String
    public let providers: [String]

    public var id: String { name }
}

/// Mirrors `provider_usage::UsageMeter`.
public struct UsageMeter: Decodable, Sendable, Hashable {
    public let label: String
    public let percentUsed: Int
    public let detail: String?
    public let resetsAt: Int64?

    public init(label: String, percentUsed: Int, detail: String? = nil, resetsAt: Int64? = nil) {
        self.label = label
        self.percentUsed = percentUsed
        self.detail = detail
        self.resetsAt = resetsAt
    }

    private enum CodingKeys: String, CodingKey {
        case label, detail
        case percentUsed = "percent_used"
        case resetsAt = "resets_at"
    }

    public var percentLeft: Int { max(0, 100 - percentUsed) }

    /// "Resets in 4h 12m", or nil when the meter does not say.
    public func resetLine(now: Date = Date()) -> String? {
        guard let resetsAt else { return nil }
        let seconds = Int(Double(resetsAt) - now.timeIntervalSince1970)
        guard seconds > 59 else { return "Resetting now" }
        let days = seconds / 86_400
        let hours = (seconds % 86_400) / 3600
        let minutes = (seconds % 3600) / 60
        if days > 0 { return "Resets in \(days)d \(hours)h" }
        if hours > 0 { return "Resets in \(hours)h \(minutes)m" }
        return "Resets in \(minutes)m"
    }
}

/// Mirrors `provider_usage::ProviderUsageReport`.
public struct ProviderUsageReport: Decodable, Sendable, Hashable, Identifiable {
    public let providerKey: String
    public let displayName: String
    public let plan: String?
    public let message: String?
    public let meters: [UsageMeter]

    public var id: String { providerKey }

    public init(
        providerKey: String, displayName: String, plan: String? = nil, message: String? = nil,
        meters: [UsageMeter]
    ) {
        self.providerKey = providerKey
        self.displayName = displayName
        self.plan = plan
        self.message = message
        self.meters = meters
    }

    private enum CodingKeys: String, CodingKey {
        case plan, message, meters
        case providerKey = "provider_key"
        case displayName = "display_name"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        providerKey = try container.decode(String.self, forKey: .providerKey)
        displayName = try container.decode(String.self, forKey: .displayName)
        plan = try container.decodeIfPresent(String.self, forKey: .plan)
        message = try container.decodeIfPresent(String.self, forKey: .message)
        meters = try container.decodeIfPresent([UsageMeter].self, forKey: .meters) ?? []
    }

    /// One line on where the plan stands, about its fullest meter. Nil when
    /// the agent reported no meters.
    public var headline: String? {
        guard let meter = meters.max(by: { $0.percentUsed < $1.percentUsed }) else { return nil }
        if meter.percentUsed >= 100 { return "Out of room on \(meter.label)." }
        if meter.percentUsed >= 80 { return "\(meter.percentLeft)% left on \(meter.label)." }
        return "On track. \(meter.percentLeft)% left on \(meter.label)."
    }
}

/// Mirrors `self_update::UpdateStatus`, as far as the phone shows it.
public struct UpdateStatus: Decodable, Sendable, Hashable {
    public let currentVersion: String
    public let latestVersion: String?
    public let updateAvailable: Bool
    public let restartPending: Bool
    public let guidance: String?
    public let autoUpdate: Bool

    private enum CodingKeys: String, CodingKey {
        case guidance
        case currentVersion = "current_version"
        case latestVersion = "latest_version"
        case updateAvailable = "update_available"
        case restartPending = "restart_pending"
        case autoUpdate = "auto_update"
    }
}

public struct GetSetupReadinessRequest: ArchcarRequestBody {
    public static let typeName = "get_setup_readiness"
    public let recheck: Bool
    public init(recheck: Bool) { self.recheck = recheck }
}

public struct GetMcpRegistrationRequest: ArchcarRequestBody {
    public static let typeName = "get_mcp_registration"
    public init() {}
}

public struct SetMcpRegistrationRequest: ArchcarRequestBody {
    public static let typeName = "set_mcp_registration"
    public let register: Bool
    public let clients: [String]
    public let sessionProfile: Bool

    public init(register: Bool, clients: [String], sessionProfile: Bool = true) {
        self.register = register
        self.clients = clients
        self.sessionProfile = sessionProfile
    }

    private enum CodingKeys: String, CodingKey {
        case register, clients
        case sessionProfile = "session_profile"
    }
}

public struct ListSkillsRequest: ArchcarRequestBody {
    public static let typeName = "list_skills"
    public init() {}
}

public struct GetProviderUsageRequest: ArchcarRequestBody {
    public static let typeName = "get_provider_usage"
    public let refresh: Bool
    public init(refresh: Bool) { self.refresh = refresh }
}

/// One layer of a repository's settings file: `repository` is shared with
/// everyone who clones it, `local` is this machine's alone.
public struct GetSettingsSourceRequest: ArchcarRequestBody {
    public static let typeName = "get_settings_source"
    public let repository: String?
    public let layer: String?

    public init(repository: String?, layer: String?) {
        self.repository = repository
        self.layer = layer
    }
}

public struct SaveSettingsRequest: ArchcarRequestBody {
    public static let typeName = "save_settings"
    public let repository: String?
    public let layer: String?
    public let toml: String

    public init(repository: String?, layer: String?, toml: String) {
        self.repository = repository
        self.layer = layer
        self.toml = toml
    }
}

public struct RecoverWorkspaceLifecycleJobsRequest: ArchcarRequestBody {
    public static let typeName = "recover_workspace_lifecycle_jobs"
    public init() {}
}

public struct GetUpdateStatusRequest: ArchcarRequestBody {
    public static let typeName = "get_update_status"
    public init() {}
}

public struct SetAutoUpdateRequest: ArchcarRequestBody {
    public static let typeName = "set_auto_update"
    public let enabled: Bool
    public init(enabled: Bool) { self.enabled = enabled }
}
