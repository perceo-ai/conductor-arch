import Foundation

/// Reads one value out of the settings the daemon sends as TOML.
///
/// The phone has no TOML parser and needs exactly one answer from that text,
/// so this reads the one shape the daemon writes: a `[table]` header, then
/// `key = value` lines until the next header.
public enum TomlPeek {
    /// Whether `key` in `table` is set to something other than an empty string.
    public static func isSet(_ toml: String, table: String, key: String) -> Bool {
        var inside = false
        for raw in toml.split(separator: "\n") {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("[") {
                inside = line == "[\(table)]"
                continue
            }
            guard inside, let equals = line.firstIndex(of: "=") else { continue }
            guard line[..<equals].trimmingCharacters(in: .whitespaces) == key else { continue }
            let value = line[line.index(after: equals)...].trimmingCharacters(in: .whitespaces)
            return !["", "\"\"", "''", "\"\"\"\"\"\"", "''''''"].contains(value)
        }
        return false
    }
}

/// The Setup and Run scripts of one workspace: whether each exists, the
/// prompt that has an agent write a missing one, and the run script's output.
@MainActor
@Observable
public final class ScriptsStore {
    /// Nil until the settings have been read.
    public private(set) var setupConfigured: Bool?
    /// Nil until the scripts have been read.
    public private(set) var runScripts: [RunScript]?
    public private(set) var prompts: [WorkspaceScriptKind: String] = [:]
    public private(set) var promptErrors: [WorkspaceScriptKind: String] = [:]
    public private(set) var log = ""
    /// Why each panel's last read failed: the settings for Setup, the
    /// script list for Run. Kept whether or not an earlier read succeeded,
    /// so a later failure is not hidden behind the value read before.
    private var readErrors: [WorkspaceScriptKind: String] = [:]

    /// Why the last read behind `kind`'s panel failed; nil when it worked.
    public func readError(for kind: WorkspaceScriptKind) -> String? { readErrors[kind] }

    /// Every read that failed last time, or nil.
    public var loadError: String? {
        let failures = WorkspaceScriptKind.allCases.compactMap { readErrors[$0] }
        return failures.isEmpty ? nil : failures.joined(separator: "\n")
    }
    /// "Starting…" or "Stopping…" while a request is out, for the script named.
    public private(set) var busy: (kind: WorkspaceScriptKind, label: String)?
    public var notice: String?

    private let session: DaemonSession
    /// The workspace's name, which is how the daemon is asked about it.
    /// Follows a rename; see `rename(to:)`.
    public private(set) var workspace: String

    /// The daemon renamed the workspace, say after its first message. The
    /// store carries on under the new name, so nothing on screen is lost.
    public func rename(to name: String) { workspace = name }
    public let repository: String

    public init(session: DaemonSession, workspace: String, repository: String) {
        self.session = session
        self.workspace = workspace
        self.repository = repository
    }

    /// Nil while it is not known yet. A run script that can only run
    /// elsewhere (`runnable_here` false) does not count: the daemon would
    /// refuse to start it here.
    public func isConfigured(_ kind: WorkspaceScriptKind) -> Bool? {
        switch kind {
        case .setup: return setupConfigured
        case .run: return runScripts.map { $0.contains(where: \.runnableHere) }
        }
    }

    /// Why each run script cannot run on this machine, for the ones that
    /// cannot.
    public var unavailableRunScripts: [String] {
        (runScripts ?? []).filter { !$0.runnableHere }.map { script in
            "\(script.command): \(script.unavailableReason ?? "It cannot run on this machine.")"
        }
    }

    /// Reads both again; also the panel's Try again.
    public func load() async {
        do {
            guard case .settings(_, let toml) = try await session.request(
                GetSettingsRequest(repository: repository))
            else { throw DaemonSessionError.daemon(UserFacingMessage.unexpectedResponse) }
            setupConfigured = TomlPeek.isSet(toml, table: "scripts", key: "setup")
            readErrors[.setup] = nil
        } catch {
            readErrors[.setup] = "The settings could not be read: \(UserFacingMessage.describing(error))"
        }
        do {
            guard case .workspaceRunScripts(_, let scripts) = try await session.request(
                GetWorkspaceRunScriptsRequest(workspace: workspace))
            else { throw DaemonSessionError.daemon(UserFacingMessage.unexpectedResponse) }
            runScripts = scripts
            readErrors[.run] = nil
        } catch {
            readErrors[.run] = "The run scripts could not be read: \(UserFacingMessage.describing(error))"
        }
        for kind in WorkspaceScriptKind.allCases where isConfigured(kind) == false {
            await loadPrompt(kind)
        }
        await refreshLog()
    }

    private func loadPrompt(_ kind: WorkspaceScriptKind) async {
        do {
            guard case .workspaceScriptPrompt(_, _, let prompt) = try await session.request(
                GetWorkspaceScriptPromptRequest(workspace: workspace, kind: kind))
            else { throw DaemonSessionError.daemon(UserFacingMessage.unexpectedResponse) }
            prompts[kind] = prompt
            promptErrors[kind] = nil
        } catch {
            promptErrors[kind] = "The prompt could not be read: \(UserFacingMessage.describing(error))"
        }
    }

    public func refreshLog() async {
        if case .runLog(_, let log)? = try? await session.request(GetRunLogRequest(workspace: workspace)) {
            self.log = log
        }
    }

    public func startSetup() async {
        busy = (.setup, "Starting…")
        defer { busy = nil }
        do {
            _ = try await session.request(StartWorkspaceSetupRequest(workspace: workspace))
            notice = "Setup script started"
        } catch {
            notice = "The setup script could not start: \(UserFacingMessage.describing(error))"
        }
    }

    public func startRun() async {
        busy = (.run, "Starting…")
        defer { busy = nil }
        do {
            _ = try await session.request(StartWorkspaceRunRequest(workspace: workspace))
            notice = "Run script started"
            await refreshLog()
        } catch {
            notice = "The run script could not start: \(UserFacingMessage.describing(error))"
        }
    }

    public func stopRun() async {
        busy = (.run, "Stopping…")
        defer { busy = nil }
        do {
            _ = try await session.request(StopWorkspaceRunRequest(workspace: workspace))
            notice = "Run script stopped"
            await refreshLog()
        } catch {
            notice = "The run script could not be stopped: \(UserFacingMessage.describing(error))"
        }
    }
}
