use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context;

use crate::settings::RepositorySettings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpStatus {
    pub workspace_path: PathBuf,
    pub claude_user: Vec<McpServer>,
    pub claude_project: Vec<McpServer>,
    pub codex_user: Vec<McpServer>,
    pub codex_project: Vec<McpServer>,
    pub cursor_user: Vec<McpServer>,
    pub cursor_project: Vec<McpServer>,
    pub codex_provider: Option<String>,
    pub claude_provider: Option<String>,
    pub codex_executable_available: bool,
    pub claude_executable_available: bool,
    pub cursor_executable_available: bool,
    pub codex_authenticated: bool,
    pub claude_authenticated: bool,
    pub cursor_authenticated: bool,
}

pub fn workspace_mcp_status(workspace_path: &Path) -> McpStatus {
    let settings = crate::settings::load_repository_settings(workspace_path).ok();
    workspace_mcp_status_with_settings(workspace_path, settings.as_ref())
}

pub fn workspace_mcp_status_with_settings(
    workspace_path: &Path,
    settings: Option<&RepositorySettings>,
) -> McpStatus {
    let home = crate::platform::home_dir();
    let codex_provider = settings.and_then(|settings| settings.providers.codex_provider.clone());
    let claude_provider = settings.and_then(|settings| settings.providers.claude_provider.clone());
    let codex_executable = settings
        .and_then(|settings| settings.providers.codex_executable_path.as_deref())
        .filter(|path| !path.trim().is_empty())
        .unwrap_or("codex");
    let claude_executable = settings
        .and_then(|settings| settings.providers.claude_code_executable_path.as_deref())
        .filter(|path| !path.trim().is_empty())
        .unwrap_or("claude");
    let codex_authenticated = is_codex_auth_present(codex_provider.as_deref());
    let claude_authenticated =
        is_claude_auth_present(claude_provider.as_deref(), claude_executable);
    let cursor_authenticated = home
        .as_ref()
        .is_some_and(|home| is_file_non_empty(home.join(".cursor/mcp.json").as_path()));

    McpStatus {
        workspace_path: workspace_path.to_path_buf(),
        claude_user: home
            .as_ref()
            .map(|home| read_claude_mcp(&home.join(".claude.json")))
            .unwrap_or_default(),
        claude_project: read_json_mcp_servers(&workspace_path.join(".mcp.json")),
        codex_user: home
            .as_ref()
            .map(|home| read_codex_mcp(&home.join(".codex/config.toml")))
            .unwrap_or_default(),
        codex_project: read_codex_mcp(&workspace_path.join(".codex/config.toml")),
        cursor_user: home
            .as_ref()
            .map(|home| read_cursor_mcp(&home.join(".cursor/mcp.json")))
            .unwrap_or_default(),
        cursor_project: read_cursor_mcp(&workspace_path.join(".cursor/mcp.json")),
        codex_provider,
        claude_provider,
        codex_executable_available: command_or_file_exists(codex_executable),
        claude_executable_available: command_or_file_exists(claude_executable),
        cursor_executable_available: command_or_file_exists("cursor"),
        codex_authenticated,
        claude_authenticated,
        cursor_authenticated,
    }
}

fn is_file_non_empty(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|metadata| metadata.len() != 0)
        .unwrap_or(false)
}

fn command_or_file_exists(path_or_command: &str) -> bool {
    if Path::new(path_or_command).exists() {
        true
    } else {
        command_exists(path_or_command)
    }
}

fn is_codex_auth_present(provider: Option<&str>) -> bool {
    let configured_openai = provider
        .map(|value| {
            value.to_ascii_lowercase().contains("openai")
                || value.to_ascii_lowercase().contains("open-ai")
        })
        .unwrap_or(true);
    if configured_openai {
        std::env::var_os("OPENAI_API_KEY").is_some()
            || std::env::var_os("OPENAI_API_TOKEN").is_some()
    } else {
        false
    }
}

fn is_claude_auth_present(provider: Option<&str>, executable: &str) -> bool {
    let configured_anthropic = provider
        .map(|value| {
            value.to_ascii_lowercase().contains("anthropic")
                || value.to_ascii_lowercase().contains("claude")
        })
        .unwrap_or(true);
    if configured_anthropic {
        std::env::var_os("ANTHROPIC_API_KEY").is_some()
            || crate::doctor::claude_cli_status_for_command(executable).authenticated
    } else {
        false
    }
}

fn command_exists(command: &str) -> bool {
    crate::doctor::command_exists(command)
}

fn read_claude_mcp(path: &Path) -> Vec<McpServer> {
    let contents = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    parse_claude_json_servers(&contents, path.display().to_string())
}

fn read_json_mcp_servers(path: &Path) -> Vec<McpServer> {
    let contents = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let source = path.display().to_string();
    parse_json_mcp_keys(&contents, &source)
}

fn read_codex_mcp(path: &Path) -> Vec<McpServer> {
    let contents = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let source = path.display().to_string();
    parse_toml_mcp_keys(&contents, &source)
}

fn read_cursor_mcp(path: &Path) -> Vec<McpServer> {
    // Cursor uses the same JSON shape as Claude project .mcp.json: {"mcpServers": {...}}
    let contents = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    parse_claude_json_servers(&contents, path.display().to_string())
}

fn parse_claude_json_servers(json: &str, source: String) -> Vec<McpServer> {
    // Claude stores servers under {"mcpServers": {"name": {...}}}
    let needle = "\"mcpServers\"";
    let Some(start) = json.find(needle) else {
        return Vec::new();
    };
    let after = &json[start + needle.len()..];
    let Some(brace) = after.find('{') else {
        return Vec::new();
    };
    let block = &after[brace..];
    parse_json_mcp_keys(block, &source)
}

fn parse_json_mcp_keys(json: &str, source: &str) -> Vec<McpServer> {
    let mut servers = Vec::new();
    let mut rest = json;
    while let Some(quote) = rest.find('"') {
        rest = &rest[quote + 1..];
        let Some(close) = rest.find('"') else { break };
        let key = &rest[..close];
        if !key.is_empty() && !key.starts_with('$') && !key.contains(' ') {
            servers.push(McpServer {
                name: key.to_owned(),
                source: source.to_owned(),
            });
        }
        rest = &rest[close + 1..];
        // skip to next top-level key (after the colon and value block)
        let Some(colon) = rest.find(':') else { break };
        rest = &rest[colon + 1..];
        // skip past the value object or string
        let trimmed = rest.trim_start();
        if trimmed.starts_with('{') {
            let depth_start = rest.find('{').unwrap_or(0);
            rest = skip_json_value(&rest[depth_start..]);
        } else if trimmed.starts_with('"') {
            let quote_start = rest.find('"').unwrap_or(0);
            rest = &rest[quote_start + 1..];
            if let Some(end) = rest.find('"') {
                rest = &rest[end + 1..];
            }
        }
    }
    servers
}

fn skip_json_value(json: &str) -> &str {
    let mut depth = 0i32;
    let mut chars = json.char_indices();
    for (i, ch) in &mut chars {
        match ch {
            '{' | '[' => depth += 1,
            '}' | ']' => {
                depth -= 1;
                if depth <= 0 {
                    return &json[i + 1..];
                }
            }
            _ => {}
        }
    }
    json
}

fn parse_toml_mcp_keys(toml: &str, source: &str) -> Vec<McpServer> {
    // Codex stores servers under [mcp_servers] or [mcpServers] section
    let mut in_mcp = false;
    let mut servers: Vec<McpServer> = Vec::new();
    for line in toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            let section = trimmed.trim_matches(|c| c == '[' || c == ']');
            in_mcp = section == "mcp_servers" || section == "mcpServers";
            // Codex writes one sub-table per server - `[mcp_servers.archductor]` -
            // rather than inline keys under `[mcp_servers]`. The sub-table name is
            // the server name, and everything nested below it belongs to that
            // server, not to a new list of servers.
            if let Some(name) = section
                .strip_prefix("mcp_servers.")
                .or_else(|| section.strip_prefix("mcpServers."))
            {
                // Only the first segment names the server: `[mcp_servers.x.env]`
                // configures `x`, it does not declare a server called `x.env`.
                let name = name.split('.').next().unwrap_or_default().trim();
                if !name.is_empty() && !servers.iter().any(|server| server.name == name) {
                    servers.push(McpServer {
                        name: name.to_owned(),
                        source: source.to_owned(),
                    });
                }
            }
            continue;
        }
        if in_mcp {
            if let Some(eq) = trimmed.find('=') {
                let key = trimmed[..eq].trim();
                if !key.is_empty() && !servers.iter().any(|server| server.name == key) {
                    servers.push(McpServer {
                        name: key.to_owned(),
                        source: source.to_owned(),
                    });
                }
            }
        }
    }
    servers
}

/// The name Archductor registers itself under with the agent CLIs.
pub const ARCHDUCTOR_MCP_SERVER_NAME: &str = "archductor";

/// An agent CLI that owns its own MCP configuration. Archductor registers
/// through each client's own `mcp add`, so the entry lands wherever that client
/// keeps its servers and shows up in its own listings — no config file of ours
/// grafted onto theirs, and nothing to clean up when they change format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpClientKind {
    Claude,
    Codex,
}

impl McpClientKind {
    pub const ALL: [Self; 2] = [Self::Claude, Self::Codex];

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    fn executable(self) -> &'static str {
        self.as_str()
    }
}

/// What happened when Archductor tried to register with one client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpRegistrationOutcome {
    pub client: &'static str,
    pub ok: bool,
    pub detail: String,
}

/// Register `archductor mcp serve` with each client's own MCP configuration.
/// Re-registering is the update path: the old entry is removed first, so a moved
/// binary or a changed profile takes effect without a stale duplicate.
pub fn register_archductor_mcp(
    executable: &Path,
    clients: &[McpClientKind],
    session_profile: bool,
) -> Vec<McpRegistrationOutcome> {
    let profile = if session_profile { "session" } else { "full" };
    clients
        .iter()
        .map(|client| {
            if !command_exists(client.executable()) {
                return McpRegistrationOutcome {
                    client: client.as_str(),
                    ok: false,
                    detail: format!("{} is not installed", client.as_str()),
                };
            }
            let _ = remove_registration(*client);
            add_registration(
                *client,
                &Registration {
                    command: executable.to_string_lossy().to_string(),
                    args: ["mcp", "serve", "--profile", profile]
                        .map(str::to_owned)
                        .to_vec(),
                    env: BTreeMap::new(),
                    enabled: true,
                },
            )
        })
        .collect()
}

fn add_registration(client: McpClientKind, registration: &Registration) -> McpRegistrationOutcome {
    let mut args = vec!["mcp".to_owned(), "add".to_owned()];
    if matches!(client, McpClientKind::Claude) {
        args.push("--scope".to_owned());
        args.push("user".to_owned());
    }
    args.push(ARCHDUCTOR_MCP_SERVER_NAME.to_owned());
    for (key, value) in &registration.env {
        args.push("--env".to_owned());
        args.push(format!("{key}={value}"));
    }
    args.push("--".to_owned());
    args.push(registration.command.clone());
    args.extend(registration.args.iter().cloned());
    run_client(client, &args)
}

/// The MCP server is `archductor mcp serve`, so a registration must name the
/// `archductor` CLI. Resolving it from the running executable matters because
/// the desktop app registers through the archcar daemon, whose `current_exe`
/// is `archcar` - a binary that takes no arguments and only ever binds the
/// daemon socket. Registering that instead produces an MCP entry that exits
/// immediately with `CONNECTION_CLOSED`.
pub fn archductor_cli_beside(running_exe: &Path) -> Option<PathBuf> {
    if running_exe.file_stem()? == archductor_file_stem() {
        return Some(running_exe.to_path_buf());
    }
    let sibling = running_exe.with_file_name(archductor_file_name());
    sibling.exists().then_some(sibling)
}

/// Locate the `archductor` CLI: the running executable if it is already the
/// CLI, then a sibling of it, then `PATH`.
pub fn resolve_archductor_cli() -> anyhow::Result<PathBuf> {
    let running = std::env::current_exe()?;
    if let Some(path) = archductor_cli_beside(&running) {
        return Ok(path);
    }
    let path_var = std::env::var_os("PATH").context("PATH is not set")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(archductor_file_name()))
        .find(|candidate| candidate.exists())
        .with_context(|| {
            format!(
                "could not find the archductor CLI next to {} or on PATH",
                running.display()
            )
        })
}

fn archductor_file_name() -> &'static str {
    if cfg!(windows) {
        "archductor.exe"
    } else {
        "archductor"
    }
}

fn archductor_file_stem() -> &'static str {
    "archductor"
}

/// Remove the registration from each client that has one.
pub fn unregister_archductor_mcp(clients: &[McpClientKind]) -> Vec<McpRegistrationOutcome> {
    clients
        .iter()
        .map(|client| {
            if !command_exists(client.executable()) {
                return McpRegistrationOutcome {
                    client: client.as_str(),
                    ok: false,
                    detail: format!("{} is not installed", client.as_str()),
                };
            }
            remove_registration(*client)
        })
        .collect()
}

/// Registrations of `archductor mcp serve` whose binary no longer exists: what
/// renaming or moving the app leaves behind. A client with no registration, a
/// working one, one the user disabled, or one that runs something else under
/// our name is not ours to change.
fn stale_registrations() -> Vec<(McpClientKind, Registration)> {
    McpClientKind::ALL
        .into_iter()
        .filter_map(|client| Some((client, registration(client)?)))
        .filter(|(_, registration)| {
            registration.enabled
                && command_is_missing(&registration.command)
                && registration
                    .args
                    .starts_with(&["mcp".to_owned(), "serve".to_owned()])
        })
        .collect()
}

/// Point every stale registration at `executable`, keeping its arguments (and
/// so its profile) and environment. Returns one outcome per stale registration.
pub fn repair_archductor_mcp(executable: &Path) -> Vec<McpRegistrationOutcome> {
    stale_registrations()
        .into_iter()
        .map(|(client, stale)| {
            if !command_exists(client.executable()) {
                return McpRegistrationOutcome {
                    client: client.as_str(),
                    ok: false,
                    detail: format!("{} is not installed", client.as_str()),
                };
            }
            let removed = remove_registration(client);
            if !removed.ok {
                return removed;
            }
            let repaired = add_registration(
                client,
                &Registration {
                    command: executable.to_string_lossy().to_string(),
                    ..stale.clone()
                },
            );
            if !repaired.ok {
                // Keep the entry, stale as it is: without it the next start
                // would read this client as one the user never registered.
                let restored = add_registration(client, &stale);
                if !restored.ok {
                    tracing::warn!(
                        client = client.as_str(),
                        detail = %restored.detail,
                        "could not put a stale Archductor MCP registration back: this client now has no \
                         Archductor entry, so the next start will not retry"
                    );
                }
            }
            repaired
        })
        .collect()
}

/// Run [`repair_archductor_mcp`] off the daemon's startup path. A failure is
/// only logged; the next start tries again.
///
/// Called from the daemon entrypoints rather than `ArchcarServer::serve`, so a
/// test that serves in-process never touches the developer's own configs.
pub fn spawn_archductor_mcp_repair() {
    let spawned = std::thread::Builder::new()
        .name("mcp-registration-repair".to_owned())
        .spawn(|| {
            if stale_registrations().is_empty() {
                return;
            }
            let executable = match resolve_archductor_cli() {
                Ok(executable) if executable.exists() => executable,
                Ok(executable) => {
                    tracing::warn!(executable = %executable.display(), "stale Archductor MCP registration not repaired: the current CLI is missing");
                    return;
                }
                Err(err) => {
                    tracing::warn!(error = %format!("{err:#}"), "stale Archductor MCP registration not repaired");
                    return;
                }
            };
            for outcome in repair_archductor_mcp(&executable) {
                if outcome.ok {
                    tracing::info!(client = outcome.client, executable = %executable.display(), "repaired a stale Archductor MCP registration");
                } else {
                    tracing::warn!(client = outcome.client, detail = %outcome.detail, "could not repair a stale Archductor MCP registration");
                }
            }
        });
    if let Err(err) = spawned {
        tracing::warn!(error = %err, "could not start the MCP registration repair");
    }
}

/// Whether each client currently lists Archductor among its MCP servers.
pub fn archductor_mcp_registered() -> Vec<(McpClientKind, bool)> {
    McpClientKind::ALL
        .into_iter()
        .map(|client| {
            let registered = registration(client).is_some_and(|registration| {
                command_is_archductor_cli(&registration.command)
                    && !command_is_missing(&registration.command)
            });
            (client, registered)
        })
        .collect()
}

/// What a client currently launches for the Archductor MCP server.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
struct Registration {
    command: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    /// Codex's own switch; Claude entries have none.
    #[serde(default = "enabled_by_default")]
    enabled: bool,
}

fn enabled_by_default() -> bool {
    true
}

fn registration(client: McpClientKind) -> Option<Registration> {
    let config = std::fs::read_to_string(client_config_path(client)?).ok()?;
    match client {
        McpClientKind::Claude => claude_registration(&config),
        McpClientKind::Codex => codex_registration(&config),
    }
}

/// The user config the client itself reads and writes, honouring the variable
/// each one uses to relocate it: the repair runs the client's own commands, so
/// looking anywhere else could add an entry where there was none.
fn client_config_path(client: McpClientKind) -> Option<PathBuf> {
    let relocated = |key: &str| {
        std::env::var_os(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let home = crate::platform::home_dir();
    Some(match client {
        McpClientKind::Claude => relocated("CLAUDE_CONFIG_DIR")
            .or(home)?
            .join(".claude.json"),
        McpClientKind::Codex => relocated("CODEX_HOME")
            .or_else(|| Some(home?.join(".codex")))?
            .join("config.toml"),
    })
}

fn claude_registration(json: &str) -> Option<Registration> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let entry = value.get("mcpServers")?.get(ARCHDUCTOR_MCP_SERVER_NAME)?;
    serde_json::from_value(entry.clone()).ok()
}

fn codex_registration(config: &str) -> Option<Registration> {
    // `str::parse::<toml::Value>()` parses a bare value in this crate version;
    // a whole document has to go through `from_str`.
    let value = toml::from_str::<toml::Value>(config).ok()?;
    value
        .get("mcp_servers")
        .or_else(|| value.get("mcpServers"))?
        .get(ARCHDUCTOR_MCP_SERVER_NAME)?
        .clone()
        .try_into()
        .ok()
}

/// An absolute command that is known not to exist. A bare one is resolved
/// through the client's `PATH`, and a path that cannot be checked is given the
/// benefit of the doubt.
fn command_is_missing(command: &str) -> bool {
    let path = Path::new(command);
    path.is_absolute() && matches!(path.try_exists(), Ok(false))
}

/// A registration only counts when it launches the `archductor` CLI. An entry
/// left behind by the archcar-daemon bug still carries the `archductor` name,
/// so checking the name alone reports a dead server as healthy: the client
/// keeps saying CONNECTION_CLOSED and the UI never offers a repair. Judging by
/// the command instead makes a stale entry read as unregistered, and
/// re-registering rewrites it.
fn command_is_archductor_cli(command: &str) -> bool {
    Path::new(command)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem.eq_ignore_ascii_case(archductor_file_stem()))
}

fn remove_registration(client: McpClientKind) -> McpRegistrationOutcome {
    let mut args = vec!["mcp".to_owned(), "remove".to_owned()];
    if matches!(client, McpClientKind::Claude) {
        args.push("--scope".to_owned());
        args.push("user".to_owned());
    }
    args.push(ARCHDUCTOR_MCP_SERVER_NAME.to_owned());
    run_client(client, &args)
}

fn run_client(client: McpClientKind, args: &[String]) -> McpRegistrationOutcome {
    match std::process::Command::new(client.executable())
        .args(args)
        .output()
    {
        Ok(output) if output.status.success() => McpRegistrationOutcome {
            client: client.as_str(),
            ok: true,
            detail: String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        },
        Ok(output) => McpRegistrationOutcome {
            client: client.as_str(),
            ok: false,
            detail: {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                if stderr.is_empty() {
                    String::from_utf8_lossy(&output.stdout).trim().to_owned()
                } else {
                    stderr
                }
            },
        },
        Err(err) => McpRegistrationOutcome {
            client: client.as_str(),
            ok: false,
            detail: err.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::EnvGuard;

    #[test]
    fn codex_sub_table_sections_name_their_server() {
        let toml = "[mcp_servers.archductor]\ncommand = \"/bin/archductor\"\nargs = [\"mcp\"]\n\n[mcp_servers.other.env]\nA = \"1\"\n";
        let names: Vec<_> = parse_toml_mcp_keys(toml, "config.toml")
            .into_iter()
            .map(|server| server.name)
            .collect();
        assert_eq!(names, vec!["archductor".to_owned(), "other".to_owned()]);
    }

    #[test]
    fn registered_command_is_read_from_each_client_config() {
        let claude =
            r#"{"mcpServers":{"archductor":{"command":"/bin/archductor","args":["mcp"]}}}"#;
        assert_eq!(
            claude_registration(claude).unwrap().command,
            "/bin/archductor"
        );
        let codex = "[mcp_servers.archductor]\ncommand = \"/bin/archductor\"\n";
        assert_eq!(
            codex_registration(codex).unwrap().command,
            "/bin/archductor"
        );
    }

    #[test]
    fn an_archcar_registration_does_not_count_as_registered() {
        assert!(command_is_archductor_cli(
            "/Applications/x.app/Contents/Resources/bin/archductor"
        ));
        assert!(!command_is_archductor_cli(
            "/Applications/x.app/Contents/Resources/bin/archcar"
        ));
        assert!(command_is_archductor_cli("archductor.exe"));
    }

    /// A throwaway home, so no test reads or writes the real client configs.
    fn temp_home(env: &mut EnvGuard) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        env.set("HOME", home.path());
        env.set("USERPROFILE", home.path());
        env.remove("CLAUDE_CONFIG_DIR");
        env.remove("CODEX_HOME");
        std::fs::create_dir_all(home.path().join(".codex")).unwrap();
        home
    }

    fn write_claude_entry(home: &Path, entry: serde_json::Value) {
        let config = serde_json::json!({ "mcpServers": { "archductor": entry } });
        std::fs::write(home.join(".claude.json"), config.to_string()).unwrap();
    }

    fn write_codex_entry(home: &Path, body: &str) {
        let config = format!("[mcp_servers.archductor]\n{body}\n");
        std::fs::write(home.join(".codex/config.toml"), config).unwrap();
    }

    #[test]
    fn a_registration_whose_binary_is_gone_does_not_count_as_registered() {
        let mut env = EnvGuard::lock();
        let home = temp_home(&mut env);
        let cli = home.path().join(archductor_file_name());
        let register = |command: &str| {
            write_claude_entry(home.path(), serde_json::json!({ "command": command }));
            write_codex_entry(home.path(), &format!("command = {command:?}"));
            archductor_mcp_registered()
        };
        let all = |registered| {
            McpClientKind::ALL
                .map(|client| (client, registered))
                .to_vec()
        };

        assert_eq!(register(cli.to_str().unwrap()), all(false));
        std::fs::write(&cli, b"").unwrap();
        assert_eq!(register(cli.to_str().unwrap()), all(true));
        // Resolved through the client's PATH, which is not ours to judge.
        assert_eq!(register("archductor"), all(true));
    }

    /// Fake `claude` and `codex` on an otherwise empty PATH. Each logs its
    /// arguments, and refuses to add a command containing `refused`.
    #[cfg(unix)]
    fn fake_clients(env: &mut EnvGuard, home: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let log = home.join("calls.log");
        for client in ["claude", "codex"] {
            let script = format!(
                "#!/bin/sh\necho \"{client} $*\" >> '{}'\n\
                 case \"$*\" in *\" add \"*refused*) echo no >&2; exit 1;; esac\n",
                log.display()
            );
            let path = bin.join(client);
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        env.set("PATH", &bin);
        log
    }

    #[cfg(unix)]
    fn calls(log: &Path) -> Vec<String> {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn repair_points_a_stale_registration_at_the_current_cli_and_keeps_its_profile() {
        let mut env = EnvGuard::lock();
        let home = temp_home(&mut env);
        let log = fake_clients(&mut env, home.path());
        write_claude_entry(
            home.path(),
            serde_json::json!({
                "command": "/gone/archductor",
                "args": ["mcp", "serve", "--profile", "session"],
                "env": { "A": "1" },
            }),
        );
        write_codex_entry(
            home.path(),
            "command = \"/gone/archductor\"\nargs = [\"mcp\", \"serve\", \"--profile\", \"full\"]",
        );

        let outcomes = repair_archductor_mcp(Path::new("/new/archductor"));

        assert!(outcomes.iter().all(|outcome| outcome.ok), "{outcomes:?}");
        assert_eq!(
            calls(&log),
            [
                "claude mcp remove --scope user archductor",
                "claude mcp add --scope user archductor --env A=1 -- /new/archductor mcp serve --profile session",
                "codex mcp remove archductor",
                "codex mcp add archductor -- /new/archductor mcp serve --profile full",
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn repair_leaves_absent_working_disabled_and_foreign_registrations_alone() {
        let mut env = EnvGuard::lock();
        let home = temp_home(&mut env);
        let log = fake_clients(&mut env, home.path());
        let new = Path::new("/new/archductor");

        assert!(repair_archductor_mcp(new).is_empty());

        let working = home.path().join("archductor");
        std::fs::write(&working, b"").unwrap();
        write_claude_entry(
            home.path(),
            serde_json::json!({ "command": working, "args": ["mcp", "serve"] }),
        );
        write_codex_entry(
            home.path(),
            "command = \"archductor\"\nargs = [\"mcp\", \"serve\"]",
        );
        assert!(repair_archductor_mcp(new).is_empty());

        // Something else under our name, and a server the user switched off.
        write_claude_entry(
            home.path(),
            serde_json::json!({ "command": "/gone/wrapper", "args": ["go"] }),
        );
        write_codex_entry(
            home.path(),
            "command = \"/gone/archductor\"\nargs = [\"mcp\", \"serve\"]\nenabled = false",
        );
        assert!(repair_archductor_mcp(new).is_empty());
        assert_eq!(calls(&log), Vec::<String>::new());
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_repair_puts_the_old_registration_back() {
        let mut env = EnvGuard::lock();
        let home = temp_home(&mut env);
        let log = fake_clients(&mut env, home.path());
        write_codex_entry(
            home.path(),
            "command = \"/gone/archductor\"\nargs = [\"mcp\", \"serve\"]",
        );

        let outcomes = repair_archductor_mcp(Path::new("/refused/archductor"));

        assert_eq!(outcomes.len(), 1);
        assert!(!outcomes[0].ok, "{outcomes:?}");
        // Still there, so the next daemon start can try again.
        assert_eq!(
            calls(&log).last().unwrap(),
            "codex mcp add archductor -- /gone/archductor mcp serve"
        );
    }

    /// Every warning or error emitted on this thread, one line each: the
    /// message, then its fields as ` name=value`.
    #[derive(Clone, Default)]
    struct Warnings(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl tracing::Subscriber for Warnings {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= tracing::Level::WARN
        }

        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            struct Line(String, String);
            impl tracing::field::Visit for Line {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    } else {
                        self.1 += &format!(" {}={value:?}", field.name());
                    }
                }
            }
            let mut line = Line(String::new(), String::new());
            event.record(&mut line);
            self.0.lock().unwrap().push(line.0 + &line.1);
        }

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    fn warnings(body: impl FnOnce()) -> Vec<String> {
        let warnings = Warnings::default();
        tracing::subscriber::with_default(warnings.clone(), body);
        let lines = warnings.0.lock().unwrap().clone();
        lines
    }

    #[cfg(unix)]
    #[test]
    fn a_rollback_that_also_fails_is_reported() {
        let mut env = EnvGuard::lock();
        let home = temp_home(&mut env);
        let log = fake_clients(&mut env, home.path());
        write_codex_entry(
            home.path(),
            "command = \"/gone/refused-archductor\"\nargs = [\"mcp\", \"serve\"]",
        );

        let lines = warnings(|| {
            repair_archductor_mcp(Path::new("/new/refused/archductor"));
        });

        // Both the repair and the rollback were tried, and both refused.
        assert_eq!(
            calls(&log),
            [
                "codex mcp remove archductor",
                "codex mcp add archductor -- /new/refused/archductor mcp serve",
                "codex mcp add archductor -- /gone/refused-archductor mcp serve",
            ]
        );
        let reported: Vec<_> = lines
            .iter()
            .filter(|line| {
                line.starts_with(
                    "could not put a stale Archductor MCP registration back: this client now \
                     has no Archductor entry, so the next start will not retry",
                )
            })
            .collect();
        assert_eq!(reported.len(), 1, "{lines:?}");
        assert!(reported[0].contains(" client=\"codex\""), "{lines:?}");
    }

    #[test]
    fn parse_claude_json_extracts_server_names() {
        let json =
            r#"{"mcpServers": {"filesystem": {"command": "npx"}, "github": {"command": "npx"}}}"#;
        let servers = parse_claude_json_servers(json, "~/.claude.json".to_owned());
        let names: Vec<_> = servers.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"filesystem"), "got: {names:?}");
        assert!(names.contains(&"github"), "got: {names:?}");
    }

    #[test]
    fn parse_toml_mcp_reads_section_keys() {
        let toml = "[mcp_servers]\nfilesystem = {}\ngithub = {}\n";
        let servers = parse_toml_mcp_keys(toml, "~/.codex/config.toml");
        let names: Vec<_> = servers.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"filesystem"));
        assert!(names.contains(&"github"));
    }

    #[test]
    fn auth_detection_uses_api_keys_without_home_directory() {
        let mut env = EnvGuard::lock();
        let temp = tempfile::tempdir().unwrap();
        env.remove("HOME");
        env.remove("USERPROFILE");
        env.set("OPENAI_API_KEY", "test-openai");
        env.set("ANTHROPIC_API_KEY", "test-anthropic");

        let status = workspace_mcp_status_with_settings(temp.path(), None);
        drop(env);

        assert!(status.codex_authenticated);
        assert!(status.claude_authenticated);
    }

    #[test]
    fn archductor_cli_resolves_from_the_daemon_binary_beside_it() {
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path();
        let cli = bin.join(super::archductor_file_name());
        std::fs::write(&cli, b"").unwrap();
        let daemon = bin.join(if cfg!(windows) {
            "archcar.exe"
        } else {
            "archcar"
        });
        std::fs::write(&daemon, b"").unwrap();

        // The daemon must hand out the CLI beside it, never itself.
        assert_eq!(super::archductor_cli_beside(&daemon), Some(cli.clone()));
        // The CLI registering itself keeps working.
        assert_eq!(super::archductor_cli_beside(&cli), Some(cli));
    }

    #[test]
    fn archductor_cli_is_not_guessed_when_no_sibling_exists() {
        let temp = tempfile::tempdir().unwrap();
        let daemon = temp.path().join("archcar");
        std::fs::write(&daemon, b"").unwrap();

        assert_eq!(super::archductor_cli_beside(&daemon), None);
    }
}
