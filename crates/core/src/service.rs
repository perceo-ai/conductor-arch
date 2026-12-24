//! Native background service installation for the archcar daemon.
//!
//! Archductor's daemon has to be running for the app, the CLI, and MCP clients
//! to work, so it should be the OS's job to keep it up rather than something a
//! user restarts by hand. This module writes a per-user service definition in
//! whatever the platform actually uses — launchd on macOS, a systemd user unit
//! on Linux, a Task Scheduler logon task on Windows — and loads/starts it.
//!
//! Per-user, not system-wide, on purpose: the daemon runs as the user, touches
//! that user's repositories, and needs no root.
//!
//! Two things make the headless case different from the desktop case, and both
//! are handled here rather than left to the operator:
//!
//! - **The service outlives the session.** systemd tears a user manager down
//!   when the last login session ends, so an SSH-installed unit dies at logout
//!   unless the user lingers. See [`ensure_boot_persistence`].
//! - **The service does not inherit your shell.** launchd hands a job
//!   `/usr/bin:/bin:/usr/sbin:/sbin`; a systemd user unit is barely richer.
//!   Neither can see Homebrew, a version manager, or `~/.local/bin`, so the
//!   daemon reports "running" and then fails every session with "command not
//!   found". See [`service_path_env`].

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::archcar::remote;
use crate::paths::AppPaths;

/// Reverse-DNS label for launchd; also the systemd unit stem.
pub const SERVICE_LABEL: &str = "ai.perceo.archductor.archcar";
pub const SYSTEMD_UNIT_NAME: &str = "archductor-archcar.service";
/// Task Scheduler path. The leading folder keeps it out of the root listing.
pub const WINDOWS_TASK_NAME: &str = "\\Archductor\\archcar";
const WINDOWS_LAUNCHER_NAME: &str = "archcar-service.cmd";

/// Absolute PATH entries a login shell almost always has and a service manager
/// almost never does. Used as a backstop when the login-shell probe cannot run.
const LOGIN_PATH_HINTS: &[&str] = &[
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/usr/local/bin",
    "/usr/local/sbin",
    "/usr/bin",
    "/bin",
    "/usr/sbin",
    "/sbin",
];

/// The same backstop, relative to the user's home: where the agent CLIs and
/// the JS/Rust/Go toolchains actually install their binaries.
const LOGIN_PATH_HOME_HINTS: &[&str] = &[
    ".local/bin",
    ".local/share/pnpm",
    ".cargo/bin",
    ".bun/bin",
    ".deno/bin",
    ".npm-global/bin",
    ".volta/bin",
    ".yarn/bin",
    "go/bin",
    "bin",
];

/// Shells whose `-l -c` prints a colon-joined `$PATH`. `fish` and `nu` are
/// deliberately absent: their `$PATH` is a list and would expand to something
/// this code would happily write into a unit and then not understand.
const POSIX_LOGIN_SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "mksh", "ash", "busybox"];
const SERVICE_PASSTHROUGH_ENV: &[&str] = &[
    "ARCHDUCTOR_APNS_TEAM_ID",
    "ARCHDUCTOR_APNS_KEY_ID",
    "ARCHDUCTOR_APNS_KEY_PATH",
    "ARCHDUCTOR_APNS_TOPIC",
    "ARCHDUCTOR_APNS_ENV",
    "ARCHDUCTOR_APNS_ENDPOINT",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceManager {
    Launchd,
    Systemd,
    /// Windows Task Scheduler. A per-user logon task, not an SCM service:
    /// a real service needs an administrator and a service-control handler
    /// compiled into archcar, and buys nothing a logon task does not already
    /// give a tool that runs as one user against that user's repositories.
    ScheduledTask,
    /// No supported per-user service manager on this platform.
    Unsupported,
}

impl ServiceManager {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Launchd => "launchd",
            Self::Systemd => "systemd",
            Self::ScheduledTask => "scheduled-task",
            Self::Unsupported => "unsupported",
        }
    }

    pub fn detect() -> Self {
        if cfg!(target_os = "macos") {
            Self::Launchd
        } else if cfg!(target_os = "linux") {
            Self::Systemd
        } else if cfg!(windows) {
            Self::ScheduledTask
        } else {
            Self::Unsupported
        }
    }

    /// What the service manager gives a job that sets no PATH of its own.
    /// Reported by `service doctor` when the installed unit predates PATH
    /// recording, so the diagnosis matches what the daemon actually sees.
    pub fn default_path(self) -> String {
        match self {
            Self::Launchd => "/usr/bin:/bin:/usr/sbin:/sbin".to_owned(),
            Self::Systemd => {
                "/usr/local/bin:/usr/local/sbin:/usr/bin:/usr/sbin:/bin:/sbin".to_owned()
            }
            // A scheduled task inherits the user's registry environment, which
            // is close to a login shell's but misses anything a profile script
            // adds. There is no fixed string to quote, so report the process's.
            Self::ScheduledTask | Self::Unsupported => std::env::var("PATH").unwrap_or_default(),
        }
    }

    /// The path separator for this platform's PATH, for splitting the recorded
    /// value back apart.
    pub fn path_separator(self) -> char {
        match self {
            Self::ScheduledTask => ';',
            _ => ':',
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub manager: String,
    /// Whether a unit/plist written by archductor exists.
    pub installed: bool,
    /// Whether the service manager reports it as loaded/running.
    pub running: bool,
    pub unit_path: Option<String>,
    /// Address the installed service listens on, when it was installed with a
    /// remote listener.
    pub listen: Option<String>,
    /// Whether the daemon survives the installing user logging out. False is a
    /// real answer, not an error: a launchd *agent* starts at login by design.
    #[serde(default)]
    pub boot_persistent: bool,
    /// The PATH recorded in the unit, when it records one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Conditions the operator has to know about but that did not fail the
    /// operation — an un-lingered systemd user manager, a login-scoped agent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallService {
    /// Address for the token-guarded TCP listener. `None` keeps the address
    /// the installed service already listens on, and installs a first-time
    /// service with only its local endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listen: Option<String>,
    /// Path to the archcar binary. Defaults to the one beside this executable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archcar_path: Option<String>,
    /// Install with no TCP listener even if the installed service has one.
    /// Leaving `listen` out used to mean this, which is how a reinstall for
    /// an unrelated reason silently cut off every phone and remote client.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_listen: bool,
}

pub fn unit_path(paths: &AppPaths, manager: ServiceManager) -> Option<PathBuf> {
    let home = crate::platform::home_dir()?;
    match manager {
        ServiceManager::Launchd => Some(
            home.join("Library/LaunchAgents")
                .join(format!("{SERVICE_LABEL}.plist")),
        ),
        ServiceManager::Systemd => Some(
            crate::platform::home_dir()
                .map(|home| home.join(".config/systemd/user"))
                .unwrap_or_else(|| paths.config_dir.join("systemd/user"))
                .join(SYSTEMD_UNIT_NAME),
        ),
        // The task itself lives in the Task Scheduler store, which is not a
        // file. The launcher script is the part archductor owns and the part
        // that carries the environment, so it is what `installed` keys off and
        // what `status`/`doctor` read the recorded PATH back out of.
        ServiceManager::ScheduledTask => Some(paths.config_dir.join(WINDOWS_LAUNCHER_NAME)),
        ServiceManager::Unsupported => None,
    }
}

/// Companion to the launcher: the registered task definition, kept beside it so
/// a confused install can be inspected rather than only queried.
fn windows_task_xml_path(paths: &AppPaths) -> PathBuf {
    paths.config_dir.join("archcar-service.xml")
}

/// Locate the archcar binary: an explicit path, then a sibling of the running
/// executable, then `PATH`.
pub fn resolve_archcar_binary(explicit: Option<&str>) -> Result<PathBuf> {
    if let Some(path) = explicit.map(PathBuf::from) {
        anyhow::ensure!(path.exists(), "archcar binary {} not found", path.display());
        return Ok(path);
    }
    if let Some(sibling) = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name(archcar_file_name()))
        .filter(|path| path.exists())
    {
        return Ok(sibling);
    }
    which_archcar()
        .context("could not find the archcar binary; pass --archcar-path or put archcar on PATH")
}

fn archcar_file_name() -> &'static str {
    if cfg!(windows) {
        "archcar.exe"
    } else {
        "archcar"
    }
}

fn which_archcar() -> Result<PathBuf> {
    let path_var = std::env::var_os("PATH").context("PATH is not set")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(archcar_file_name()))
        .find(|candidate| candidate.exists())
        .context("archcar is not on PATH")
}

/// Refuse to point a service unit at a binary that disappears with the current
/// process. An AppImage is mounted at `/tmp/.mount_XXXX` only while it runs, so
/// a unit written from inside one works until the next restart and then fails
/// with a bare "No such file or directory" nobody can trace back to here.
fn ensure_durable_binary(binary: &Path) -> Result<()> {
    let text = binary.to_string_lossy();
    let windows_temp =
        text.contains("\\AppData\\Local\\Temp\\") || text.contains("\\Windows\\Temp\\");
    let temporary = text.contains("/.mount_")
        || text.starts_with("/tmp/")
        || text.starts_with("/private/var/folders/")
        || windows_temp;
    anyhow::ensure!(
        !temporary,
        "{} is inside a temporary mount (an AppImage or an extracted archive), so a service unit \
         pointing at it would break on the next restart.\nInstall the tarball or the .deb/.rpm, or \
         pass --archcar-path pointing at a permanent copy of archcar.",
        binary.display()
    );
    Ok(())
}

/// Write the service definition and start it. Returns the resulting status.
///
/// `current_listen` is the TCP address the calling daemon has already bound,
/// when the caller is itself a running daemon. It decides whether the local
/// socket already being taken is worth warning about.
pub fn install(
    paths: &AppPaths,
    input: &InstallService,
    current_listen: Option<std::net::SocketAddr>,
) -> Result<ServiceStatus> {
    let manager = ServiceManager::detect();
    anyhow::ensure!(
        manager != ServiceManager::Unsupported,
        "no supported per-user service manager on this platform; run `archcar` yourself or add it to your login items"
    );
    let unit_path = unit_path(paths, manager).context("could not resolve the service unit path")?;
    let binary = resolve_archcar_binary(input.archcar_path.as_deref())?;
    ensure_durable_binary(&binary)?;
    // What is installed now, read before it is overwritten: a reinstall
    // changes what it was asked to change and keeps the rest.
    let installed = read_installed_unit(&unit_path)?;
    let listen_addr = match requested_listen(input, &installed)? {
        Some(value) => Some(remote::parse_listen_addr(&value)?),
        None => None,
    };
    let listen = listen_addr.map(|addr| addr.to_string());
    let path_env = service_path_env();
    let mut extra_env = service_extra_env();
    extra_env.extend(pinned_xdg_env());
    extra_env.extend(installed.shell_overrides(&extra_env));
    let extra_env = installed.carry_env_into(extra_env);

    if let Some(parent) = unit_path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("create service directory {}", parent.display()))?;
    }
    std::fs::create_dir_all(&paths.logs_dir)?;
    let contents = match manager {
        ServiceManager::Launchd => launchd_plist_with_limits(
            &binary,
            listen.as_deref(),
            &paths.logs_dir,
            &path_env,
            &extra_env,
            installed.launchd_file_limits(),
        ),
        ServiceManager::Systemd => systemd_unit_with_limit(
            &binary,
            listen.as_deref(),
            &path_env,
            &extra_env,
            &installed.systemd_file_limit(),
        ),
        ServiceManager::ScheduledTask => {
            windows_launcher_script(&binary, listen.as_deref(), &path_env, &extra_env)
        }
        ServiceManager::Unsupported => unreachable!(),
    };
    std::fs::write(&unit_path, contents)
        .with_context(|| format!("write service unit {}", unit_path.display()))?;
    if manager == ServiceManager::ScheduledTask {
        let xml_path = windows_task_xml_path(paths);
        let xml = windows_task_xml(&unit_path, &current_user_name());
        std::fs::write(&xml_path, utf16le_with_bom(&xml))
            .with_context(|| format!("write task definition {}", xml_path.display()))?;
    }

    // A listener means a token has to exist before the daemon starts.
    if listen.is_some() {
        remote::ensure_token(paths)?;
    }
    // Linger before start, not after: enabling it is what brings the systemd
    // user manager up, and without a running manager `systemctl --user` has no
    // bus to talk to. That is the difference between this working from an SSH
    // login (where PAM already started one) and from a provisioning script,
    // cron job, or container exec, where nothing has.
    let mut warnings = Vec::new();
    let boot_persistent = ensure_boot_persistence(manager, &mut warnings);
    if let Some(warning) = socket_conflict_warning(paths, listen_addr, current_listen) {
        warnings.push(warning);
    }
    let detail = match start_service(manager, &unit_path) {
        Ok(detail) => detail,
        Err(err) => return Err(explain_start_failure(err, manager, boot_persistent)),
    };
    // Saved outside the unit file so an app-spawned daemon serves the same
    // address. Without this, remote access only worked when the service won
    // the race for the local socket, which it loses whenever the desktop app
    // is already running.
    //
    // Written only once the service is actually up: a failed install reports
    // that remote access is off, and a saved address here would quietly
    // contradict it the next time the desktop app spawned its own daemon.
    let previous_listen = remote::load_listen_addr(paths).and_then(|result| result.ok());
    remote::save_listen_addr(paths, listen_addr.as_ref())?;
    if listen_addr.is_none() {
        if let Some(warning) = live_listener_warning(previous_listen) {
            warnings.push(warning);
        }
    }
    Ok(ServiceStatus {
        manager: manager.as_str().to_owned(),
        installed: true,
        running: true,
        unit_path: Some(unit_path.display().to_string()),
        listen,
        boot_persistent,
        path: Some(path_env),
        warnings,
        detail,
    })
}

pub fn uninstall(paths: &AppPaths) -> Result<ServiceStatus> {
    let manager = ServiceManager::detect();
    let unit_path = unit_path(paths, manager);
    let mut detail = String::new();
    if let Some(path) = unit_path.as_ref().filter(|path| path.exists()) {
        detail = stop_service(manager, path).unwrap_or_default();
        std::fs::remove_file(path)
            .with_context(|| format!("remove service unit {}", path.display()))?;
        if manager == ServiceManager::Systemd {
            let _ = systemctl_user(&["daemon-reload"]);
        }
    }
    let previous_listen = remote::load_listen_addr(paths).and_then(|result| result.ok());
    remote::save_listen_addr(paths, None)?;
    let warnings = live_listener_warning(previous_listen)
        .map(|warning| vec![warning])
        .unwrap_or_default();
    Ok(ServiceStatus {
        manager: manager.as_str().to_owned(),
        installed: false,
        running: false,
        unit_path: unit_path.map(|path| path.display().to_string()),
        listen: None,
        boot_persistent: false,
        path: None,
        // Linger is deliberately left alone: the user may have enabled it for
        // their own reasons, and turning it off would stop unrelated services.
        warnings,
        detail: if detail.is_empty() {
            "service removed".to_owned()
        } else {
            detail
        },
    })
}

pub fn status(paths: &AppPaths) -> Result<ServiceStatus> {
    let manager = ServiceManager::detect();
    let unit_path = unit_path(paths, manager);
    let installed = unit_path.as_ref().is_some_and(|path| path.exists());
    let contents = unit_path
        .as_ref()
        .filter(|path| path.exists())
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let listen = env_from_unit(&contents, remote::LISTEN_ENV);
    let path = env_from_unit(&contents, "PATH");
    let (running, detail) = if !installed {
        (false, "not installed".to_owned())
    } else {
        match manager {
            ServiceManager::Launchd => {
                let running = launchd_loaded();
                (
                    running,
                    if running {
                        "loaded in launchd".to_owned()
                    } else {
                        "installed but not loaded".to_owned()
                    },
                )
            }
            ServiceManager::Systemd => {
                // `is-active` exits non-zero for an inactive unit while still
                // printing the state, which is the answer being asked for — so
                // read stdout rather than treating the status as a failure.
                let state = systemctl_user_state(SYSTEMD_UNIT_NAME);
                (state == "active", format!("systemd reports {state}"))
            }
            ServiceManager::ScheduledTask => {
                let state = scheduled_task_state();
                (
                    state == "Running",
                    format!("Task Scheduler reports {state}"),
                )
            }
            ServiceManager::Unsupported => (false, "unsupported platform".to_owned()),
        }
    };
    let mut warnings = Vec::new();
    let boot_persistent = installed && report_boot_persistence(manager, &mut warnings);
    if installed && path.is_none() {
        warnings.push(format!(
            "this unit records no PATH, so the daemon runs with the service manager's default \
             ({}). Reinstall with `archductor service install` to bake in your shell's PATH.",
            manager.default_path()
        ));
    }
    if installed && manager == ServiceManager::Launchd {
        warnings.extend(launchd_priority_warning(&contents));
    }
    Ok(ServiceStatus {
        manager: manager.as_str().to_owned(),
        installed,
        running,
        unit_path: unit_path.map(|path| path.display().to_string()),
        listen,
        boot_persistent,
        path,
        warnings,
        detail,
    })
}

// --- Who owns the local endpoint --------------------------------------------

/// The installed service unit that owns `endpoint`, when there is one.
///
/// A client that finds no daemon listening must not start its own while a
/// service manager is responsible for that endpoint: the service may only be
/// restarting (`launchctl kickstart -k`, an app update), and a client-spawned
/// daemon that wins the race keeps the socket from then on. The service then
/// crash-loops on "already has a live listener", and the orphan goes on
/// serving whatever binary it was started from across app updates.
///
/// Only launchd and systemd units count: they are the managers that restart
/// archcar on their own. The unit serves the endpoint of the state dir it
/// records (see [`service_endpoint_from_unit`]), so a client pointed at another
/// state dir (a dev instance, a test) still spawns its own daemon.
pub fn installed_service_for_endpoint(endpoint: &Path) -> Option<PathBuf> {
    let manager = ServiceManager::detect();
    let unit = unit_path(&AppPaths::service_default(), manager)?;
    let contents = std::fs::read_to_string(&unit).ok();
    let service_endpoint =
        service_endpoint_from_unit(contents.as_deref(), &AppPaths::service_default().state_dir)?;
    service_owns_endpoint(manager, contents.is_some(), endpoint, &service_endpoint).then_some(unit)
}

/// The endpoint the daemon an installed unit starts actually serves.
///
/// `install` pins `XDG_STATE_HOME` into the unit, overriding whatever the
/// service manager's own environment (`environment.d`, `systemctl --user
/// import-environment`) would hand the daemon, so the recorded value is the
/// truth. A unit written before that pinning existed carries no such key and
/// falls back to `default_state_dir`, the `HOME`-derived
/// [`AppPaths::service_default`] state dir.
///
/// Either way, a state dir deep enough for the hashed socket fallback is
/// resolved against the unit's pinned `XDG_RUNTIME_DIR`, never this
/// process's: a client with a different runtime dir must not wait on a socket
/// the daemon never serves. `None` when the unit pins no runtime dir for such
/// a state dir, since the daemon's socket then depends on its temp dir, which
/// nothing records.
fn service_endpoint_from_unit(contents: Option<&str>, default_state_dir: &Path) -> Option<PathBuf> {
    let state_dir = match contents.and_then(|contents| env_from_unit(contents, "XDG_STATE_HOME")) {
        Some(state_home) => PathBuf::from(state_home).join("archductor"),
        None => default_state_dir.to_path_buf(),
    };
    let runtime_dir = contents
        .and_then(|contents| env_from_unit(contents, "XDG_RUNTIME_DIR"))
        .map(PathBuf::from);
    crate::paths::archcar_endpoint_with_runtime_dir(&state_dir, runtime_dir.as_deref())
}

/// The decision behind [`installed_service_for_endpoint`], free of the
/// filesystem and the platform so it can be tested on any of them.
pub fn service_owns_endpoint(
    manager: ServiceManager,
    unit_installed: bool,
    endpoint: &Path,
    service_endpoint: &Path,
) -> bool {
    matches!(manager, ServiceManager::Launchd | ServiceManager::Systemd)
        && unit_installed
        && endpoint == service_endpoint
}

/// Whether this process was started by archductor's own service unit, as
/// opposed to by a client, the desktop app, or a shell.
///
/// launchd names the job in `XPC_SERVICE_NAME` and is the direct parent of
/// what it starts (pid 1). The variable alone is not enough: everything the
/// daemon runs (agents, and the CLI those agents call) inherits it. systemd
/// puts the unit's processes in a cgroup named after the unit.
pub fn started_by_service_manager() -> bool {
    #[cfg(unix)]
    {
        let xpc_service = std::env::var("XPC_SERVICE_NAME").ok();
        let cgroup = if cfg!(target_os = "linux") {
            std::fs::read_to_string("/proc/self/cgroup").ok()
        } else {
            None
        };
        is_service_managed_process(
            xpc_service.as_deref(),
            std::os::unix::process::parent_id(),
            cgroup.as_deref(),
        )
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// The decision behind [`started_by_service_manager`].
pub fn is_service_managed_process(
    xpc_service_name: Option<&str>,
    parent_pid: u32,
    cgroup: Option<&str>,
) -> bool {
    let launchd = xpc_service_name == Some(SERVICE_LABEL) && parent_pid == 1;
    let systemd = cgroup.is_some_and(|cgroup| {
        cgroup
            .lines()
            .any(|line| line.trim_end().ends_with(&format!("/{SYSTEMD_UNIT_NAME}")))
    });
    launchd || systemd
}

// --- Boot persistence ----------------------------------------------------

/// Make the daemon survive the installing session ending, and say plainly when
/// it cannot.
///
/// systemd stops a user manager once the user's last session closes, which on a
/// server means archcar dies the moment the SSH connection does. `enable-linger`
/// is the fix and it is per-user, so it belongs in install rather than in a
/// README step every user would skip.
///
/// launchd has no equivalent for an *agent*: `~/Library/LaunchAgents` loads at
/// login by design, and starting at boot requires a root-owned LaunchDaemon in
/// `/Library/LaunchDaemons`. Rather than silently install something narrower
/// than advertised, this returns false and explains.
fn ensure_boot_persistence(manager: ServiceManager, warnings: &mut Vec<String>) -> bool {
    match manager {
        ServiceManager::Systemd => {
            if linger_enabled() {
                return true;
            }
            match run(&["loginctl", "enable-linger", &current_user_name()]) {
                Ok(_) => true,
                Err(err) => {
                    warnings.push(format!(
                        "could not enable linger for this user ({err}). systemd stops your user \
                         manager when your last session ends, so archcar will exit when you log \
                         out. Fix it with: sudo loginctl enable-linger {}",
                        current_user_name()
                    ));
                    false
                }
            }
        }
        ServiceManager::Launchd => {
            warnings.push(LAUNCHD_LOGIN_SCOPE_WARNING.to_owned());
            false
        }
        ServiceManager::ScheduledTask => {
            warnings.push(SCHEDULED_TASK_LOGON_SCOPE_WARNING.to_owned());
            false
        }
        ServiceManager::Unsupported => false,
    }
}

/// Read-only counterpart to [`ensure_boot_persistence`], for `status`.
fn report_boot_persistence(manager: ServiceManager, warnings: &mut Vec<String>) -> bool {
    match manager {
        ServiceManager::Systemd => {
            if linger_enabled() {
                true
            } else {
                warnings.push(format!(
                    "linger is off for this user, so systemd will stop archcar when your last \
                     login session ends. Fix it with: loginctl enable-linger {}",
                    current_user_name()
                ));
                false
            }
        }
        ServiceManager::Launchd => {
            warnings.push(LAUNCHD_LOGIN_SCOPE_WARNING.to_owned());
            false
        }
        ServiceManager::ScheduledTask => {
            warnings.push(SCHEDULED_TASK_LOGON_SCOPE_WARNING.to_owned());
            false
        }
        ServiceManager::Unsupported => false,
    }
}

/// Turn systemd's bare bus error into the diagnosis it actually is.
///
/// "Failed to connect to bus" means there is no per-user systemd manager to
/// talk to. On a headless box that is almost always because linger is off *and*
/// the caller has no login session — which is exactly the pair of conditions
/// this installer just checked, so it can say so instead of leaving the
/// operator to work out that a D-Bus message is really about `loginctl`.
fn explain_start_failure(
    err: anyhow::Error,
    manager: ServiceManager,
    boot_persistent: bool,
) -> anyhow::Error {
    let no_bus = err.to_string().contains("Failed to connect to bus");
    if manager != ServiceManager::Systemd || !no_bus {
        return err;
    }
    if boot_persistent {
        // Linger is on and there is still no bus: the user manager has been
        // asked for but has not finished starting. `enable-linger` immediately
        // followed by `service setup` is the ordinary way to hit this, and the
        // bare D-Bus error gives no hint that waiting is all it takes.
        return anyhow::anyhow!(
            "{err}\n\n\
             Linger is enabled for {user}, but the systemd user manager has not started yet — it \
             comes up a moment after linger is enabled, or at the next login. Start it now and \
             rerun `archductor service install`:\n\
             \n    sudo systemctl start user@{uid}",
            user = current_user_name(),
            uid = current_uid()
        );
    }
    anyhow::anyhow!(
        "{err}\n\n\
         There is no systemd user manager for this account, so `systemctl --user` has nothing to \
         talk to. Enabling linger starts one and keeps it running after you log out:\n\
         \n    sudo loginctl enable-linger {user}\n\n\
         Then rerun `archductor service install`. Enabling it from an active SSH login usually \
         needs no sudo; a provisioning script or `docker exec` has no session, which is why it \
         was refused here.",
        user = current_user_name()
    )
}

const LAUNCHD_LOGIN_SCOPE_WARNING: &str =
    "a launchd agent starts when this user logs in, not at boot. On a headless Mac, log in once \
     after a reboot (or install a root-owned LaunchDaemon) before remote clients can connect.";

const SCHEDULED_TASK_LOGON_SCOPE_WARNING: &str =
    "this task starts when the user logs on, not at boot. Running it while logged off requires \
     storing the account password in Task Scheduler, which archductor will not do for you — set \
     \"Run whether user is logged on or not\" by hand if you need it.";

fn linger_enabled() -> bool {
    run(&[
        "loginctl",
        "show-user",
        &current_user_name(),
        "-p",
        "Linger",
    ])
    .map(|output| output.trim().ends_with("=yes"))
    // `loginctl show-user` fails outright with "User ID N is not logged in or
    // lingering" when there is no user manager — which is exactly the state
    // being diagnosed. Falling back to `false` there would tell someone to
    // enable linger that already has it on. The marker file is the durable
    // truth and is readable either way.
    .unwrap_or_else(|_| linger_marker_exists())
}

/// systemd records linger as an empty file per user under `/var/lib/systemd`.
fn linger_marker_exists() -> bool {
    Path::new("/var/lib/systemd/linger")
        .join(current_user_name())
        .exists()
}

/// The account name to put in a `loginctl` command.
///
/// `USER`/`LOGNAME` are set for a login shell and absent from the very contexts
/// that need this most — a provisioning script, a cron job, `docker exec` — so
/// fall back to asking the system before falling back to the bare uid. `loginctl`
/// accepts a uid, but "enable-linger 1000" is a worse thing to hand someone than
/// "enable-linger deploy".
fn current_user_name() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .or_else(|| {
            run(&["id", "-un"])
                .ok()
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty())
        })
        .unwrap_or_else(|| current_uid().to_string())
}

// --- The daemon's PATH ---------------------------------------------------

/// The PATH to bake into the service definition.
///
/// The user's own login shell is the only thing that knows where their tools
/// actually are, so ask it first; union in this process's PATH and the
/// well-known install locations behind it. Non-existent directories are dropped
/// so the recorded value stays honest and short.
pub fn service_path_env() -> String {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(path) = login_shell_path() {
        candidates.extend(std::env::split_paths(&path));
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path));
    }
    candidates.extend(LOGIN_PATH_HINTS.iter().map(PathBuf::from));
    if let Some(home) = crate::platform::home_dir() {
        candidates.extend(LOGIN_PATH_HOME_HINTS.iter().map(|dir| home.join(dir)));
    }
    let dirs = merge_path_dirs(candidates, |dir| dir.is_dir());
    std::env::join_paths(&dirs)
        .map(|joined| joined.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn service_extra_env() -> Vec<(String, String)> {
    SERVICE_PASSTHROUGH_ENV
        .iter()
        .filter_map(|key| {
            std::env::var(key)
                .ok()
                .map(|value| ((*key).to_owned(), value))
        })
        .filter(|(_, value)| !value.is_empty())
        .collect()
}

/// The XDG base directories this process resolves, pinned into the unit so the
/// daemon the service manager starts uses exactly these, whatever the manager's
/// own environment injects. Leaving them out of the unit does not clear an
/// inherited value.
fn pinned_xdg_env() -> Vec<(String, String)> {
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    pinned_xdg_env_for(&AppPaths::from_env(), runtime_dir.as_deref())
}

/// Each base directory is the parent of the `archductor` directory `paths`
/// resolved under it, so a variable that is unset pins its `HOME` default.
///
/// A state dir too deep for a direct socket puts the socket under
/// `XDG_RUNTIME_DIR`, so that is pinned too (when this process has one), and
/// clients can find the daemon's socket from the unit alone.
#[cfg(not(windows))]
fn pinned_xdg_env_for(paths: &AppPaths, runtime_dir: Option<&Path>) -> Vec<(String, String)> {
    let runtime_dir = runtime_dir
        .filter(|_| crate::paths::archcar_endpoint_needs_runtime_dir(&paths.state_dir))
        .filter(|dir| !dir.as_os_str().is_empty());
    [
        ("XDG_CONFIG_HOME", paths.config_dir.parent()),
        ("XDG_DATA_HOME", paths.data_dir.parent()),
        ("XDG_STATE_HOME", paths.state_dir.parent()),
        ("XDG_CACHE_HOME", paths.cache_dir.parent()),
        ("XDG_RUNTIME_DIR", runtime_dir),
    ]
    .into_iter()
    .filter_map(|(key, dir)| Some((key.to_owned(), dir?.to_str()?.to_owned())))
    .collect()
}

/// Windows resolves its directories from `APPDATA`/`LOCALAPPDATA`, not XDG.
#[cfg(windows)]
fn pinned_xdg_env_for(_paths: &AppPaths, _runtime_dir: Option<&Path>) -> Vec<(String, String)> {
    Vec::new()
}

/// First-seen order wins, so the login shell's own precedence is preserved and
/// the hint list only ever appends.
fn merge_path_dirs(candidates: Vec<PathBuf>, exists: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for dir in candidates {
        if dir.as_os_str().is_empty() || dirs.contains(&dir) || !exists(&dir) {
            continue;
        }
        dirs.push(dir);
    }
    dirs
}

/// Ask the user's login shell what PATH it builds. `-l -c` runs the login
/// profile without an interactive prompt. A shell that fails, is not a POSIX
/// shell, or prints nothing is not an error — the caller has backstops.
fn login_shell_path() -> Option<std::ffi::OsString> {
    if cfg!(windows) {
        return None;
    }
    let shell = crate::platform::shell_program();
    let name = shell.file_name()?.to_str()?.to_owned();
    if !POSIX_LOGIN_SHELLS.contains(&name.as_str()) {
        return None;
    }
    let output = Command::new(&shell)
        .args(["-l", "-c", "printf %s \"$PATH\""])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!value.is_empty()).then(|| std::ffi::OsString::from(value))
}

/// How long the probe below waits for the old listener to answer.
const LIVE_LISTENER_PROBE: std::time::Duration = std::time::Duration::from_millis(300);

/// The address to dial when checking whether `addr` is still being served.
///
/// A wildcard bind is not something a client can connect to, so probe the
/// loopback address of the same family instead — a daemon bound to `0.0.0.0`
/// answers there too.
fn dialable_addr(addr: std::net::SocketAddr) -> std::net::SocketAddr {
    if !addr.ip().is_unspecified() {
        return addr;
    }
    match addr {
        std::net::SocketAddr::V4(_) => {
            std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, addr.port()))
        }
        std::net::SocketAddr::V6(_) => {
            std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, addr.port()))
        }
    }
}

/// Warn when a daemon already running still owns the TCP listener.
///
/// Clearing the saved address only decides what the *next* daemon binds. A
/// daemon that bound the port at startup keeps serving it until it exits, so
/// reporting remote access as removed on its own would be false: the phone
/// that paired earlier still connects.
fn live_listener_warning(previous: Option<std::net::SocketAddr>) -> Option<String> {
    let addr = previous?;
    std::net::TcpStream::connect_timeout(&dialable_addr(addr), LIVE_LISTENER_PROBE).ok()?;
    Some(format!(
        "a daemon started earlier is still serving {addr}, so remote access stays reachable \
until it exits \u{2014} quit and reopen the desktop app, or stop that daemon"
    ))
}

/// Warn when the service cannot start serving the requested address yet.
///
/// Only one process can hold the local socket, and the service loses that race
/// to any daemon already running — normally the one the desktop app spawned on
/// demand. That daemon predates the listen address being saved, so it serves
/// no TCP at all, and the service restarts forever behind it. The address now
/// outlives any single process (see `remote::save_listen_addr`), so a restart
/// is all that is needed; say so rather than reporting a clean install and
/// leaving a phone unable to connect.
fn socket_conflict_warning(
    paths: &AppPaths,
    requested: Option<std::net::SocketAddr>,
    current_listen: Option<std::net::SocketAddr>,
) -> Option<String> {
    let requested = requested?;
    if current_listen == Some(requested) {
        return None;
    }
    let endpoint = paths.archcar_endpoint_path();
    crate::archcar::transport::connect(&endpoint).ok()?;
    Some(format!(
        "another archcar already holds {}, so the service cannot take over yet; \
it will serve {requested} once that daemon exits \u{2014} quit and reopen the \
desktop app, or stop the running daemon",
        endpoint.display()
    ))
}

// --- Service manager plumbing --------------------------------------------

fn start_service(manager: ServiceManager, unit_path: &Path) -> Result<String> {
    match manager {
        ServiceManager::Launchd => {
            // `bootout` first so a re-install replaces the old definition, in
            // every domain it might be sitting in.
            let unit = unit_path.display().to_string();
            for target in launchd_domain_targets() {
                let _ = run(&["launchctl", "bootout", &target, &unit]);
            }
            let mut last_error = None;
            for target in launchd_domain_targets() {
                match run(&["launchctl", "bootstrap", &target, &unit]) {
                    Ok(_) => return Ok(format!("bootstrapped {SERVICE_LABEL} into {target}")),
                    Err(err) => last_error = Some(err),
                }
            }
            run(&["launchctl", "load", "-w", &unit])
                .map(|_| format!("loaded {SERVICE_LABEL} into launchd"))
                .map_err(|err| last_error.unwrap_or(err))
        }
        ServiceManager::Systemd => {
            systemctl_user(&["daemon-reload"])?;
            systemctl_user(&["enable", SYSTEMD_UNIT_NAME])?;
            // `restart`, not `enable --now`: `--now` only *starts* a stopped
            // unit, so reinstalling over a running daemon rewrote the unit,
            // reported the new listen address, and left the old process serving
            // the old one. `restart` also starts a stopped unit, so it covers
            // the first install too.
            systemctl_user(&["restart", SYSTEMD_UNIT_NAME])
                .map(|_| format!("enabled and (re)started {SYSTEMD_UNIT_NAME}"))
        }
        ServiceManager::ScheduledTask => {
            // /F replaces an existing registration, so reinstall is idempotent.
            let xml = unit_path
                .with_file_name("archcar-service.xml")
                .display()
                .to_string();
            run(&[
                "schtasks",
                "/Create",
                "/TN",
                WINDOWS_TASK_NAME,
                "/XML",
                &xml,
                "/F",
            ])?;
            // End any instance still running the previous launcher first:
            // `MultipleInstancesPolicy=IgnoreNew` would otherwise make `/Run` a
            // no-op on a reinstall, leaving the old environment in place — the
            // same hole `systemctl --user enable --now` leaves on Linux.
            let _ = run(&["schtasks", "/End", "/TN", WINDOWS_TASK_NAME]);
            run(&["schtasks", "/Run", "/TN", WINDOWS_TASK_NAME])
                .map(|_| format!("registered and (re)started {WINDOWS_TASK_NAME}"))
        }
        ServiceManager::Unsupported => anyhow::bail!("unsupported platform"),
    }
}

/// Run a `systemctl --user` command so it can find the per-user manager.
///
/// `systemctl --user` reaches the manager over `$XDG_RUNTIME_DIR`. PAM sets
/// that for a login session and nothing sets it for a provisioning script, a
/// cron job, or a container exec — where the command then fails with "Failed to
/// connect to bus" even though the manager is running. Linger guarantees
/// `/run/user/<uid>` exists, so point at it when the environment does not.
fn systemctl_user(args: &[&str]) -> Result<String> {
    let mut command = Command::new("systemctl");
    command.arg("--user").args(args);
    with_user_runtime_dir(&mut command);
    finish(command, &format!("systemctl --user {}", args.join(" ")))
}

fn with_user_runtime_dir(command: &mut Command) {
    if std::env::var_os("XDG_RUNTIME_DIR").is_some() {
        return;
    }
    let runtime_dir = PathBuf::from(format!("/run/user/{}", current_uid()));
    if runtime_dir.is_dir() {
        command.env("XDG_RUNTIME_DIR", &runtime_dir);
    }
}

/// `systemctl --user is-active`, read for its output rather than its exit code:
/// it prints the state on stdout and exits non-zero for anything but "active",
/// so "inactive" and "failed" are answers here, not failures.
fn systemctl_user_state(unit: &str) -> String {
    let mut command = Command::new("systemctl");
    command.args(["--user", "is-active", unit]);
    with_user_runtime_dir(&mut command);
    match command.output() {
        Ok(output) => {
            let state = String::from_utf8_lossy(&output.stdout).trim().to_owned();
            if state.is_empty() {
                "unknown".to_owned()
            } else {
                state
            }
        }
        Err(_) => "unknown".to_owned(),
    }
}

fn stop_service(manager: ServiceManager, unit_path: &Path) -> Result<String> {
    match manager {
        ServiceManager::Launchd => {
            let unit = unit_path.display().to_string();
            for target in launchd_domain_targets() {
                let _ = run(&["launchctl", "bootout", &target, &unit]);
            }
            let _ = run(&["launchctl", "unload", "-w", &unit]);
            Ok(format!("unloaded {SERVICE_LABEL}"))
        }
        ServiceManager::Systemd => {
            let _ = systemctl_user(&["disable", "--now", SYSTEMD_UNIT_NAME]);
            Ok(format!("disabled {SYSTEMD_UNIT_NAME}"))
        }
        ServiceManager::ScheduledTask => {
            // /End stops the running instance; /Delete removes the schedule.
            let _ = run(&["schtasks", "/End", "/TN", WINDOWS_TASK_NAME]);
            let _ = run(&["schtasks", "/Delete", "/TN", WINDOWS_TASK_NAME, "/F"]);
            Ok(format!("removed {WINDOWS_TASK_NAME}"))
        }
        ServiceManager::Unsupported => Ok(String::new()),
    }
}

/// The task's own view of itself. `schtasks /Query /FO LIST` prints a
/// `Status:` line — "Running" while the daemon is up, "Ready" when it is
/// registered but not currently executing.
fn scheduled_task_state() -> String {
    let Ok(output) = run(&[
        "schtasks",
        "/Query",
        "/TN",
        WINDOWS_TASK_NAME,
        "/FO",
        "LIST",
    ]) else {
        return "not registered".to_owned();
    };
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix("Status:"))
        .map(|state| state.trim().to_owned())
        .filter(|state| !state.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// launchd domains to try, in order.
///
/// `gui/<uid>` is the right home for a desktop Mac and is what a login session
/// gives you. Over SSH with nobody at the console there is no GUI domain, and
/// `bootstrap gui/501` fails with a bare I/O error — `user/<uid>` is the
/// headless equivalent, so try it second rather than reporting failure.
fn launchd_domain_targets() -> Vec<String> {
    let uid = current_uid();
    vec![format!("gui/{uid}"), format!("user/{uid}")]
}

/// True when launchd reports the label in any domain we might have used.
fn launchd_loaded() -> bool {
    if run(&["launchctl", "list"])
        .map(|output| output.lines().any(|line| line.contains(SERVICE_LABEL)))
        .unwrap_or(false)
    {
        return true;
    }
    launchd_domain_targets()
        .into_iter()
        .any(|target| run(&["launchctl", "print", &format!("{target}/{SERVICE_LABEL}")]).is_ok())
}

#[cfg(unix)]
fn current_uid() -> u32 {
    // SAFETY: getuid is always safe; it reads a process property.
    unsafe { libc_getuid() }
}

#[cfg(unix)]
unsafe fn libc_getuid() -> u32 {
    unsafe extern "C" {
        fn getuid() -> u32;
    }
    unsafe { getuid() }
}

#[cfg(not(unix))]
fn current_uid() -> u32 {
    0
}

fn run(args: &[&str]) -> Result<String> {
    let (program, rest) = args.split_first().context("empty command")?;
    let mut command = Command::new(program);
    command.args(rest);
    finish(command, &format!("{program} {}", rest.join(" ")))
}

fn finish(mut command: Command, label: &str) -> Result<String> {
    let output = command
        .output()
        .with_context(|| format!("run {}", label.split_whitespace().next().unwrap_or(label)))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("{label} failed: {}", stderr.trim().to_owned());
    }
    Ok(stdout)
}

// --- What a reinstall keeps ----------------------------------------------

/// The settings of an installed unit that a reinstall must carry over.
///
/// Install renders the unit from scratch, from this process's environment.
/// That is right for a first install and wrong for every later one: the
/// process reinstalling is rarely the one that installed. A reinstall run to
/// pick up one new key dropped the listen address a phone connects through,
/// the push-notification settings, and a raised file limit, because none of
/// them were in the environment of the shell that ran it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct InstalledUnit {
    /// Every environment variable the unit sets, in the unit's order.
    env: Vec<(String, String)>,
    /// launchd's `SoftResourceLimits` / `HardResourceLimits` `NumberOfFiles`.
    soft_files: Option<u64>,
    hard_files: Option<u64>,
    /// systemd's `LimitNOFILE=`, as written.
    systemd_files: Option<String>,
}

impl InstalledUnit {
    /// Read whichever of the three unit formats `contents` is. Only one of
    /// them ever matches, so there is no need to be told which.
    fn read(contents: &str) -> Self {
        let mut unit = Self::default();
        if let Some(dict) = plist_dict(contents, "EnvironmentVariables") {
            unit.env = plist_entries(dict);
        }
        let files = |limits: &str| {
            plist_dict(contents, limits)
                .map(plist_entries)
                .unwrap_or_default()
                .into_iter()
                .find(|(key, _)| key == "NumberOfFiles")
                .and_then(|(_, value)| value.trim().parse::<u64>().ok())
        };
        unit.soft_files = files("SoftResourceLimits");
        unit.hard_files = files("HardResourceLimits");
        for line in contents.lines().map(str::trim) {
            if let Some(assignment) = line.strip_prefix("Environment=") {
                unit.env.extend(systemd_env_assignments(assignment));
            } else if let Some(limit) = line.strip_prefix("LimitNOFILE=") {
                unit.systemd_files = Some(limit.trim().to_owned());
            } else if let Some(assignment) = line
                .strip_prefix("set \"")
                .and_then(|rest| rest.strip_suffix('"'))
            {
                if let Some((key, value)) = assignment.split_once('=') {
                    unit.env.push((key.to_owned(), value.to_owned()));
                }
            }
        }
        unit.env = dedupe_last_wins(unit.env);
        unit
    }

    /// Any variable this unit already carries that the current shell ALSO
    /// sets, read live: an explicit shell override belongs to the install
    /// running right now, not to whichever earlier install produced the
    /// carried-forward value. Scoped to keys the unit already has — this does
    /// not go slurping unrelated/new variables out of the environment into a
    /// file on disk, it only lets a live override win over a stale one, which
    /// is exactly what `docs/guides/remote-daemon.md` already promises.
    fn shell_overrides(&self, already_resolved: &[(String, String)]) -> Vec<(String, String)> {
        self.env
            .iter()
            .filter(|(key, _)| key != "PATH" && key != remote::LISTEN_ENV)
            .filter(|(key, _)| !already_resolved.iter().any(|(k, _)| k == key))
            .filter_map(|(key, _)| {
                std::env::var(key)
                    .ok()
                    .filter(|value| !value.is_empty())
                    .map(|value| (key.clone(), value))
            })
            .collect()
    }

    fn listen(&self) -> Option<&str> {
        self.env
            .iter()
            .find(|(key, value)| key == remote::LISTEN_ENV && !value.is_empty())
            .map(|(_, value)| value.as_str())
    }

    /// `fresh` (what this install worked out for itself) plus every variable
    /// the installed unit sets that `fresh` does not. A fresh value wins: it
    /// is what the person running the install has now. `PATH` and the listen
    /// address are not carried here because install decides each on its own.
    fn carry_env_into(&self, mut fresh: Vec<(String, String)>) -> Vec<(String, String)> {
        for (key, value) in &self.env {
            let decided_elsewhere = key == "PATH" || key == remote::LISTEN_ENV;
            if decided_elsewhere || value.is_empty() || fresh.iter().any(|(k, _)| k == key) {
                continue;
            }
            fresh.push((key.clone(), value.clone()));
        }
        fresh
    }

    /// The installed limits where they are higher than the ones install
    /// writes, never lower.
    fn launchd_file_limits(&self) -> (u64, u64) {
        let keep = |installed: Option<u64>| {
            installed
                .unwrap_or(SERVICE_NUMBER_OF_FILES)
                .max(SERVICE_NUMBER_OF_FILES)
        };
        let soft = keep(self.soft_files);
        // A hard limit under the soft one is a plist launchd rejects.
        (soft, keep(self.hard_files).max(soft))
    }

    /// The installed `LimitNOFILE` (`infinity`, a number, or `soft:hard`)
    /// with each component raised to at least what install writes, never
    /// lowered. A low soft limit does not cost the installed hard one.
    fn systemd_file_limit(&self) -> String {
        let ours = SERVICE_NUMBER_OF_FILES;
        let Some(installed) = self.systemd_files.as_deref() else {
            return ours.to_string();
        };
        match installed.split_once(':') {
            Some((soft, hard)) => {
                let (Some(soft), Some(hard)) =
                    (systemd_limit_component(soft), systemd_limit_component(hard))
                else {
                    return ours.to_string();
                };
                let soft = systemd_limit_raise(soft, ours);
                // A hard limit under the (possibly raised) soft one is a unit
                // systemd rejects; infinity soft forces infinity hard.
                let hard = match soft {
                    Some(soft) => systemd_limit_raise(hard, soft),
                    None => None,
                };
                format!(
                    "{}:{}",
                    systemd_limit_render(soft),
                    systemd_limit_render(hard)
                )
            }
            None => match systemd_limit_component(installed) {
                Some(value) => systemd_limit_render(systemd_limit_raise(value, ours)),
                None => ours.to_string(),
            },
        }
    }
}

/// What is already installed, read before `install` overwrites it.
///
/// A missing unit is a first install and reads as nothing installed. Any
/// OTHER read failure — wrong permissions, a unit that is not valid UTF-8 —
/// is NOT a first install, and silently treating it as one would throw away
/// a listen address, environment and raised limits the operator still
/// wants. Refuse instead of guessing.
fn read_installed_unit(unit_path: &Path) -> Result<InstalledUnit> {
    match std::fs::read_to_string(unit_path) {
        Ok(contents) => Ok(InstalledUnit::read(&contents)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(InstalledUnit::default()),
        Err(err) => Err(anyhow::Error::new(err).context(format!(
            "could not read the installed service unit at {} to carry its settings forward; \
             refusing to overwrite it blind — fix the permissions or encoding, or remove it by \
             hand for a clean first install",
            unit_path.display()
        ))),
    }
}

/// The listen address this install ends up with: the one asked for, else the
/// one already installed, else none. `no_listen` is the only way to drop one.
fn requested_listen(input: &InstallService, installed: &InstalledUnit) -> Result<Option<String>> {
    anyhow::ensure!(
        !(input.no_listen && input.listen.is_some()),
        "asked for a listen address and for no listener at once; pass one or the other"
    );
    if input.no_listen {
        return Ok(None);
    }
    Ok(input
        .listen
        .clone()
        .or_else(|| installed.listen().map(str::to_owned)))
}

/// The inside of the `<dict>` that follows `<key>{key}</key>` in a plist.
fn plist_dict<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = plist.split_once(&format!("<key>{key}</key>"))?;
    let (dict, _) = rest
        .trim_start()
        .strip_prefix("<dict>")?
        .split_once("</dict>")?;
    Some(dict)
}

/// The `<key>` / `<string>` or `<integer>` pairs of a flat plist dict. Reads
/// by tag, not by line, so it takes the file as install wrote it and as
/// `plutil` or an editor reformatted it.
fn plist_entries(dict: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut rest = dict;
    while let Some((key, after_key)) = rest
        .split_once("<key>")
        .and_then(|(_, after)| after.split_once("</key>"))
    {
        let value = ["string", "integer"].into_iter().find_map(|tag| {
            after_key
                .trim_start()
                .strip_prefix(&format!("<{tag}>"))?
                .split_once(&format!("</{tag}>"))
        });
        match value {
            Some((value, after_value)) => {
                entries.push((unescape_xml(key), unescape_xml(value)));
                rest = after_value;
            }
            None => rest = after_key,
        }
    }
    entries
}

/// One `Environment=` assignment: `KEY=value`, `KEY="value"` or
/// `"KEY=value"`, or either quoted form with single quotes.
fn systemd_env_assignment(assignment: &str) -> Option<(String, String)> {
    let assignment = assignment.trim();
    if assignment.starts_with(['"', '\'']) {
        let whole = unquote_systemd_env_value(assignment);
        let (key, value) = whole.split_once('=')?;
        return Some((key.to_owned(), value.to_owned()));
    }
    let (key, value) = assignment.split_once('=')?;
    Some((key.to_owned(), unquote_systemd_env_value(value.trim())))
}

/// Split a systemd `Environment=` value into its whitespace-separated
/// assignments, honouring double and single quotes so a quoted value's own
/// spaces are not mistaken for the next assignment's start. systemd allows
/// several assignments on one line: `Environment=A=1 "B=two words" 'C=3 4'`.
/// Each kind of quote only closes its own span, and only a double-quoted
/// span has backslash escapes; a single-quoted one is literal.
///
/// Each token is returned raw, quotes and escapes included, for
/// `systemd_env_assignment` to unquote.
fn systemd_env_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quote: Option<char> = None;
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' if quote == Some('"') => {
                token.push(ch);
                if let Some(escaped) = chars.next() {
                    token.push(escaped);
                }
            }
            '"' | '\'' if quote.is_none() => {
                quote = Some(ch);
                token.push(ch);
            }
            ch if quote == Some(ch) => {
                quote = None;
                token.push(ch);
            }
            ch if ch.is_whitespace() && quote.is_none() => {
                if !token.is_empty() {
                    tokens.push(std::mem::take(&mut token));
                }
            }
            ch => token.push(ch),
        }
    }
    if !token.is_empty() {
        tokens.push(token);
    }
    tokens
}

/// Every `KEY=value` pair in one `Environment=` line.
fn systemd_env_assignments(line: &str) -> Vec<(String, String)> {
    systemd_env_tokens(line)
        .iter()
        .filter_map(|token| systemd_env_assignment(token))
        .collect()
}

/// The effective value of each key when it is assigned more than once:
/// systemd's own rule is the LAST assignment wins, so the installed unit's
/// `env` must already reflect that before anything else reads it, rather
/// than keeping every raw occurrence and leaving "which one wins" to
/// whoever consumes the list next. Keys keep the order they first appear in.
fn dedupe_last_wins(entries: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut deduped: Vec<(String, String)> = Vec::with_capacity(entries.len());
    for (key, value) in entries {
        match deduped.iter_mut().find(|(seen, _)| *seen == key) {
            Some((_, kept)) => *kept = value,
            None => deduped.push((key, value)),
        }
    }
    deduped
}

/// Parse one `LimitNOFILE` component. `None` means it was neither `infinity`
/// nor a plain number, i.e. not a value systemd (or we) can reason about.
/// The inner `Option<u64>` is `None` for `infinity`.
fn systemd_limit_component(value: &str) -> Option<Option<u64>> {
    let value = value.trim();
    if value == "infinity" {
        return Some(None);
    }
    value.parse::<u64>().ok().map(Some)
}

/// The higher of a parsed component and `floor`. `None` (infinity) always
/// wins over any finite floor.
fn systemd_limit_raise(component: Option<u64>, floor: u64) -> Option<u64> {
    component.map(|limit| limit.max(floor))
}

fn systemd_limit_render(value: Option<u64>) -> String {
    value.map_or_else(|| "infinity".to_owned(), |limit| limit.to_string())
}

// --- Unit rendering ------------------------------------------------------

/// The open-file limit the installed service starts with (both the launchd
/// job and the systemd unit). launchd's default soft
/// limit is 256, which a daemon running many agents exhausts ("Too many open
/// files" on spawn). archcar also raises its own soft limit at startup (see
/// `fd_limit`), so this mainly covers the window before that and keeps the
/// job's limit visible in `launchctl print`. OPEN_MAX, the highest soft value
/// macOS accepts for every process regardless of `kern.maxfilesperproc`.
pub const SERVICE_NUMBER_OF_FILES: u64 = crate::fd_limit::DARWIN_OPEN_MAX;

/// The launchd process type the job asks for.
///
/// A job that names none is `Standard`, and macOS clamps a standard job — and
/// every process it starts, so every agent and every `git` — to utility
/// quality of service. Utility threads run only when nothing at the default
/// priority wants the processor, so on a machine busy with builds the daemon
/// was starved: measured with twelve default-priority spinners on a ten-core
/// Mac, a request that does no work at all (`list_agent_providers`) went from
/// under 1 ms to 650 ms and `list_workspaces` to 1.5 s, where the same daemon
/// started as `Interactive` stayed under 85 ms. A process cannot lift the
/// clamp itself (`setpriority(PRIO_DARWIN_ROLE, ..)` answers `ENOTSUP`), so
/// the plist is the only place to ask. The daemon answers a person at a
/// screen; `Interactive` is what launchd calls that.
const LAUNCHD_PROCESS_TYPE: &str = "Interactive";

/// What to tell the owner of a launchd job installed before
/// [`LAUNCHD_PROCESS_TYPE`] was written: the daemon is still clamped, and only
/// rewriting the plist and starting the job again lifts it.
fn launchd_priority_warning(plist: &str) -> Option<String> {
    let asks = plist
        .split_once("<key>ProcessType</key>")
        .and_then(|(_, rest)| rest.split_once("<string>"))
        .and_then(|(_, rest)| rest.split_once("</string>"))
        .is_some_and(|(value, _)| value.trim() == LAUNCHD_PROCESS_TYPE);
    (!asks).then(|| {
        "this service was installed without an interactive process type, so macOS runs the \
         daemon and the agents it starts at utility priority and it answers slowly while the \
         machine is busy. Reinstall with `archductor service install` to fix it; that keeps \
         the listen address and environment already installed and restarts the daemon, so \
         let running agents finish first."
            .to_owned()
    })
}

pub fn launchd_plist(
    binary: &Path,
    listen: Option<&str>,
    logs_dir: &Path,
    path_env: &str,
    extra_env: &[(String, String)],
) -> String {
    launchd_plist_with_limits(
        binary,
        listen,
        logs_dir,
        path_env,
        extra_env,
        (SERVICE_NUMBER_OF_FILES, SERVICE_NUMBER_OF_FILES),
    )
}

/// [`launchd_plist`] with the soft and hard open-file limits to write, which
/// a reinstall takes from the installed plist when that one's are higher.
fn launchd_plist_with_limits(
    binary: &Path,
    listen: Option<&str>,
    logs_dir: &Path,
    path_env: &str,
    extra_env: &[(String, String)],
    (soft_files, hard_files): (u64, u64),
) -> String {
    let mut environment = plist_env_entry("PATH", path_env);
    if let Some(addr) = listen {
        environment.push_str(&plist_env_entry(remote::LISTEN_ENV, addr));
    }
    for (key, value) in extra_env {
        environment.push_str(&plist_env_entry(key, value));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{binary}</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
{environment}  </dict>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>ThrottleInterval</key>
  <integer>2</integer>
  <key>ProcessType</key>
  <string>{process_type}</string>
  <key>SoftResourceLimits</key>
  <dict>
    <key>NumberOfFiles</key>
    <integer>{soft_files}</integer>
  </dict>
  <key>HardResourceLimits</key>
  <dict>
    <key>NumberOfFiles</key>
    <integer>{hard_files}</integer>
  </dict>
  <key>StandardOutPath</key>
  <string>{logs}/archcar.service.log</string>
  <key>StandardErrorPath</key>
  <string>{logs}/archcar.service.log</string>
</dict>
</plist>
"#,
        label = SERVICE_LABEL,
        binary = binary.display(),
        logs = logs_dir.display(),
        process_type = LAUNCHD_PROCESS_TYPE,
    )
}

fn plist_env_entry(key: &str, value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    format!(
        "    <key>{}</key>\n    <string>{}</string>\n",
        escape_xml(key),
        escape_xml(value)
    )
}

/// A PATH can hold `&` (`~/dev/a&b/bin`), which would otherwise produce a plist
/// launchd refuses to parse — and a service that never starts.
fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The Windows launcher script.
///
/// A scheduled task's action has no environment block, so the environment has
/// to come from somewhere the task can execute — hence a `.cmd` that sets PATH
/// and the listen address and then runs archcar in the foreground. Running it
/// in the foreground (rather than `start /B`) is what keeps the task's own
/// process alive for as long as the daemon is, so Task Scheduler reports
/// "Running" and its restart rules apply to the daemon rather than to a
/// launcher that exited immediately.
pub fn windows_launcher_script(
    binary: &Path,
    listen: Option<&str>,
    path_env: &str,
    extra_env: &[(String, String)],
) -> String {
    let mut script = String::from(
        "@echo off\r\n\
         rem Generated by `archductor service install`. Edits are overwritten on reinstall.\r\n",
    );
    if !path_env.is_empty() {
        script.push_str(&format!("set \"PATH={path_env}\"\r\n"));
    }
    if let Some(addr) = listen {
        script.push_str(&format!("set \"{}={}\"\r\n", remote::LISTEN_ENV, addr));
    }
    for (key, value) in extra_env {
        script.push_str(&format!("set \"{key}={value}\"\r\n"));
    }
    script.push_str(&format!("\"{}\"\r\n", binary.display()));
    script
}

/// The Task Scheduler definition.
///
/// Two restart mechanisms on purpose. `RestartOnFailure` only fires when the
/// action exits non-zero, which is the same hole `Restart=on-failure` leaves on
/// systemd — a clean `exit(0)` would stay down. The repeating logon trigger
/// closes it: every minute the task tries to start, `IgnoreNew` makes that a
/// no-op while the daemon is alive, and it becomes the restart when it is not.
pub fn windows_task_xml(launcher: &Path, user: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.3" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Archductor archcar daemon</Description>
    <URI>{task}</URI>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
      <Repetition>
        <Interval>PT1M</Interval>
        <Duration>P3650D</Duration>
        <StopAtDurationEnd>false</StopAtDurationEnd>
      </Repetition>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>true</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <DisallowStartOnRemoteAppSession>false</DisallowStartOnRemoteAppSession>
    <UseUnifiedSchedulingEngine>true</UseUnifiedSchedulingEngine>
    <WakeToRun>false</WakeToRun>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>99</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>cmd.exe</Command>
      <Arguments>/c "{launcher}"</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        task = escape_xml(WINDOWS_TASK_NAME),
        user = escape_xml(user),
        launcher = escape_xml(&launcher.display().to_string()),
    )
}

/// `schtasks /Create /XML` rejects a UTF-8 file: the definition has to be
/// UTF-16LE with a BOM, and the failure it gives otherwise names the encoding
/// nowhere.
fn utf16le_with_bom(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

pub fn systemd_unit(
    binary: &Path,
    listen: Option<&str>,
    path_env: &str,
    extra_env: &[(String, String)],
) -> String {
    systemd_unit_with_limit(
        binary,
        listen,
        path_env,
        extra_env,
        &SERVICE_NUMBER_OF_FILES.to_string(),
    )
}

/// [`systemd_unit`] with the `LimitNOFILE` to write, which a reinstall takes
/// from the installed unit when that one grants more.
fn systemd_unit_with_limit(
    binary: &Path,
    listen: Option<&str>,
    path_env: &str,
    extra_env: &[(String, String)],
    nofile: &str,
) -> String {
    let mut environment = String::new();
    if !path_env.is_empty() {
        environment.push_str(&format!("Environment=PATH={path_env}\n"));
    }
    if let Some(addr) = listen {
        environment.push_str(&format!(
            "Environment={}={}\n",
            remote::LISTEN_ENV,
            systemd_env_quote(addr)
        ));
    }
    for (key, value) in extra_env {
        environment.push_str(&format!("Environment={key}={}\n", systemd_env_quote(value)));
    }
    format!(
        "[Unit]\n\
         Description=Archductor archcar daemon\n\
         After=default.target\n\
         # A crash loop should not wedge the unit in `failed` forever: 10 tries\n\
         # a minute leaves room to recover once the cause is fixed.\n\
         StartLimitIntervalSec=60\n\
         StartLimitBurst=10\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={binary}\n\
         {environment}\
         # `always`, not `on-failure`: a clean exit(0) still means the daemon is\n\
         # gone, and every client then has to fall back to spawning a sidecar.\n\
         Restart=always\n\
         RestartSec=2\n\
         # systemd's per-service default is usually generous, but not always\n\
         # (a user manager can inherit a small limit): every agent costs a few\n\
         # descriptors, so pin the same floor the launchd job gets. archcar\n\
         # also raises its own soft limit at startup (see `fd_limit`).\n\
         LimitNOFILE={nofile}\n\
         \n\
         [Install]\n\
         WantedBy=default.target\n",
        binary = binary.display(),
    )
}

/// Recover a value archductor wrote into an installed unit, so `status` and
/// `doctor` can report what the daemon actually runs with.
fn env_from_unit(contents: &str, key: &str) -> Option<String> {
    for (index, line) in contents.lines().enumerate() {
        // systemd: Environment=KEY=value
        if let Some(rest) = line.trim().strip_prefix(&format!("Environment={key}=")) {
            return Some(unquote_systemd_env_value(rest.trim()));
        }
        // Windows launcher: set "KEY=value"
        if let Some(rest) = line.trim().strip_prefix(&format!("set \"{key}=")) {
            return Some(rest.trim_end().trim_end_matches('"').to_owned());
        }
        // launchd: <key>KEY</key> followed by <string>value</string>
        if line.contains(&format!("<key>{key}</key>")) {
            let value = contents.lines().nth(index + 1)?;
            let value = value
                .trim()
                .strip_prefix("<string>")?
                .strip_suffix("</string>")?;
            return Some(unescape_xml(value));
        }
    }
    None
}

fn unescape_xml(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn systemd_env_quote(value: &str) -> String {
    let escaped = value
        .chars()
        .flat_map(|ch| match ch {
            '\\' => "\\\\".chars().collect::<Vec<_>>(),
            '"' => "\\\"".chars().collect(),
            '\n' => "\\n".chars().collect(),
            '\r' => "\\r".chars().collect(),
            '\t' => "\\t".chars().collect(),
            _ => vec![ch],
        })
        .collect::<String>();
    format!("\"{escaped}\"")
}

fn unquote_systemd_env_value(value: &str) -> String {
    // Single quotes are literal: nothing inside them is an escape.
    if let Some(literal) = value
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
    {
        return literal.to_owned();
    }
    let Some(quoted) = value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
    else {
        return value.to_owned();
    };
    let mut output = String::new();
    let mut chars = quoted.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            output.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => output.push('\n'),
            Some('r') => output.push('\r'),
            Some('t') => output.push('\t'),
            Some(other) => output.push(other),
            None => output.push('\\'),
        }
    }
    output
}

// --- Service doctor ------------------------------------------------------

/// One tool the daemon needs, resolved against the daemon's PATH.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceDoctorRow {
    pub name: String,
    /// The command looked up.
    pub command: String,
    /// Where it resolved in the daemon's PATH, when it resolves at all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<String>,
    /// Where it resolved on the *host's* broadest PATH, when it resolves there.
    ///
    /// The difference between this and `resolved` is the whole point of the
    /// report: present here but not there means "reinstall the unit to re-record
    /// PATH", absent from both means "the tool is not on this machine at all".
    /// Telling an operator to reinstall when the real fix is `apt install gh`
    /// sends them round a loop that cannot terminate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_resolved: Option<String>,
    /// Whether the daemon is unusable without it.
    pub required: bool,
    pub detail: String,
}

impl ServiceDoctorRow {
    pub fn found(&self) -> bool {
        self.resolved.is_some()
    }

    /// Present on the machine, but not where the daemon will look for it.
    pub fn found_on_host_only(&self) -> bool {
        self.resolved.is_none() && self.host_resolved.is_some()
    }

    /// Not on this machine at all, by any PATH we know how to look down.
    pub fn missing_everywhere(&self) -> bool {
        self.resolved.is_none() && self.host_resolved.is_none()
    }
}

/// What the daemon can actually reach, as opposed to what the shell asking can.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceDoctorReport {
    pub status: ServiceStatus,
    /// The PATH the daemon runs with.
    pub path: String,
    /// Where that PATH came from, in words fit for printing.
    pub path_source: String,
    pub rows: Vec<ServiceDoctorRow>,
    /// True when every required tool resolves and at least one agent CLI does.
    pub ok: bool,
    pub feedback: String,
}

/// Diagnose the *service's* environment.
///
/// `archductor doctor` probes the host as the calling shell sees it, which is
/// exactly the environment that is not in question: the reason a service-hosted
/// daemon fails is that its PATH is narrower than the shell's. This resolves
/// each tool against the PATH recorded in the installed unit instead.
pub fn doctor(paths: &AppPaths) -> Result<ServiceDoctorReport> {
    let status = status(paths)?;
    let manager = ServiceManager::detect();
    let (path, path_source) = match status.path.clone().filter(|path| !path.is_empty()) {
        Some(path) => (path, "recorded in the installed unit".to_owned()),
        None if status.installed => (
            manager.default_path(),
            format!("{}'s default — this unit records no PATH", manager.as_str()),
        ),
        None => (
            service_path_env(),
            "what an install would record right now (no unit is installed)".to_owned(),
        ),
    };
    // The broadest view of the host, resolved once: `service_path_env` probes
    // the login shell, which is far too expensive to redo per row.
    let host_path = service_path_env();
    let rows = doctor_rows(&path, &host_path);
    let (ok, feedback) = doctor_verdict(&rows);
    Ok(ServiceDoctorReport {
        status,
        path,
        path_source,
        rows,
        ok,
        feedback,
    })
}

/// Report every problem at once. A daemon that can see neither `gh` nor any
/// agent has a single cause, and naming only the first sends the operator back
/// for a second round.
fn doctor_verdict(rows: &[ServiceDoctorRow]) -> (bool, String) {
    let missing_required: Vec<&str> = rows
        .iter()
        .filter(|row| row.required && !row.found())
        .map(|row| row.command.as_str())
        .collect();
    let agents_found = rows.iter().any(|row| !row.required && row.found());

    let mut problems: Vec<String> = Vec::new();
    if !missing_required.is_empty() {
        problems.push(format!("cannot reach {}", missing_required.join(", ")));
    }
    if !agents_found {
        problems.push("cannot reach any agent CLI, so sessions will fail to start".to_owned());
    }
    if problems.is_empty() {
        return (true, "The daemon can reach everything it needs.".to_owned());
    }

    // Two different failures wear the same face in the rows above, and they
    // have opposite fixes. Name whichever ones actually apply, and never both
    // when only one is true.
    //
    // Only tools that *caused* a problem earn a line. Every required tool that
    // is missing did; an absent agent CLI only did if no agent resolved at all,
    // because the bar for agents is one of them, not all of them.
    let blames = |row: &&ServiceDoctorRow| row.required || !agents_found;
    let mut fixes: Vec<String> = Vec::new();
    let host_only: Vec<&str> = rows
        .iter()
        .filter(|row| row.found_on_host_only())
        .filter(blames)
        .map(|row| row.command.as_str())
        .collect();
    let nowhere: Vec<&str> = rows
        .iter()
        // An agent that is nowhere is not itself the problem — "no agent at
        // all" is, and naming all eight of them as things to install is noise.
        .filter(|row| row.required && row.missing_everywhere())
        .map(|row| row.command.as_str())
        .collect();
    if !host_only.is_empty() {
        fixes.push(format!(
            "{} {} on this machine's PATH but not on the service's — reinstall with `archductor \
             service install` to re-record it",
            host_only.join(", "),
            if host_only.len() == 1 { "is" } else { "are" }
        ));
    }
    if !nowhere.is_empty() {
        fixes.push(format!(
            "{} {} not installed on this machine at all — install {} first (`archductor doctor` \
             prints the command for this distro)",
            nowhere.join(", "),
            if nowhere.len() == 1 { "is" } else { "are" },
            if nowhere.len() == 1 { "it" } else { "them" }
        ));
    }
    // Only suppressed when re-recording PATH would actually bring an agent
    // back; a `gh` in `host_only` says nothing about the agents.
    let an_agent_is_on_the_host = rows
        .iter()
        .any(|row| !row.required && row.found_on_host_only());
    if !agents_found && !an_agent_is_on_the_host {
        fixes.push(
            "no agent CLI is installed on this machine — install at least one (codex, claude, \
             gemini, opencode, …)"
                .to_owned(),
        );
    }
    // The fixes each start with a command name (`gh`, `no agent CLI`), so the
    // first needs capitalising to read as a sentence after the problems.
    let mut advice = fixes.join("; ");
    if let Some(first) = advice.get(..1).map(str::to_uppercase) {
        advice.replace_range(..1, &first);
    }
    (
        false,
        format!("The daemon {}. {advice}.", problems.join(", and ")),
    )
}

fn doctor_rows(path: &str, host_path: &str) -> Vec<ServiceDoctorRow> {
    let mut rows = vec![
        doctor_row(
            "Git",
            "git",
            true,
            "Every workspace is a git worktree.",
            path,
            host_path,
        ),
        doctor_row(
            "GitHub CLI",
            "gh",
            true,
            "PR creation, checks, and review all run through gh.",
            path,
            host_path,
        ),
    ];
    rows.extend(
        crate::agent_tools::agent_tools()
            .filter(|tool| tool.chat_launchable)
            .map(|tool| {
                doctor_row(
                    tool.display_name,
                    tool.default_command,
                    false,
                    "Agent CLI; at least one has to resolve.",
                    path,
                    host_path,
                )
            }),
    );
    rows
}

fn doctor_row(
    name: &str,
    command: &str,
    required: bool,
    detail: &str,
    path: &str,
    host_path: &str,
) -> ServiceDoctorRow {
    let resolved = crate::doctor::command_in_path(std::ffi::OsStr::new(path), command)
        .map(|found| found.display().to_string());
    let host_resolved = crate::doctor::command_in_path(std::ffi::OsStr::new(host_path), command)
        .map(|found| found.display().to_string());
    ServiceDoctorRow {
        name: name.to_owned(),
        command: command.to_owned(),
        resolved,
        host_resolved,
        required,
        detail: detail.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::EnvGuard;

    const NO_PATH: &str = "";

    #[cfg(unix)]
    #[test]
    fn a_daemon_already_holding_the_socket_is_reported_not_papered_over() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        let requested = remote::parse_listen_addr("0.0.0.0:7420").unwrap();

        // Nothing serving: installing has no conflict to report.
        assert!(socket_conflict_warning(&paths, Some(requested), None).is_none());

        // Stand in for the daemon the desktop app spawns on demand.
        let endpoint = paths.archcar_endpoint_path();
        let _listener = std::os::unix::net::UnixListener::bind(&endpoint).unwrap();

        let warning = socket_conflict_warning(&paths, Some(requested), None)
            .expect("a live socket owner has to be reported");
        assert!(warning.contains("0.0.0.0:7420"), "{warning}");
        assert!(warning.contains("quit and reopen"), "{warning}");

        // The caller *is* that daemon, already serving the requested address:
        // reinstalling over yourself is not a conflict.
        assert!(socket_conflict_warning(&paths, Some(requested), Some(requested)).is_none());
        // No listener requested at all: nothing to warn about either.
        assert!(socket_conflict_warning(&paths, None, None).is_none());
    }

    #[test]
    fn only_an_installed_launchd_or_systemd_unit_owns_the_default_endpoint() {
        let default = Path::new("/Users/u/.local/state/archductor/archcar.sock");
        let other = Path::new("/tmp/dev-instance/state/archductor/archcar.sock");

        // Installed service, client on the endpoint it serves: wait, never spawn.
        assert!(service_owns_endpoint(
            ServiceManager::Launchd,
            true,
            default,
            default
        ));
        assert!(service_owns_endpoint(
            ServiceManager::Systemd,
            true,
            default,
            default
        ));
        // No service installed: keep auto-spawning.
        assert!(!service_owns_endpoint(
            ServiceManager::Launchd,
            false,
            default,
            default
        ));
        // A client on another state dir (dev instance, test) is not the
        // service's business.
        assert!(!service_owns_endpoint(
            ServiceManager::Launchd,
            true,
            other,
            default
        ));
        // Managers that do not restart archcar themselves keep the old path.
        assert!(!service_owns_endpoint(
            ServiceManager::ScheduledTask,
            true,
            default,
            default
        ));
        assert!(!service_owns_endpoint(
            ServiceManager::Unsupported,
            true,
            default,
            default
        ));
    }

    /// Stands in for a process whose only XDG override is an inherited
    /// `XDG_STATE_HOME`, the way a systemd user manager hands one to every
    /// unit after `environment.d` or `systemctl --user import-environment`.
    #[cfg(not(windows))]
    fn paths_with_state_home(state_home: &str) -> AppPaths {
        AppPaths::from_lookup(|name| (name == "XDG_STATE_HOME").then(|| state_home.into()))
    }

    #[cfg(not(windows))]
    #[test]
    fn install_pins_the_inherited_state_home_and_ownership_reads_it_back() {
        let state_home = "/custom/xdg-state";
        let installing = paths_with_state_home(state_home);
        let pinned_endpoint = installing.archcar_endpoint_path();
        let guessed_endpoint = AppPaths::service_default().archcar_endpoint_path();
        assert_ne!(pinned_endpoint, guessed_endpoint);

        let extra_env = pinned_xdg_env_for(&installing, Some(Path::new("/run/user/1000")));
        let unit = systemd_unit(Path::new("/usr/bin/archcar"), None, NO_PATH, &extra_env);
        let plist = launchd_plist(
            Path::new("/usr/bin/archcar"),
            None,
            Path::new("/tmp/logs"),
            NO_PATH,
            &extra_env,
        );
        for contents in [&unit, &plist] {
            // Part A: the unit records the real value, not the HOME default.
            assert_eq!(
                env_from_unit(contents, "XDG_STATE_HOME").as_deref(),
                Some(state_home),
                "{contents}"
            );
            // Part B: ownership resolves the endpoint from that record.
            assert_eq!(
                service_endpoint_from_unit(Some(contents), &service_default_state_dir()),
                Some(pinned_endpoint.clone())
            );
        }
        // Every base directory is pinned, unset ones at their HOME default.
        let home = crate::platform::home_dir().unwrap();
        assert_eq!(
            env_from_unit(&unit, "XDG_CONFIG_HOME").map(PathBuf::from),
            Some(home.join(".config"))
        );
        assert_eq!(
            env_from_unit(&unit, "XDG_DATA_HOME").map(PathBuf::from),
            Some(home.join(".local/share"))
        );
        assert_eq!(
            env_from_unit(&unit, "XDG_CACHE_HOME").map(PathBuf::from),
            Some(home.join(".cache"))
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_client_under_the_same_inherited_state_home_waits_for_the_service() {
        let state_home = "/custom/xdg-state";
        let unit = systemd_unit(
            Path::new("/usr/bin/archcar"),
            None,
            NO_PATH,
            &pinned_xdg_env_for(&paths_with_state_home(state_home), None),
        );
        let service_endpoint =
            service_endpoint_from_unit(Some(&unit), &service_default_state_dir()).unwrap();
        let client_endpoint = paths_with_state_home(state_home).archcar_endpoint_path();

        assert!(service_owns_endpoint(
            ServiceManager::Systemd,
            true,
            &client_endpoint,
            &service_endpoint
        ));
        // A client on the HOME default is a different daemon's business.
        assert!(!service_owns_endpoint(
            ServiceManager::Systemd,
            true,
            &AppPaths::service_default().archcar_endpoint_path(),
            &service_endpoint
        ));
    }

    fn service_default_state_dir() -> PathBuf {
        AppPaths::service_default().state_dir
    }

    #[cfg(unix)]
    #[test]
    fn a_deep_home_default_without_a_pinned_state_home_claims_nothing() {
        // A unit with no XDG_STATE_HOME falls back to the HOME-derived state
        // dir. Deep enough for the hashed socket, that socket lands under the
        // resolving process's XDG_RUNTIME_DIR or temp dir: a guess that differs
        // between a service-like and a client-like environment. Resolve it the
        // same way as a pinned state dir instead, which never consults this
        // process's environment and claims nothing without a pinned runtime dir.
        let deep_home = PathBuf::from("/home").join("very-long-path-component".repeat(8));
        let default_state_dir = deep_home.join(".local/state/archductor");
        assert!(crate::paths::archcar_endpoint_needs_runtime_dir(
            &default_state_dir
        ));
        let old_unit = systemd_unit(Path::new("/usr/bin/archcar"), None, NO_PATH, &[]);
        assert_eq!(
            service_endpoint_from_unit(Some(&old_unit), &default_state_dir),
            None
        );
        assert_eq!(service_endpoint_from_unit(None, &default_state_dir), None);
        // Environment-independent: identical to the explicit no-runtime-dir
        // resolution, whatever XDG_RUNTIME_DIR this test process happens to have.
        assert_eq!(
            crate::paths::archcar_endpoint_with_runtime_dir(&default_state_dir, None),
            None
        );

        // A shallow HOME keeps today's direct socket, unchanged.
        let shallow = Path::new("/home/u/.local/state/archductor");
        assert_eq!(
            service_endpoint_from_unit(Some(&old_unit), shallow),
            Some(shallow.join("archcar.sock"))
        );
    }

    #[test]
    fn a_unit_without_a_pinned_state_home_falls_back_to_the_home_default() {
        let guessed = AppPaths::service_default().archcar_endpoint_path();
        let old_unit = systemd_unit(Path::new("/usr/bin/archcar"), None, NO_PATH, &[]);
        assert_eq!(
            service_endpoint_from_unit(Some(&old_unit), &service_default_state_dir()),
            Some(guessed.clone())
        );
        assert_eq!(
            service_endpoint_from_unit(None, &service_default_state_dir()),
            Some(guessed)
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_deep_pinned_state_home_resolves_its_socket_from_the_pinned_runtime_dir() {
        // Too deep for a direct socket: the daemon listens on the hashed
        // fallback under its XDG_RUNTIME_DIR, so install pins that too.
        let state_home = format!("/tmp/{}", "very-long-path-component".repeat(8));
        let runtime = Path::new("/run/user/1000");
        let installing = paths_with_state_home(&state_home);
        let unit = systemd_unit(
            Path::new("/usr/bin/archcar"),
            None,
            NO_PATH,
            &pinned_xdg_env_for(&installing, Some(runtime)),
        );
        assert_eq!(
            env_from_unit(&unit, "XDG_RUNTIME_DIR").as_deref(),
            Some("/run/user/1000")
        );
        let service_endpoint =
            service_endpoint_from_unit(Some(&unit), &service_default_state_dir()).unwrap();
        assert!(
            service_endpoint.starts_with(runtime),
            "{service_endpoint:?}"
        );

        // A client sharing that runtime dir resolves the same socket and
        // waits, rather than taking it from a restarting service.
        let client_endpoint =
            crate::paths::archcar_endpoint_with_runtime_dir(&installing.state_dir, Some(runtime))
                .unwrap();
        assert!(service_owns_endpoint(
            ServiceManager::Systemd,
            true,
            &client_endpoint,
            &service_endpoint
        ));
        // A client without one resolves a temp-dir socket the daemon never
        // serves: not the service's, so it does not wait on it.
        let elsewhere = crate::paths::archcar_endpoint_with_runtime_dir(
            &installing.state_dir,
            Some(Path::new("/tmp/archductor")),
        )
        .unwrap();
        assert!(!service_owns_endpoint(
            ServiceManager::Systemd,
            true,
            &elsewhere,
            &service_endpoint
        ));

        // Installed without a runtime dir, the daemon's socket depends on its
        // temp dir, which nothing records: claim nothing.
        let unpinned = systemd_unit(
            Path::new("/usr/bin/archcar"),
            None,
            NO_PATH,
            &pinned_xdg_env_for(&installing, None),
        );
        assert_eq!(env_from_unit(&unpinned, "XDG_RUNTIME_DIR"), None);
        assert_eq!(
            service_endpoint_from_unit(Some(&unpinned), &service_default_state_dir()),
            None
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_shallow_state_home_does_not_pin_the_runtime_dir() {
        let unit = systemd_unit(
            Path::new("/usr/bin/archcar"),
            None,
            NO_PATH,
            &pinned_xdg_env_for(
                &paths_with_state_home("/custom/xdg-state"),
                Some(Path::new("/run/user/1000")),
            ),
        );
        assert_eq!(env_from_unit(&unit, "XDG_RUNTIME_DIR"), None);
    }

    #[test]
    fn service_managed_process_needs_launchd_as_parent_or_the_units_cgroup() {
        // launchd started it.
        assert!(is_service_managed_process(Some(SERVICE_LABEL), 1, None));
        // Something the daemon ran inherited the variable but not the parent.
        assert!(!is_service_managed_process(Some(SERVICE_LABEL), 4242, None));
        // A terminal or another launchd job.
        assert!(!is_service_managed_process(
            Some("application.com.apple.Terminal.1234"),
            1,
            None
        ));
        assert!(!is_service_managed_process(None, 1, None));
        // systemd user unit.
        let unit_cgroup = format!(
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/{SYSTEMD_UNIT_NAME}\n"
        );
        assert!(is_service_managed_process(None, 900, Some(&unit_cgroup)));
        assert!(!is_service_managed_process(
            None,
            900,
            Some("0::/user.slice/user-1000.slice/session-3.scope\n")
        ));
    }

    #[test]
    fn systemd_unit_starts_archcar_and_carries_the_listen_address() {
        let unit = systemd_unit(
            Path::new("/usr/local/bin/archcar"),
            Some("127.0.0.1:7420"),
            NO_PATH,
            &[],
        );

        assert!(unit.contains("ExecStart=/usr/local/bin/archcar"), "{unit}");
        assert!(
            unit.contains("Environment=ARCHDUCTOR_ARCHCAR_LISTEN=\"127.0.0.1:7420\""),
            "{unit}"
        );
        assert!(unit.contains("WantedBy=default.target"), "{unit}");
        // Agents cost descriptors; a small inherited limit would fail spawns
        // with "Too many open files" the way launchd's default 256 did.
        assert!(unit.contains("LimitNOFILE=10240"), "{unit}");
        assert_eq!(
            env_from_unit(&unit, remote::LISTEN_ENV).as_deref(),
            Some("127.0.0.1:7420")
        );
    }

    #[test]
    fn systemd_unit_without_a_listener_has_no_listen_environment() {
        let unit = systemd_unit(Path::new("/usr/local/bin/archcar"), None, NO_PATH, &[]);

        assert!(!unit.contains("ARCHDUCTOR_ARCHCAR_LISTEN"), "{unit}");
        assert_eq!(env_from_unit(&unit, remote::LISTEN_ENV), None);
    }

    #[test]
    fn systemd_unit_restarts_on_a_clean_exit_and_bounds_the_crash_loop() {
        let unit = systemd_unit(Path::new("/usr/local/bin/archcar"), None, NO_PATH, &[]);

        // `on-failure` would leave a cleanly-exited daemon down, and every
        // client would silently fall back to spawning its own sidecar.
        assert!(unit.contains("Restart=always"), "{unit}");
        assert!(!unit.contains("Restart=on-failure"), "{unit}");
        assert!(unit.contains("StartLimitIntervalSec=60"), "{unit}");
        assert!(unit.contains("StartLimitBurst=10"), "{unit}");
        // Both limits have to sit in [Unit]; systemd ignores them in [Service].
        let unit_section = unit.split("[Service]").next().unwrap();
        assert!(unit_section.contains("StartLimitBurst=10"), "{unit}");
    }

    #[test]
    fn systemd_unit_records_the_path_the_daemon_should_run_with() {
        let unit = systemd_unit(
            Path::new("/usr/local/bin/archcar"),
            None,
            "/opt/homebrew/bin:/usr/bin",
            &[],
        );

        assert!(
            unit.contains("Environment=PATH=/opt/homebrew/bin:/usr/bin"),
            "{unit}"
        );
        assert_eq!(
            env_from_unit(&unit, "PATH").as_deref(),
            Some("/opt/homebrew/bin:/usr/bin")
        );
    }

    #[test]
    fn launchd_plist_keeps_the_daemon_alive_and_logs_to_the_state_dir() {
        let plist = launchd_plist(
            Path::new("/opt/archductor/archcar"),
            Some("0.0.0.0:7420"),
            Path::new("/home/u/.local/state/archductor/logs"),
            NO_PATH,
            &[],
        );

        assert!(
            plist.contains("<string>ai.perceo.archductor.archcar</string>"),
            "{plist}"
        );
        assert!(
            plist.contains("<string>/opt/archductor/archcar</string>"),
            "{plist}"
        );
        assert!(plist.contains("<key>KeepAlive</key>"), "{plist}");
        assert!(plist.contains("archcar.service.log"), "{plist}");
        // launchd's default soft limit of 256 open files ran a busy daemon
        // out of descriptors; both limits are set explicitly.
        for key in ["SoftResourceLimits", "HardResourceLimits"] {
            let block = format!(
                "<key>{key}</key>\n  <dict>\n    <key>NumberOfFiles</key>\n    <integer>10240</integer>\n  </dict>"
            );
            assert!(plist.contains(&block), "{key} missing: {plist}");
        }
        assert_eq!(
            env_from_unit(&plist, remote::LISTEN_ENV).as_deref(),
            Some("0.0.0.0:7420")
        );
    }

    /// An installed plist as `plutil` leaves it: tabs, keys sorted, no
    /// `ProcessType`. The shape of the one whose reinstall lost its listen
    /// address, push settings and file limit; every value is a placeholder.
    const OLDER_PLIST: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">
<plist version=\"1.0\">
<dict>
\t<key>EnvironmentVariables</key>
\t<dict>
\t\t<key>ARCHDUCTOR_APNS_ENV</key>
\t\t<string>development</string>
\t\t<key>ARCHDUCTOR_APNS_KEY_ID</key>
\t\t<string>KEYID00000</string>
\t\t<key>ARCHDUCTOR_APNS_KEY_PATH</key>
\t\t<string>/Users/u/keys/AuthKey &amp; co.p8</string>
\t\t<key>ARCHDUCTOR_APNS_TEAM_ID</key>
\t\t<string>TEAMID0000</string>
\t\t<key>ARCHDUCTOR_APNS_TOPIC</key>
\t\t<string>com.example.app</string>
\t\t<key>ARCHDUCTOR_ARCHCAR_LISTEN</key>
\t\t<string>0.0.0.0:7420</string>
\t\t<key>PATH</key>
\t\t<string>/old/bin:/usr/bin:/bin</string>
\t</dict>
\t<key>HardResourceLimits</key>
\t<dict>
\t\t<key>NumberOfFiles</key>
\t\t<integer>65536</integer>
\t</dict>
\t<key>KeepAlive</key>
\t<true/>
\t<key>Label</key>
\t<string>ai.perceo.archductor.archcar</string>
\t<key>ProgramArguments</key>
\t<array>
\t\t<string>/Applications/archductor-desktop.app/Contents/Resources/bin/archcar</string>
\t</array>
\t<key>RunAtLoad</key>
\t<true/>
\t<key>SoftResourceLimits</key>
\t<dict>
\t\t<key>NumberOfFiles</key>
\t\t<integer>65536</integer>
\t</dict>
\t<key>StandardErrorPath</key>
\t<string>/Users/u/.local/state/archductor/logs/archcar.service.log</string>
\t<key>StandardOutPath</key>
\t<string>/Users/u/.local/state/archductor/logs/archcar.service.log</string>
\t<key>ThrottleInterval</key>
\t<integer>2</integer>
</dict>
</plist>
";

    const OLDER_PLIST_APNS: [(&str, &str); 5] = [
        ("ARCHDUCTOR_APNS_ENV", "development"),
        ("ARCHDUCTOR_APNS_KEY_ID", "KEYID00000"),
        ("ARCHDUCTOR_APNS_KEY_PATH", "/Users/u/keys/AuthKey & co.p8"),
        ("ARCHDUCTOR_APNS_TEAM_ID", "TEAMID0000"),
        ("ARCHDUCTOR_APNS_TOPIC", "com.example.app"),
    ];

    /// What `install` writes for launchd over `installed`, from a process
    /// whose own environment holds none of the installed settings.
    fn reinstalled_plist(installed: &str, input: &InstallService) -> String {
        let installed = InstalledUnit::read(installed);
        let listen = requested_listen(input, &installed).unwrap();
        let fresh = vec![(
            "XDG_STATE_HOME".to_owned(),
            "/Users/u/.local/state".to_owned(),
        )];
        launchd_plist_with_limits(
            Path::new("/opt/archductor/archcar"),
            listen.as_deref(),
            Path::new("/Users/u/.local/state/archductor/logs"),
            "/new/bin:/usr/bin",
            &installed.carry_env_into(fresh),
            installed.launchd_file_limits(),
        )
    }

    #[test]
    fn a_launchd_reinstall_keeps_the_listen_address_environment_and_file_limits() {
        let plist = reinstalled_plist(OLDER_PLIST, &InstallService::default());

        assert_eq!(
            env_from_unit(&plist, remote::LISTEN_ENV).as_deref(),
            Some("0.0.0.0:7420"),
            "{plist}"
        );
        for (key, value) in OLDER_PLIST_APNS {
            assert_eq!(
                env_from_unit(&plist, key).as_deref(),
                Some(value),
                "{key}: {plist}"
            );
        }
        let rewritten = InstalledUnit::read(&plist);
        assert_eq!(
            (rewritten.soft_files, rewritten.hard_files),
            (Some(65_536), Some(65_536)),
            "{plist}"
        );
        // What the reinstall was for still changes.
        assert_eq!(launchd_priority_warning(&plist), None);
        assert!(
            plist.contains("<string>/opt/archductor/archcar</string>"),
            "{plist}"
        );
        assert_eq!(
            env_from_unit(&plist, "PATH").as_deref(),
            Some("/new/bin:/usr/bin")
        );
        assert_eq!(
            env_from_unit(&plist, "XDG_STATE_HOME").as_deref(),
            Some("/Users/u/.local/state")
        );
        // Nothing is written twice, and a second reinstall changes nothing.
        for key in ["PATH", remote::LISTEN_ENV, "ARCHDUCTOR_APNS_TOPIC"] {
            assert_eq!(
                plist.matches(&format!("<key>{key}</key>")).count(),
                1,
                "{key}"
            );
        }
        assert_eq!(reinstalled_plist(&plist, &InstallService::default()), plist);
    }

    #[test]
    fn a_reinstall_changes_the_listen_address_only_when_told_to() {
        let installed = InstalledUnit::read(OLDER_PLIST);
        let asked = |listen: Option<&str>, no_listen: bool| {
            requested_listen(
                &InstallService {
                    listen: listen.map(str::to_owned),
                    archcar_path: None,
                    no_listen,
                },
                &installed,
            )
        };

        assert_eq!(asked(None, false).unwrap().as_deref(), Some("0.0.0.0:7420"));
        assert_eq!(asked(Some("9000"), false).unwrap().as_deref(), Some("9000"));
        assert_eq!(asked(None, true).unwrap(), None);
        assert!(asked(Some("9000"), true).is_err());
        // Nothing installed, nothing to keep.
        assert_eq!(
            requested_listen(&InstallService::default(), &InstalledUnit::default()).unwrap(),
            None
        );

        let dropped = reinstalled_plist(
            OLDER_PLIST,
            &InstallService {
                no_listen: true,
                ..InstallService::default()
            },
        );
        assert_eq!(
            env_from_unit(&dropped, remote::LISTEN_ENV),
            None,
            "{dropped}"
        );
        // Dropping the listener is not dropping everything else.
        assert_eq!(
            env_from_unit(&dropped, "ARCHDUCTOR_APNS_TOPIC").as_deref(),
            Some("com.example.app")
        );
    }

    #[test]
    fn what_this_install_resolved_wins_over_what_was_installed() {
        let installed = InstalledUnit::read(OLDER_PLIST);
        let fresh = vec![
            ("ARCHDUCTOR_APNS_ENV".to_owned(), "production".to_owned()),
            (
                "XDG_DATA_HOME".to_owned(),
                "/Users/u/.local/share".to_owned(),
            ),
        ];

        let merged = installed.carry_env_into(fresh);

        let value = |key: &str| {
            let found: Vec<_> = merged.iter().filter(|(k, _)| k == key).collect();
            assert!(found.len() <= 1, "{key} written twice: {merged:?}");
            found.first().map(|(_, value)| value.as_str())
        };
        assert_eq!(value("ARCHDUCTOR_APNS_ENV"), Some("production"));
        assert_eq!(value("ARCHDUCTOR_APNS_TEAM_ID"), Some("TEAMID0000"));
        assert_eq!(value("XDG_DATA_HOME"), Some("/Users/u/.local/share"));
        // Install works these two out itself and writes them separately.
        assert_eq!(value("PATH"), None);
        assert_eq!(value(remote::LISTEN_ENV), None);
    }

    #[test]
    fn a_reinstall_never_lowers_a_file_limit_and_never_keeps_one_below_its_own() {
        let limits = |soft: Option<u64>, hard: Option<u64>| {
            InstalledUnit {
                soft_files: soft,
                hard_files: hard,
                ..InstalledUnit::default()
            }
            .launchd_file_limits()
        };
        let ours = SERVICE_NUMBER_OF_FILES;

        assert_eq!(limits(None, None), (ours, ours));
        assert_eq!(limits(Some(65_536), Some(65_536)), (65_536, 65_536));
        assert_eq!(limits(Some(256), Some(1_024)), (ours, ours));
        assert_eq!(limits(Some(20_000), Some(65_536)), (20_000, 65_536));
        // A hard limit under the soft one is not a plist launchd loads.
        assert_eq!(limits(Some(65_536), None), (65_536, 65_536));
    }

    #[test]
    fn a_first_install_writes_what_it_always_did() {
        let nothing_installed = InstalledUnit::read("");
        assert_eq!(nothing_installed, InstalledUnit::default());

        let fresh = vec![(
            "XDG_STATE_HOME".to_owned(),
            "/home/u/.local/state".to_owned(),
        )];
        let env = nothing_installed.carry_env_into(fresh.clone());
        assert_eq!(env, fresh);
        assert_eq!(
            launchd_plist_with_limits(
                Path::new("/opt/archductor/archcar"),
                Some("7420"),
                Path::new("/home/u/logs"),
                "/usr/bin",
                &env,
                nothing_installed.launchd_file_limits(),
            ),
            launchd_plist(
                Path::new("/opt/archductor/archcar"),
                Some("7420"),
                Path::new("/home/u/logs"),
                "/usr/bin",
                &fresh,
            )
        );
        assert_eq!(
            systemd_unit_with_limit(
                Path::new("/usr/bin/archcar"),
                None,
                "/usr/bin",
                &env,
                &nothing_installed.systemd_file_limit(),
            ),
            systemd_unit(Path::new("/usr/bin/archcar"), None, "/usr/bin", &fresh)
        );
    }

    #[test]
    fn a_systemd_reinstall_keeps_the_listen_address_environment_and_file_limit() {
        let installed_unit = systemd_unit(
            Path::new("/usr/bin/archcar"),
            Some("0.0.0.0:7420"),
            "/old/bin:/usr/bin",
            &[
                (
                    "ARCHDUCTOR_APNS_TOPIC".to_owned(),
                    "com.example.app".to_owned(),
                ),
                (
                    "ARCHDUCTOR_APNS_KEY_PATH".to_owned(),
                    "/home/u/my keys/Auth\"Key\".p8".to_owned(),
                ),
            ],
        )
        .replace("LimitNOFILE=10240", "LimitNOFILE=65536")
        // A line someone added by hand, in systemd's other quoting.
        .replace(
            "Restart=always",
            "Environment=\"HTTPS_PROXY=http://proxy.example:3128\"\nRestart=always",
        );
        assert!(
            installed_unit.contains("LimitNOFILE=65536"),
            "{installed_unit}"
        );

        let installed = InstalledUnit::read(&installed_unit);
        let listen = requested_listen(&InstallService::default(), &installed).unwrap();
        let unit = systemd_unit_with_limit(
            Path::new("/opt/archcar"),
            listen.as_deref(),
            "/new/bin:/usr/bin",
            &installed.carry_env_into(Vec::new()),
            &installed.systemd_file_limit(),
        );

        assert_eq!(
            env_from_unit(&unit, remote::LISTEN_ENV).as_deref(),
            Some("0.0.0.0:7420"),
            "{unit}"
        );
        assert_eq!(
            env_from_unit(&unit, "ARCHDUCTOR_APNS_TOPIC").as_deref(),
            Some("com.example.app")
        );
        assert_eq!(
            env_from_unit(&unit, "ARCHDUCTOR_APNS_KEY_PATH").as_deref(),
            Some("/home/u/my keys/Auth\"Key\".p8")
        );
        assert_eq!(
            env_from_unit(&unit, "HTTPS_PROXY").as_deref(),
            Some("http://proxy.example:3128")
        );
        assert_eq!(
            env_from_unit(&unit, "PATH").as_deref(),
            Some("/new/bin:/usr/bin")
        );
        assert_eq!(unit.matches("Environment=PATH=").count(), 1, "{unit}");
        assert!(unit.contains("\nLimitNOFILE=65536\n"), "{unit}");
        assert!(unit.contains("ExecStart=/opt/archcar\n"), "{unit}");
    }

    #[test]
    fn a_systemd_file_limit_is_kept_only_when_it_grants_at_least_ours() {
        let limit = |installed: Option<&str>| {
            InstalledUnit {
                systemd_files: installed.map(str::to_owned),
                ..InstalledUnit::default()
            }
            .systemd_file_limit()
        };
        let ours = SERVICE_NUMBER_OF_FILES.to_string();

        assert_eq!(limit(None), ours);
        assert_eq!(limit(Some("65536")), "65536");
        assert_eq!(limit(Some("infinity")), "infinity");
        assert_eq!(limit(Some("20000:infinity")), "20000:infinity");
        assert_eq!(limit(Some("1024")), ours);
        assert_eq!(limit(Some("1024:524288")), format!("{ours}:524288"));
        assert_eq!(limit(Some("lots")), ours);
    }

    #[test]
    fn a_reinstall_keeps_the_installed_hard_limit_when_raising_the_soft_one() {
        let installed = InstalledUnit {
            systemd_files: Some("1024:524288".to_owned()),
            ..InstalledUnit::default()
        };
        let limit = installed.systemd_file_limit();
        assert_eq!(limit, format!("{}:524288", SERVICE_NUMBER_OF_FILES));

        // An unlimited soft limit keeps the hard one from sitting under it.
        let installed = InstalledUnit {
            systemd_files: Some("infinity:1024".to_owned()),
            ..InstalledUnit::default()
        };
        assert_eq!(installed.systemd_file_limit(), "infinity:infinity");
    }

    #[test]
    fn a_shell_override_wins_over_an_already_installed_value() {
        let mut env = EnvGuard::lock();
        env.set("HTTPS_PROXY", "http://new-proxy.example:3128");
        let installed = InstalledUnit {
            env: vec![(
                "HTTPS_PROXY".to_owned(),
                "http://old-proxy.example:3128".to_owned(),
            )],
            ..InstalledUnit::default()
        };
        let overrides = installed.shell_overrides(&[]);
        assert_eq!(
            overrides,
            vec![(
                "HTTPS_PROXY".to_owned(),
                "http://new-proxy.example:3128".to_owned()
            )]
        );
        let merged = installed.carry_env_into(overrides);
        assert_eq!(
            merged
                .iter()
                .find(|(k, _)| k == "HTTPS_PROXY")
                .map(|(_, v)| v.as_str()),
            Some("http://new-proxy.example:3128")
        );

        // Only keys the unit already carries are looked up, and a key this
        // install already resolved for itself is not pushed twice.
        env.set("ARCHDUCTOR_TEST_UNRELATED", "stray");
        let resolved = vec![(
            "HTTPS_PROXY".to_owned(),
            "http://new-proxy.example:3128".to_owned(),
        )];
        assert!(installed.shell_overrides(&resolved).is_empty());
    }

    #[test]
    fn a_read_error_that_is_not_notfound_refuses_to_overwrite_the_unit() {
        let temp = tempfile::tempdir().unwrap();
        let unit_path = temp.path().join("archductor-archcar.service");

        // Missing entirely: a first install, not an error.
        assert_eq!(
            read_installed_unit(&unit_path).unwrap(),
            InstalledUnit::default()
        );

        // Present but not valid UTF-8: must refuse, not silently return "nothing installed".
        std::fs::write(&unit_path, [0xFF, 0xFE, 0xFD]).unwrap();
        let err = read_installed_unit(&unit_path).unwrap_err();
        assert!(
            format!("{err:#}").contains("refusing to overwrite"),
            "{err:#}"
        );

        // The bad file itself must be untouched.
        assert_eq!(std::fs::read(&unit_path).unwrap(), vec![0xFF, 0xFE, 0xFD]);
    }

    #[test]
    fn a_combined_environment_line_recovers_every_assignment() {
        let unit = "[Service]\nEnvironment=ARCHDUCTOR_ARCHCAR_LISTEN=0.0.0.0:7420 ARCHDUCTOR_APNS_ENV=production\n";
        let installed = InstalledUnit::read(unit);
        assert_eq!(
            installed.env,
            vec![
                (remote::LISTEN_ENV.to_owned(), "0.0.0.0:7420".to_owned()),
                ("ARCHDUCTOR_APNS_ENV".to_owned(), "production".to_owned()),
            ]
        );

        let installed = InstalledUnit::read("[Service]\nEnvironment=A=1 B=2\n");
        assert_eq!(
            installed.env,
            vec![
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "2".to_owned()),
            ]
        );

        let installed =
            InstalledUnit::read("[Service]\nEnvironment=A=1 \"B=two words\" C=\"x \\\" y\"\n");
        assert_eq!(
            installed.env,
            vec![
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "two words".to_owned()),
                ("C".to_owned(), "x \" y".to_owned()),
            ]
        );

        // systemd accepts single quotes too, and keeps their contents
        // literal: no backslash escapes inside them.
        let installed = InstalledUnit::read(
            "[Service]\nEnvironment=A=1 'ARCHDUCTOR_APNS_KEY_PATH=/home/u/my keys/key.p8' C=3\n",
        );
        assert_eq!(
            installed.env,
            vec![
                ("A".to_owned(), "1".to_owned()),
                (
                    "ARCHDUCTOR_APNS_KEY_PATH".to_owned(),
                    "/home/u/my keys/key.p8".to_owned()
                ),
                ("C".to_owned(), "3".to_owned()),
            ]
        );
        let installed = InstalledUnit::read("[Service]\nEnvironment=D='a \\n \"b\"' \"E=it's\"\n");
        assert_eq!(
            installed.env,
            vec![
                ("D".to_owned(), "a \\n \"b\"".to_owned()),
                ("E".to_owned(), "it's".to_owned()),
            ]
        );
    }

    #[test]
    fn a_duplicate_assignment_keeps_the_last_value_like_systemd() {
        let unit = "[Service]\nEnvironment=ARCHDUCTOR_APNS_ENV=development\nEnvironment=ARCHDUCTOR_APNS_ENV=production\n";
        let installed = InstalledUnit::read(unit);
        assert_eq!(
            installed.env,
            vec![("ARCHDUCTOR_APNS_ENV".to_owned(), "production".to_owned())]
        );
    }

    #[test]
    fn a_windows_reinstall_keeps_the_environment_the_launcher_set() {
        let installed_script = windows_launcher_script(
            Path::new(r"C:\bin\archcar.exe"),
            Some("0.0.0.0:7420"),
            r"C:\old;C:\Windows",
            &[(
                "ARCHDUCTOR_APNS_TOPIC".to_owned(),
                "com.example.app".to_owned(),
            )],
        );

        let installed = InstalledUnit::read(&installed_script);
        let listen = requested_listen(&InstallService::default(), &installed).unwrap();
        let script = windows_launcher_script(
            Path::new(r"C:\bin\archcar.exe"),
            listen.as_deref(),
            r"C:\new;C:\Windows",
            &installed.carry_env_into(Vec::new()),
        );

        assert_eq!(
            env_from_unit(&script, remote::LISTEN_ENV).as_deref(),
            Some("0.0.0.0:7420"),
            "{script}"
        );
        assert_eq!(
            env_from_unit(&script, "ARCHDUCTOR_APNS_TOPIC").as_deref(),
            Some("com.example.app")
        );
        assert_eq!(
            env_from_unit(&script, "PATH").as_deref(),
            Some(r"C:\new;C:\Windows")
        );
        assert_eq!(script.matches("set \"PATH=").count(), 1, "{script}");
    }

    #[test]
    fn an_install_request_from_an_older_client_still_reads() {
        let older: InstallService = serde_json::from_str(r#"{"listen":"7420"}"#).unwrap();
        assert_eq!(older.listen.as_deref(), Some("7420"));
        assert!(!older.no_listen);
        // And a request that does not ask to drop the listener looks the
        // same on the wire as it always did.
        assert_eq!(
            serde_json::to_string(&older).unwrap(),
            r#"{"listen":"7420"}"#
        );
        let drop: InstallService = serde_json::from_str(r#"{"no_listen":true}"#).unwrap();
        assert!(drop.no_listen && drop.listen.is_none());
    }

    #[test]
    fn launchd_plist_asks_for_interactive_priority() {
        let plist = launchd_plist(
            Path::new("/opt/archductor/archcar"),
            None,
            Path::new("/home/u/.local/state/archductor/logs"),
            NO_PATH,
            &[],
        );

        // Without it launchd clamps the daemon to utility priority and a busy
        // machine starves every request.
        assert!(
            plist.contains("<key>ProcessType</key>\n  <string>Interactive</string>"),
            "{plist}"
        );
        assert_eq!(launchd_priority_warning(&plist), None);
    }

    #[test]
    fn a_plist_installed_before_the_process_type_is_reported() {
        let current = launchd_plist(
            Path::new("/opt/archductor/archcar"),
            None,
            Path::new("/home/u/.local/state/archductor/logs"),
            NO_PATH,
            &[],
        );
        let older = current.replace(
            "  <key>ProcessType</key>\n  <string>Interactive</string>\n",
            "",
        );
        assert_ne!(older, current);

        let warning = launchd_priority_warning(&older).expect("an older plist is reported");
        assert!(warning.contains("archductor service install"), "{warning}");
        // Another process type is still the clamp, or worse.
        let background = current.replace(
            "<string>Interactive</string>",
            "<string>Background</string>",
        );
        assert!(launchd_priority_warning(&background).is_some());
        // `plutil` rewrites the file with tabs and its own key order.
        let reformatted =
            "<dict>\n\t<key>ProcessType</key>\n\t<string>Interactive</string>\n</dict>";
        assert_eq!(launchd_priority_warning(reformatted), None);
    }

    #[test]
    fn launchd_plist_records_the_path_and_escapes_it() {
        let plist = launchd_plist(
            Path::new("/opt/archductor/archcar"),
            None,
            Path::new("/logs"),
            "/home/u/a&b/bin:/usr/bin",
            &[],
        );

        // A raw `&` makes launchd reject the plist, and the service silently
        // never starts.
        assert!(plist.contains("/home/u/a&amp;b/bin:/usr/bin"), "{plist}");
        assert!(!plist.contains("a&b"), "{plist}");
        assert_eq!(
            env_from_unit(&plist, "PATH").as_deref(),
            Some("/home/u/a&b/bin:/usr/bin")
        );
    }

    #[test]
    fn service_units_record_apns_environment_when_supplied() {
        let extra = vec![
            (
                "ARCHDUCTOR_APNS_TEAM_ID".to_owned(),
                "UM8FW24DFH".to_owned(),
            ),
            (
                "ARCHDUCTOR_APNS_KEY_PATH".to_owned(),
                "/Users/dev/APNs Keys/AuthKey.p8".to_owned(),
            ),
        ];

        let plist = launchd_plist(
            Path::new("/opt/archductor/archcar"),
            None,
            Path::new("/logs"),
            NO_PATH,
            &extra,
        );
        let unit = systemd_unit(Path::new("/usr/local/bin/archcar"), None, NO_PATH, &extra);
        let script = windows_launcher_script(Path::new(r"C:\bin\archcar.exe"), None, "", &extra);

        assert_eq!(
            env_from_unit(&plist, "ARCHDUCTOR_APNS_TEAM_ID").as_deref(),
            Some("UM8FW24DFH")
        );
        assert_eq!(
            env_from_unit(&unit, "ARCHDUCTOR_APNS_KEY_PATH").as_deref(),
            Some("/Users/dev/APNs Keys/AuthKey.p8")
        );
        assert!(
            unit.contains(
                "Environment=ARCHDUCTOR_APNS_KEY_PATH=\"/Users/dev/APNs Keys/AuthKey.p8\""
            ),
            "{unit}"
        );
        assert_eq!(
            env_from_unit(&script, "ARCHDUCTOR_APNS_TEAM_ID").as_deref(),
            Some("UM8FW24DFH")
        );
    }

    #[test]
    fn the_windows_launcher_carries_the_environment_a_task_action_cannot() {
        let script = windows_launcher_script(
            Path::new(r"C:\Program Files\archductor\archcar.exe"),
            Some("127.0.0.1:7420"),
            r"C:\Users\dev\.local\bin;C:\Windows\system32",
            &[],
        );

        assert!(
            script.contains("set \"PATH=C:\\Users\\dev\\.local\\bin;C:\\Windows\\system32\""),
            "{script}"
        );
        assert!(
            script.contains("set \"ARCHDUCTOR_ARCHCAR_LISTEN=127.0.0.1:7420\""),
            "{script}"
        );
        // Quoted, because Program Files has a space in it.
        assert!(
            script.contains("\"C:\\Program Files\\archductor\\archcar.exe\""),
            "{script}"
        );
        // `start /B` would let the launcher exit immediately, and Task
        // Scheduler would then treat the daemon as finished.
        assert!(!script.contains("start "), "{script}");
        assert_eq!(
            env_from_unit(&script, "PATH").as_deref(),
            Some(r"C:\Users\dev\.local\bin;C:\Windows\system32")
        );
        assert_eq!(
            env_from_unit(&script, remote::LISTEN_ENV).as_deref(),
            Some("127.0.0.1:7420")
        );
    }

    #[test]
    fn the_windows_launcher_omits_an_absent_listener() {
        let script = windows_launcher_script(Path::new(r"C:\bin\archcar.exe"), None, "", &[]);

        assert!(!script.contains("ARCHDUCTOR_ARCHCAR_LISTEN"), "{script}");
        assert!(!script.contains("set \"PATH="), "{script}");
        assert_eq!(env_from_unit(&script, "PATH"), None);
    }

    #[test]
    fn the_windows_task_restarts_after_a_clean_exit_too() {
        let xml = windows_task_xml(Path::new(r"C:\cfg\archcar-service.cmd"), "DOMAIN\\dev");

        // RestartOnFailure alone leaves the same hole `Restart=on-failure`
        // does; the repeating trigger plus IgnoreNew is what closes it.
        assert!(xml.contains("<RestartOnFailure>"), "{xml}");
        assert!(xml.contains("<Interval>PT1M</Interval>"), "{xml}");
        assert!(
            xml.contains("<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>"),
            "{xml}"
        );
        assert!(xml.contains("<Repetition>"), "{xml}");
        // No time limit: a daemon that runs for a week is not a hung task.
        assert!(
            xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"),
            "{xml}"
        );
        assert!(
            xml.contains(r"/c &quot;C:\cfg\archcar-service.cmd&quot;") || xml.contains(r"/c "),
            "{xml}"
        );
        assert!(xml.contains("DOMAIN\\dev"), "{xml}");
    }

    #[test]
    fn the_windows_task_definition_is_utf16_with_a_bom() {
        // schtasks /Create /XML rejects UTF-8 and says nothing about encoding.
        let bytes = utf16le_with_bom("<Task/>");

        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        assert_eq!(&bytes[2..6], &[b'<', 0, b'T', 0]);
    }

    #[test]
    fn a_binary_in_the_windows_temp_directory_is_refused() {
        let err = ensure_durable_binary(Path::new(
            r"C:\Users\dev\AppData\Local\Temp\archductor\archcar.exe",
        ))
        .unwrap_err();

        assert!(err.to_string().contains("temporary mount"), "{err}");
        ensure_durable_binary(Path::new(r"C:\Program Files\archductor\archcar.exe")).unwrap();
    }

    #[test]
    fn every_supported_manager_reports_a_name_and_a_separator() {
        // Windows is a real manager now; `Unsupported` should be the only
        // variant that install refuses.
        for manager in [
            ServiceManager::Launchd,
            ServiceManager::Systemd,
            ServiceManager::ScheduledTask,
        ] {
            assert_ne!(manager, ServiceManager::Unsupported);
            assert!(!manager.as_str().is_empty());
        }
        assert_eq!(ServiceManager::ScheduledTask.path_separator(), ';');
        assert_eq!(ServiceManager::Systemd.path_separator(), ':');
    }

    #[test]
    fn an_explicit_missing_archcar_path_is_rejected() {
        let err = resolve_archcar_binary(Some("/definitely/not/here/archcar")).unwrap_err();
        assert!(err.to_string().contains("not found"), "{err}");
    }

    #[test]
    fn a_binary_inside_a_temporary_mount_is_refused() {
        // AppImages mount at /tmp/.mount_XXXX for the lifetime of the run; a
        // unit pointing there works until the next restart.
        let err =
            ensure_durable_binary(Path::new("/tmp/.mount_archdXYZ/usr/bin/archcar")).unwrap_err();

        assert!(err.to_string().contains("temporary mount"), "{err}");
        assert!(err.to_string().contains("--archcar-path"), "{err}");
        ensure_durable_binary(Path::new("/usr/bin/archcar")).unwrap();
    }

    #[test]
    fn merging_path_dirs_keeps_first_seen_order_and_drops_duplicates() {
        let merged = merge_path_dirs(
            vec![
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from("/usr/bin"),
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from(""),
                PathBuf::from("/nope"),
            ],
            |dir| dir != Path::new("/nope"),
        );

        assert_eq!(
            merged,
            vec![
                PathBuf::from("/opt/homebrew/bin"),
                PathBuf::from("/usr/bin")
            ]
        );
    }

    #[test]
    fn the_service_path_finds_tools_a_bare_launchd_path_would_miss() {
        // The whole point of recording a PATH: the manager default cannot see
        // Homebrew, so anything installed there is invisible to the daemon.
        let manager_default = ServiceManager::Launchd.default_path();
        assert!(!manager_default.contains("/opt/homebrew/bin"));
        assert!(!manager_default.contains(".local/bin"));
    }

    #[cfg(unix)]
    fn paths_in(dir: &Path) -> AppPaths {
        AppPaths {
            config_dir: dir.join("config"),
            data_dir: dir.join("data"),
            state_dir: dir.join("state"),
            cache_dir: dir.join("cache"),
            database_path: dir.join("data/archductor.db"),
            logs_dir: dir.join("state/logs"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn install_warns_when_another_daemon_already_holds_the_socket() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        let requested = remote::parse_listen_addr("0.0.0.0:7420").unwrap();

        // Nothing is serving yet: the service will get the socket.
        assert!(socket_conflict_warning(&paths, Some(requested), None).is_none());

        // The desktop app's on-demand daemon is what usually holds it. The
        // service cannot bind behind it, so a clean "installed" is a lie.
        let _listener =
            std::os::unix::net::UnixListener::bind(paths.archcar_endpoint_path()).unwrap();
        let warning = socket_conflict_warning(&paths, Some(requested), None).unwrap();
        assert!(warning.contains("0.0.0.0:7420"), "{warning}");
        assert!(warning.contains("quit and reopen"), "{warning}");

        // ...unless the daemon holding it is already serving that address,
        // which is every reinstall from inside a listening daemon.
        assert!(socket_conflict_warning(&paths, Some(requested), Some(requested)).is_none());

        // No remote access requested, nothing to warn about.
        assert!(socket_conflict_warning(&paths, None, None).is_none());
    }

    /// A loopback address that provably has no listener for as long as the
    /// returned socket lives: the port is bound without `SO_REUSEADDR` and
    /// never listened on. A port that was merely released is not that — the
    /// kernel can hand it to another test's listener, or pick it as a probe's
    /// own source port so the probe connects to itself.
    #[cfg(unix)]
    fn bound_but_not_listening() -> (rustix::fd::OwnedFd, std::net::SocketAddr) {
        use rustix::net::{AddressFamily, SocketType};
        let socket = rustix::net::socket(AddressFamily::INET, SocketType::STREAM, None).unwrap();
        let loopback = std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, 0);
        rustix::net::bind(&socket, &loopback).unwrap();
        let addr = rustix::net::getsockname(&socket)
            .unwrap()
            .try_into()
            .unwrap();
        (socket, addr)
    }

    #[cfg(unix)]
    #[test]
    fn disabling_remote_access_says_so_while_a_daemon_still_serves_it() {
        // Clearing the saved address only decides what the next daemon binds.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let warning = live_listener_warning(Some(addr)).expect("the listener is still up");
        assert!(warning.contains(&addr.to_string()), "{warning}");
        assert!(warning.contains("until it exits"), "{warning}");

        // Once that daemon exits nothing answers. Probe a port held without a
        // listener rather than the one just dropped, which concurrent tests
        // can take over before the probe lands.
        drop(listener);
        let (_held, quiet) = bound_but_not_listening();
        assert!(live_listener_warning(Some(quiet)).is_none());
        assert!(live_listener_warning(None).is_none());
    }

    #[test]
    fn a_wildcard_bind_is_probed_on_loopback() {
        // `0.0.0.0:<port>` is not an address a client can dial; the daemon
        // bound to it answers on loopback.
        let listener = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let wildcard = remote::parse_listen_addr(&format!("0.0.0.0:{port}")).unwrap();

        assert_eq!(
            dialable_addr(wildcard),
            std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port))
        );
        assert!(live_listener_warning(Some(wildcard)).is_some());
    }

    #[test]
    fn doctor_rows_resolve_against_the_given_path_not_the_process_path() {
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_executable(&bin.join("git"));

        let rows = doctor_rows(&bin.display().to_string(), NO_PATH);

        let git = rows.iter().find(|row| row.command == "git").unwrap();
        assert!(git.found(), "{git:?}");
        assert!(git.required);
        // `gh` exists on this machine but not in the PATH we handed in, which
        // is exactly the failure `service doctor` has to be able to see.
        let gh = rows.iter().find(|row| row.command == "gh").unwrap();
        assert!(!gh.found(), "{gh:?}");
        assert!(rows
            .iter()
            .any(|row| row.command == "claude" && !row.required));
    }

    #[test]
    fn doctor_verdict_names_every_problem_at_once() {
        // An empty PATH means `gh` is missing *and* no agent resolves. Naming
        // only the first sends the operator back for a second pass.
        let temp = tempfile::tempdir().unwrap();
        let (ok, feedback) =
            doctor_verdict(&doctor_rows(&temp.path().display().to_string(), NO_PATH));

        assert!(!ok);
        assert!(feedback.contains("gh"), "{feedback}");
        assert!(feedback.contains("any agent CLI"), "{feedback}");
    }

    #[test]
    fn a_missing_bus_without_linger_points_at_enable_linger() {
        let err = explain_start_failure(
            anyhow::anyhow!("systemctl --user daemon-reload failed: Failed to connect to bus"),
            ServiceManager::Systemd,
            false,
        );

        assert!(err.to_string().contains("enable-linger"), "{err}");
    }

    #[test]
    fn a_missing_bus_with_linger_already_on_points_at_the_user_manager() {
        // `enable-linger` immediately followed by `service setup` races the
        // user manager's start. Repeating the linger advice here would be
        // useless — linger is already on.
        let err = explain_start_failure(
            anyhow::anyhow!("systemctl --user daemon-reload failed: Failed to connect to bus"),
            ServiceManager::Systemd,
            true,
        );

        let text = err.to_string();
        assert!(text.contains("systemctl start user@"), "{text}");
        assert!(text.contains("has not started yet"), "{text}");
        assert!(
            !text.contains("enable-linger"),
            "linger is already on: {text}"
        );
    }

    #[test]
    fn an_unrelated_start_failure_is_passed_through_untouched() {
        let err = explain_start_failure(
            anyhow::anyhow!("systemctl --user enable failed: unit not found"),
            ServiceManager::Systemd,
            false,
        );

        assert_eq!(
            err.to_string(),
            "systemctl --user enable failed: unit not found"
        );
    }

    #[test]
    fn doctor_verdict_says_reinstall_only_for_tools_the_host_actually_has() {
        // `gh` on the host but not on the service PATH: re-recording the unit
        // is the fix, and the only fix worth printing.
        let temp = tempfile::tempdir().unwrap();
        let host = temp.path().join("host");
        std::fs::create_dir_all(&host).unwrap();
        for command in ["gh", "claude"] {
            write_executable(&host.join(command));
        }
        let service = temp.path().join("service");
        std::fs::create_dir_all(&service).unwrap();
        write_executable(&service.join("git"));

        let rows = doctor_rows(&service.display().to_string(), &host.display().to_string());
        let (ok, feedback) = doctor_verdict(&rows);

        assert!(!ok, "{feedback}");
        assert!(feedback.contains("reinstall"), "{feedback}");
        assert!(
            !feedback.contains("not installed on this machine"),
            "nothing here is missing from the host: {feedback}"
        );
    }

    #[test]
    fn a_reinstallable_gh_does_not_swallow_the_advice_about_missing_agents() {
        // `gh` on the host and no agent anywhere are independent problems with
        // independent fixes; re-recording PATH cannot conjure an agent CLI.
        let temp = tempfile::tempdir().unwrap();
        let host = temp.path().join("host");
        std::fs::create_dir_all(&host).unwrap();
        write_executable(&host.join("gh"));
        let service = temp.path().join("service");
        std::fs::create_dir_all(&service).unwrap();
        write_executable(&service.join("git"));

        let rows = doctor_rows(&service.display().to_string(), &host.display().to_string());
        let (ok, feedback) = doctor_verdict(&rows);

        assert!(!ok, "{feedback}");
        assert!(feedback.contains("reinstall"), "{feedback}");
        assert!(
            feedback.contains("no agent CLI is installed"),
            "the agent problem still needs its own fix: {feedback}"
        );
    }

    #[test]
    fn doctor_verdict_says_install_it_when_the_host_does_not_have_it_either() {
        // The case that cost real time in the container: `gh` was absent from
        // the machine entirely and the advice was still "reinstall the unit",
        // which can never fix it.
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        write_executable(&bin.join("git"));

        let rows = doctor_rows(&bin.display().to_string(), &bin.display().to_string());
        let (ok, feedback) = doctor_verdict(&rows);

        assert!(!ok, "{feedback}");
        assert!(
            feedback.contains("not installed on this machine"),
            "{feedback}"
        );
        assert!(
            !feedback.contains("reinstall"),
            "re-recording PATH cannot install a missing tool: {feedback}"
        );
    }

    #[test]
    fn doctor_verdict_is_ok_when_a_required_tool_and_one_agent_resolve() {
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        for command in ["git", "gh", "claude"] {
            write_executable(&bin.join(command));
        }

        let (ok, feedback) = doctor_verdict(&doctor_rows(&bin.display().to_string(), NO_PATH));

        assert!(ok, "{feedback}");
        // One agent is the bar; the others being absent is not a problem.
        assert!(feedback.contains("everything it needs"), "{feedback}");
    }

    #[cfg(unix)]
    fn write_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(not(unix))]
    fn write_executable(path: &Path) {
        std::fs::write(path.with_extension("exe"), "").unwrap();
    }
}
