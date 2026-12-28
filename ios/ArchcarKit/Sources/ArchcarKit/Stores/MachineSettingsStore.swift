import Foundation

/// What the Settings page reads from, and changes on, the machine the phone is
/// connected to. Each section loads on its own, so one that fails does not
/// blank the others.
@MainActor
@Observable
public final class MachineSettingsStore {
    public private(set) var readiness: SetupReport?
    public private(set) var registrations: [McpClientRegistration]?
    public private(set) var skills: [InstalledSkill]?
    public private(set) var usage: [ProviderUsageReport]?
    public private(set) var update: UpdateStatus?
    /// Whether chats that a usage limit stops continue unasked. Nil until
    /// read, and on a machine too old to have the setting.
    public private(set) var alwaysContinue: Bool?
    /// Per section, why it could not be read.
    public private(set) var errors: [String: String] = [:]
    public private(set) var isChecking = false
    public private(set) var recoveryNotice: String?

    /// The layer of repository settings on show, as its file reads.
    public private(set) var settingsText: String?
    public private(set) var settingsNotice: String?

    private let session: DaemonSession

    public init(session: DaemonSession) {
        self.session = session
    }

    private func ask<Body: ArchcarRequestBody>(_ body: Body, section: String) async -> ArchcarResponse? {
        do {
            let response = try await session.request(body)
            errors[section] = nil
            return response
        } catch {
            errors[section] = UserFacingMessage.describing(error)
            return nil
        }
    }

    public func loadAgents(recheck: Bool = false) async {
        isChecking = true
        defer { isChecking = false }
        if case .setupReadiness(let report)? = await ask(
            GetSetupReadinessRequest(recheck: recheck), section: "readiness") {
            readiness = report
        }
        if case .mcpRegistration(let clients)? = await ask(GetMcpRegistrationRequest(), section: "mcp") {
            registrations = clients
        }
        if case .skills(let skills)? = await ask(ListSkillsRequest(), section: "skills") {
            self.skills = skills
        }
    }

    public func setRegistered(_ register: Bool, client: String) async {
        if case .mcpRegistration(let clients)? = await ask(
            SetMcpRegistrationRequest(register: register, clients: [client]), section: "mcp") {
            registrations = clients
        }
    }

    public func loadUsage(refresh: Bool = false) async {
        if case .providerUsage(let providers)? = await ask(
            GetProviderUsageRequest(refresh: refresh), section: "usage") {
            usage = providers
        }
    }

    public func loadAlwaysContinue() async {
        if case .alwaysContinue(let enabled)? = await ask(
            GetAlwaysContinueRequest(), section: "continue") {
            alwaysContinue = enabled
        }
    }

    public func setAlwaysContinue(_ enabled: Bool) async {
        if case .alwaysContinue(let enabled)? = await ask(
            SetAlwaysContinueRequest(enabled: enabled), section: "continue") {
            alwaysContinue = enabled
        }
    }

    public func loadUpdate() async {
        if case .updateStatus(let status)? = await ask(GetUpdateStatusRequest(), section: "update") {
            update = status
        }
    }

    public func setAutoUpdate(_ enabled: Bool) async {
        if case .updateStatus(let status)? = await ask(
            SetAutoUpdateRequest(enabled: enabled), section: "update") {
            update = status
        }
    }

    public func finishInterruptedWork() async {
        guard case .workspaceLifecycleRecovery(let recovered, let processes)? = await ask(
            RecoverWorkspaceLifecycleJobsRequest(), section: "recovery")
        else {
            recoveryNotice = "The check could not be run"
            return
        }
        recoveryNotice = Self.recoverySentence(recovered: recovered, processes: processes)
    }

    public nonisolated static func recoverySentence(recovered: Int, processes: Int) -> String {
        guard recovered > 0 || processes > 0 else { return "Nothing was left unfinished." }
        let jobs = recovered == 1 ? "1 job" : "\(recovered) jobs"
        let tidied = processes == 1 ? "1 process" : "\(processes) processes"
        return "Finished \(jobs) and tidied up \(tidied)."
    }

    /// Reads one layer of a repository's settings. `layer` is `repository`
    /// (shared) or `local` (only this machine).
    public func loadSettings(repository: String, layer: String) async {
        settingsText = nil
        settingsNotice = nil
        if case .settingsSource(_, _, let toml)? = await ask(
            GetSettingsSourceRequest(repository: repository, layer: layer), section: "settings") {
            settingsText = toml
        } else {
            settingsNotice = "These settings could not be loaded"
        }
    }

    /// False when the daemon refused the text; the notice carries its reason.
    public func saveSettings(repository: String, layer: String, toml: String) async -> Bool {
        if case .settingsSaved? = await ask(
            SaveSettingsRequest(repository: repository, layer: layer, toml: toml), section: "settings") {
            settingsText = toml
            settingsNotice = "Settings saved"
            return true
        }
        settingsNotice = errors["settings"]
        return false
    }
}
