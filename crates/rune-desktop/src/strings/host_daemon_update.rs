//! The update card: the version of Archductor running on the machine.

use archductor_core::self_update::InstallChannel;

pub const TITLE: &str = "Updates";
pub const DETAIL: &str = "The version of Archductor running on this machine.";

// ---- Facts ----
pub const CURRENT: &str = "Installed version";
pub const LATEST: &str = "Latest version";
pub const NOT_CHECKED: &str = "Not checked yet";
pub const CHECKED: &str = "Last checked";
pub const CHANNEL: &str = "Installed with";

/// How Archductor was installed on the machine, which decides how it is
/// updated. Product names keep their own capitals.
#[must_use]
pub const fn channel(channel: InstallChannel) -> &'static str {
    match channel {
        InstallChannel::Tarball => "Archductor's installer",
        InstallChannel::DesktopApp => "The desktop app",
        InstallChannel::Homebrew => "Homebrew",
        InstallChannel::Nix => "Nix",
        InstallChannel::Apt => "apt",
        InstallChannel::Rpm => "rpm",
        InstallChannel::Pacman => "pacman",
        InstallChannel::AppImage => "AppImage",
        InstallChannel::Development => "A development build",
        InstallChannel::Unsupported => "An installer Archductor does not know",
    }
}

// ---- Where it stands ----
pub const UP_TO_DATE: &str = "This machine is up to date.";
pub const DEVELOPMENT: &str =
    "This is a development build, so it does not update itself. Build it again to update.";
pub const MANAGED: &str =
    "Archductor does not update itself on this machine. Update it the way it was installed.";

/// A newer version is on disk and waits for the service to restart.
#[must_use]
pub fn restart_pending(version: Option<&str>) -> String {
    match version {
        Some(version) => format!(
            "Version {version} is installed and starts the next time Archductor restarts on this machine."
        ),
        None => "A newer version is installed and starts the next time Archductor restarts on this machine."
            .to_owned(),
    }
}

// ---- Automatic updates ----
pub const AUTO: &str = "Update automatically";
pub const AUTO_DETAIL: &str = "Installs new versions while no agent is working.";
pub const AUTO_FAILED: &str = "Automatic updates could not be changed";

// ---- Updating ----
pub const APPLY: &str = "Update now";
pub const APPLYING: &str = "Updating…";
pub const RESTARTING: &str = "Restarting…";
pub const APPLY_TITLE: &str = "Update Archductor";
pub const APPLY_DETAIL: &str =
    "Archductor restarts on this machine to finish. That takes a few seconds.";

#[must_use]
pub fn apply_title(version: Option<&str>) -> String {
    version.map_or_else(
        || APPLY_TITLE.to_owned(),
        |version| format!("Update to version {version}"),
    )
}

#[must_use]
pub fn updated(version: &str) -> String {
    format!("Updated to version {version}.")
}

#[must_use]
pub fn restart_timed_out(version: &str) -> String {
    format!(
        "Version {version} was installed, but Archductor has not come back after a minute. Refresh to check again."
    )
}

// ---- Agents are working ----
pub const BUSY_TITLE: &str = "Agents are working";
pub const BUSY_DETAIL: &str = "Updating restarts Archductor on this machine, which stops every agent that is working. Wait for them to finish, or update anyway.";
pub const UPDATE_ANYWAY: &str = "Update anyway";
pub const FORCE_ASK: &str = "Update and stop the agents?";
pub const FORCE_ASK_DETAIL: &str = "Every agent working on this machine stops where it is. Their work so far is kept, but what they were doing is not finished.";
