//! The readiness card, the setup gate and the file-access card.

pub const TITLE: &str = "Readiness";
pub const DETAIL: &str = "The tools this machine needs before an agent can work.";
pub const CHECK_AGAIN: &str = "Check again";
pub const CHECKING: &str = "Checking…";
pub const REQUIRED: &str = "Required";
pub const OPTIONAL: &str = "Optional";
pub const ALL_READY: &str = "GitHub and at least one coding agent are ready.";
pub const RESTART_HINT: &str = "Restart Archductor if the tool was only just installed.";
pub const ROWS: &str = "Readiness checks";

// ---- The gate ----
pub const GATE_TITLE: &str = "Finish setup";
pub const GATE_LOCAL: &str = "Archductor needs the GitHub command line tool and at least one signed-in coding agent before agents can work.";
pub const GATE_FILE_ACCESS: &str =
    "Archductor needs permission to read the folders your repositories live in.";
pub const NOT_NOW: &str = "Not now";
pub const USE_THIS_COMPUTER: &str = "Use this computer";
pub const PINNED: &str = "This app was started pinned to that machine, so it cannot switch from here. Start it without the pin to use this computer.";

// ---- File access ----
pub const FILE_ACCESS_TITLE: &str = "File access";
pub const ALLOW_ACCESS: &str = "Allow access";
pub const SHOW_SERVICE: &str = "Not listed? Show the service file";
pub const RESTARTING: &str = "Restarting the background service…";
pub const WAITING: &str = "Waiting for the permission. This card clears itself once it is granted.";
pub const FOLDERS: &str = "Blocked folders";
pub const SERVICE_NOT_FOUND: &str =
    "The background service file could not be found on this computer.";

/// What the gate says when the machine that is not ready is another one.
#[must_use]
pub fn gate_remote(machine: &str) -> String {
    format!(
        "These tools are checked on {machine}, not on this computer. Install or sign in to them \
         there, or use this computer instead."
    )
}

/// The file-access explanation for this computer. `macOS` and the settings
/// pane keep their own capitals, so this is not a constant.
#[must_use]
pub fn file_access_local() -> String {
    "macOS is blocking Archductor's background service from these folders. Repositories \
     inside them cannot be added until it is allowed."
        .to_owned()
}

#[must_use]
pub fn file_access_steps() -> String {
    "Turn on archcar under Full Disk Access in System Settings, then come back here. The \
     background service restarts on its own."
        .to_owned()
}

#[must_use]
pub fn file_access_remote(machine: &str) -> String {
    format!(
        "The background service on {machine} is blocked from these folders. The permission \
         has to be granted on that machine."
    )
}

#[must_use]
pub fn restart_failed(reason: &str) -> String {
    format!(
        "The background service could not be restarted. {reason} Quit and reopen Archductor \
         to restart it."
    )
}

#[must_use]
pub fn settings_not_opened(reason: &str) -> String {
    format!("System Settings could not be opened. {reason}")
}

/// A link that installs what a row is missing: "Get Claude".
#[must_use]
pub fn get(what: &str) -> String {
    format!("Get {what}")
}

/// The name of GitHub's command line tool, for its install link.
#[must_use]
pub const fn github_cli() -> &'static str {
    "GitHub CLI"
}

/// What a row is called to a screen reader: its name and where it stands.
/// The name the daemon gives the row that stands for every coding agent.
#[must_use]
pub const fn agent_row() -> &'static str {
    "Coding agent"
}

#[must_use]
pub fn row_label(name: &str, status: &str) -> String {
    format!("{name}: {status}")
}

#[must_use]
pub fn refresh_problem(reason: &str) -> String {
    format!("{reason} {RESTART_HINT}")
}
