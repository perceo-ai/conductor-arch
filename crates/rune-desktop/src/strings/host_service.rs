//! The background service card.

use crate::daemon::limits::DEFAULT_PORT;
use crate::screens::host_setup::service::{Manager, ToolState};

pub const TITLE: &str = "Background service";
pub const DETAIL: &str = "Keeps Archductor running on this machine after the window closes, and starts it again after a restart.";

// ---- Facts ----
pub const MANAGED_BY: &str = "Managed by";
pub const LISTENING: &str = "Other devices";
pub const STARTS: &str = "Starts";
pub const STARTS_AT_BOOT: &str = "When the machine starts";
pub const STARTS_AT_SIGN_IN: &str = "When you sign in";
pub const NOT_LISTENING: &str = "Cannot connect";
pub const UNSUPPORTED: &str = "This machine has no service manager Archductor can use, so the service cannot be installed here.";

/// What runs the service, in a person's words. Never the manager's own id.
#[must_use]
pub const fn manager(manager: Manager) -> &'static str {
    match manager {
        Manager::Launchd => "macOS, as a launch agent",
        Manager::Systemd => "Linux, as a user service",
        Manager::ScheduledTask => "Windows, as a scheduled task",
        Manager::Unsupported | Manager::Unknown => "Nothing on this machine",
    }
}

/// Who can connect on the address the service reports.
#[must_use]
pub fn listening(address: &str, network: bool) -> String {
    if network {
        format!("Can connect at {address}, with the access token")
    } else {
        format!("Cannot connect. Only apps on this machine can, at {address}")
    }
}

// ---- Install ----
pub const INSTALL_TITLE: &str = "Run in the background";
pub const REINSTALL_TITLE: &str = "Install again";
pub const INSTALL_DETAIL: &str = "Installs the service and starts it now.";
pub const REINSTALL_DETAIL: &str = "Replaces the service with a fresh one, using the address above and the tools this machine has now.";
pub const INSTALL: &str = "Install";
pub const REINSTALL: &str = "Reinstall";
pub const INSTALLING: &str = "Installing…";
pub const INSTALLED: &str = "The service is installed and running.";
pub const INSTALLED_STOPPED: &str = "The service is installed, but it has not started yet.";

pub const LISTEN_LABEL: &str = "Address for other devices (optional)";
/// The port a machine listens on unless told otherwise, as an example.
#[must_use]
pub fn listen_placeholder() -> String {
    DEFAULT_PORT.to_string()
}
pub const LISTEN_INVALID: &str =
    "Enter a port number, or an address and a port separated by a colon.";
pub const LISTEN_OFF: &str = "Left blank, no other device can connect.";
pub const LISTEN_LOCAL: &str = "Only apps on this machine will be able to connect.";
pub const LISTEN_NETWORK: &str =
    "Other devices that can reach this address will be able to connect with the access token.";

/// An example of the form that opens the service to other devices. The
/// address is data, not a sentence.
#[must_use]
pub fn listen_help() -> String {
    format!(
        "A port alone, such as {DEFAULT_PORT}, keeps the service to this machine. An address and a port, such as 0.0.0.0:{DEFAULT_PORT}, lets other devices connect."
    )
}

// ---- Remove ----
pub const REMOVE_TITLE: &str = "Remove the service";
pub const REMOVE_DETAIL: &str = "Archductor then runs only while it is in use.";
pub const REMOVE: &str = "Remove";
pub const REMOVING: &str = "Removing…";
pub const REMOVED: &str = "The service is removed.";
pub const REMOVE_ASK: &str = "Remove the background service?";
pub const REMOVE_ASK_DETAIL: &str = "Archductor will stop starting by itself on this machine, and other devices will no longer be able to connect to it. Agents that are running keep running until they finish.";

// ---- Tool check ----
pub const CHECK_TITLE: &str = "Check tools";
pub const CHECK_DETAIL: &str =
    "Finds out whether the service can use the tools agents need on this machine.";
pub const CHECK: &str = "Check";
pub const CHECKING: &str = "Checking…";
pub const TOOLS_OK: &str = "The service can use everything it needs.";
pub const TOOLS_NOT_OK: &str = "The service cannot use everything it needs. See below.";
pub const TOOLS: &str = "Tools";
pub const REQUIRED: &str = "Needed";
pub const OPTIONAL: &str = "One agent is enough";

/// Where a tool stands, and what to do about it.
#[must_use]
pub const fn tool_state(state: ToolState) -> &'static str {
    match state {
        ToolState::Found => "Found",
        ToolState::OutsideService => {
            "Installed, but the service cannot see it. Install the service again to fix this."
        }
        ToolState::Missing => "Not installed on this machine",
    }
}

/// What a screen reader says for one tool row.
#[must_use]
pub fn tool_row(name: &str, state: ToolState) -> String {
    format!("{name}: {}", tool_state(state))
}

pub const WARNINGS: &str = "Warnings";
