//! The connection to a machine's background service.
//!
//! One word per thing: the computer in front of the person is "this
//! computer", anything the app connects to is a "machine", and the process
//! it talks to there is "Archductor's background service".

pub const CONNECTING: &str = "Connecting…";
pub const UNREACHABLE_TITLE: &str = "Can't reach Archductor's background service";
pub const RETRY: &str = "Try again";
pub const THIS_COMPUTER: &str = "This computer";
pub const LOST: &str = "Reconnecting to Archductor's background service…";
pub const NO_LIVE_UPDATES: &str = "Live updates are off. Restart Archductor to turn them back on.";

pub const NOT_ANSWERING: &str = "Archductor's background service isn't answering";
pub const TIMED_OUT: &str = "Archductor's background service took too long to answer";
pub const BUSY: &str = "Archductor's background service is busy. Try again in a moment";
pub const SERVICE_NOT_STARTED: &str =
    "Archductor's background service is installed but hasn't started. Open settings to restart it";
pub const WRONG_TOKEN: &str = "That machine didn't accept the access token";
pub const NOT_UNDERSTOOD: &str =
    "The background service sent an answer this version doesn't understand. Update Archductor";
pub const NOT_KNOWN: &str = "Archductor's background service didn't answer this. It may be \
                              older than the app. Update it in settings";
pub const SWITCHED: &str = "You switched machines before this finished";
pub const PINNED: &str =
    "This window was started for one machine only, so it can't switch to another";
pub const UNKNOWN_MACHINE: &str = "That machine is no longer saved";
pub const MACHINES_NOT_SAVED: &str = "Your saved machines couldn't be read or changed";
pub const ADDRESS_EMPTY: &str = "Enter the machine's address";
pub const TOKEN_NEEDED: &str = "Enter the machine's access token";
pub const NAME_NEEDED: &str = "Enter a name";

pub const SSH_UNKNOWN_HOST: &str = "This computer hasn't connected to that machine over SSH \
    before. Connect to it once from a terminal to accept its key, then try again";
pub const SSH_KEY_REFUSED: &str =
    "That machine didn't accept your SSH key. Add your key to it, then try again";
pub const SSH_PROGRAM_MISSING: &str = "Connected over SSH, but couldn't find Archductor on \
    that machine. Add the full path to it at the end of the address";
pub const SSH_NOT_INSTALLED: &str = "SSH isn't installed on this computer";
pub const SSH_FAILED: &str = "Couldn't connect to that machine over SSH";

/// The line under the title when the service cannot be reached.
#[must_use]
pub fn unreachable_detail(reason: &str) -> String {
    format!("{reason}. Archductor will keep trying.")
}

/// The sidebar's line while the connection to `machine` is down.
#[must_use]
pub fn reconnecting_to(machine: &str) -> String {
    format!("Reconnecting to {machine}…")
}

/// Shown when choosing another machine did not work.
#[must_use]
pub fn switch_failed(reason: &str) -> String {
    format!("Couldn't switch machine. {reason}.")
}

#[must_use]
pub fn bad_port(port: &str) -> String {
    format!("“{port}” isn't a port number")
}
