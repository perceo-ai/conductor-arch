//! The pairing card and the pairing window.

pub const TITLE: &str = "Pair a phone";
pub const DETAIL: &str = "Connect the Archductor phone app to this computer by scanning a code.";

// ---- What is in the way ----
pub const NOT_LISTENING: &str = "A phone connects over the network, and the background service is not listening on it. Install the service with network access, then pair.";
pub const THIS_COMPUTER_ONLY: &str = "The background service only accepts connections from this computer. Install it again with network access to pair a phone.";
pub const NO_TOKEN: &str = "This computer has no access token yet. Create one to pair a phone.";
pub const UNREADABLE: &str = "The background service reports an address Archductor cannot read. Install the service again to fix it.";

pub const ADDRESS: &str = "Reachable at";
pub const TOKEN_FILE: &str = "Token kept in";
pub const SHOW_CODE: &str = "Show pairing code";
pub const COPY_TOKEN: &str = "Copy access token";
pub const COPIED: &str = "Access token copied";
pub const COPIED_DETAIL: &str = "It is cleared from the clipboard after one minute.";

// ---- The access token ----
pub const TOKEN_TITLE: &str = "Access token";
pub const TOKEN_DETAIL: &str =
    "Anyone with the token can control this computer. Replace it if it may have been seen.";
pub const TOKEN_MISSING_DETAIL: &str =
    "A phone or another computer proves who it is with this token.";
pub const REPLACE: &str = "Replace token";
pub const REPLACING: &str = "Replacing…";
pub const CREATE: &str = "Create token";
pub const CREATING: &str = "Creating…";
pub const REPLACED: &str = "New token in place. Pair phones again, and update saved machines.";
pub const REPLACE_TITLE: &str = "Replace the access token?";
pub const REPLACE_MESSAGE: &str = "Every paired phone and every computer that saved this machine stops connecting until it has the new token.";
pub const REPLACE_CONFIRM: &str = "Replace token";

// ---- The pairing window ----
pub const WINDOW_TITLE: &str = "Pair a phone";
pub const WINDOW_HEADING: &str = "Scan with the Archductor phone app";
pub const CODE_LABEL: &str = "Pairing code";
pub const PREPARING: &str = "Finding this computer's address…";
pub const KEEP_PRIVATE: &str = "This code holds the access token. Anyone who scans it can control this computer, so do not share a picture of it.";
pub const CODE_GONE: &str =
    "This code is no longer current. Close this window and open the code again.";
pub const NOT_READY: &str = "This computer is not ready to pair. Check the pairing card.";
pub const NO_ADDRESS: &str =
    "Archductor could not work out an address a phone can reach this computer at.";
pub const NO_CODE: &str = "The pairing details are too long to fit in a code.";
/// What the phone calls this computer when it has no name of its own.
pub const THIS_COMPUTER: &str = "This computer";

/// Where the service listens when it listens everywhere.
#[must_use]
pub fn every_address(port: u16) -> String {
    format!("Every network address of this computer, port {port}")
}

/// Under the code: the address the phone will dial.
#[must_use]
pub fn dials(address: &str) -> String {
    format!("The phone will connect to {address}")
}

/// Shown while the page is about another machine.
#[must_use]
pub fn about_this_computer(machine: &str) -> String {
    format!("Pairing connects a phone to this computer, not to {machine}.")
}
