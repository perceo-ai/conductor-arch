//! Copy for machines: the saved list, adding one, and copying or moving a
//! workspace between two.
//!
//! "Machine" is the one word for a computer running Archductor. The
//! environment variable that pins the app, the access-token file and the
//! CLI's flags are never named here.

use archductor_core::archcar::transfer::TransferError;

use crate::daemon::AddressError;
use crate::daemon::transfer::Step;

pub const TITLE: &str = "Machines";
pub const DETAIL: &str = "Work on this computer, or on another machine that runs Archductor.";
/// Under "This computer", where a saved machine shows its address.
pub const LOCAL_DETAIL: &str = "Where this app is running";
/// This computer, in the middle of a sentence: a fragment, so it starts
/// small.
#[must_use]
pub const fn here() -> &'static str {
    "this computer"
}
pub const IN_USE: &str = "In use";
pub const SWITCH: &str = "Switch";
pub const SWITCHING: &str = "Switching…";
pub const FORGET: &str = "Forget";
pub const RENAME: &str = "Rename";
pub const RENAME_FIELD: &str = "Name";
pub const ADD: &str = "Add machine…";
pub const LOADING: &str = "Reading your saved machines…";
pub const NONE_TITLE: &str = "No other machines yet";
pub const NONE_DETAIL: &str = "Add one to open the workspaces that run on another computer.";
pub const PINNED_TITLE: &str = "This window is tied to one machine";
pub const FORGET_CONFIRM: &str = "Forget";
pub const FORGET_DETAIL: &str =
    "Archductor will stop connecting to it. Its workspaces stay on that machine.";
pub const FORGET_ACTIVE_DETAIL: &str = "You're using it now, so Archductor goes back to this \
    computer. Its workspaces stay on that machine.";

pub const ADD_TITLE: &str = "Add a machine";
pub const ADD_DETAIL: &str = "Connect to another computer that runs Archductor.";
pub const ADDRESS: &str = "Address";
pub const ADDRESS_PLACEHOLDER: &str = "devbox:7420 or ssh://devbox";
pub const TOKEN: &str = "Access token";
pub const TOKEN_PLACEHOLDER: &str = "From Settings on that machine";
pub const NAME: &str = "Name (optional)";
pub const NAME_PLACEHOLDER: &str = "Devbox";
pub const ADD_CONFIRM: &str = "Add and switch";
pub const ADDING: &str = "Connecting…";
pub const NEARBY: &str = "On your Tailscale network";
pub const NEARBY_LOOKING: &str = "Looking for machines on your Tailscale network…";
pub const USE: &str = "Use";
pub const SAVED: &str = "Saved";
pub const NEEDS_TOKEN: &str = "Needs its access token";
pub const NO_TOKEN_NEEDED: &str = "Connects over SSH";

pub const WORKSPACES: &str = "Workspaces on this machine";
pub const MOVE_MENU: &str = "Copy or move";
pub const COPY_HERE: &str = "Copy to this computer";
pub const MOVE_CONFIRM: &str = "Move";
pub const STOP_AND_MOVE: &str = "Stop and move";
pub const CLONE_AND_CONTINUE: &str = "Clone and continue";
pub const CLONE_PLACEHOLDER: &str = "~/code";
pub const TRY_AGAIN: &str = "Try again";
pub const HIDE: &str = "Hide";
pub const DONE: &str = "Done";
pub const WORKING: &str = "Working…";
pub const STEPS: &str = "Steps";
pub const STEP_DONE: &str = "Done";
pub const STEP_RUNNING: &str = "In progress";
pub const STEP_WAITING: &str = "Not started";
pub const COPYING_DETAIL: &str =
    "Pushing its branch, then creating it here with its latest conversation.";
pub const RETRY_HINT: &str = "Nothing is lost. Trying again picks up where this stopped.";
pub const NOT_REACHED: &str = "One of the machines stopped answering";
pub const NO_FOLDER: &str = "Enter a folder to clone into";

#[must_use]
pub fn pinned(address: &str) -> String {
    format!(
        "Archductor was started for {address} only. Quit and open it the usual way to switch \
         machines or add one."
    )
}

#[must_use]
pub fn forget_title(name: &str) -> String {
    format!("Forget {name}?")
}

#[must_use]
pub fn rename_title(name: &str) -> String {
    format!("Rename {name}")
}

#[must_use]
pub fn renamed(name: &str) -> String {
    format!("Renamed to {name}")
}

#[must_use]
pub fn forget_label(name: &str) -> String {
    format!("Forget {name}")
}

#[must_use]
pub fn switch_label(name: &str) -> String {
    format!("Switch to {name}")
}

#[must_use]
pub fn forgot(name: &str) -> String {
    format!("Forgot {name}")
}

#[must_use]
pub fn added(name: &str) -> String {
    format!("Added {name}")
}

#[must_use]
pub fn use_label(name: &str) -> String {
    format!("Use {name}")
}

#[must_use]
pub fn bad_address(error: &AddressError) -> String {
    match error {
        AddressError::Empty => super::connection::ADDRESS_EMPTY.to_owned(),
        AddressError::Port(port) => super::connection::bad_port(port),
        AddressError::Ssh(_) => {
            "That SSH address isn't complete. Use ssh://name@machine".to_owned()
        }
    }
}

#[must_use]
pub fn move_to(machine: &str) -> String {
    format!("Move to {machine}…")
}

#[must_use]
pub fn actions_for(workspace: &str) -> String {
    format!("Copy or move {workspace}")
}

#[must_use]
pub fn move_title(workspace: &str, machine: &str) -> String {
    format!("Move {workspace} to {machine}?")
}

#[must_use]
pub fn move_detail(machine: &str) -> String {
    format!(
        "Its agents stop here, its branch is pushed, and it starts again on {machine} with its \
         conversation. The one here is archived once that has worked."
    )
}

#[must_use]
pub fn moving(workspace: &str, machine: &str) -> String {
    format!("Moving {workspace} to {machine}")
}

#[must_use]
pub fn copying(workspace: &str, machine: &str) -> String {
    format!("Copying {workspace} to {machine}")
}

#[must_use]
pub fn moved(workspace: &str, machine: &str) -> String {
    format!("Moved {workspace} to {machine}")
}

#[must_use]
pub fn copied(workspace: &str, machine: &str) -> String {
    format!("Copied {workspace} to {machine}")
}

#[must_use]
pub fn not_moved(workspace: &str) -> String {
    format!("Couldn't move {workspace}")
}

#[must_use]
pub fn not_copied(workspace: &str) -> String {
    format!("Couldn't copy {workspace}")
}

#[must_use]
pub fn step(step: Step, machine: &str) -> String {
    match step {
        Step::Stop => "Stop its agents".to_owned(),
        Step::Publish => "Push its branch".to_owned(),
        Step::Create => format!("Create it on {machine}"),
        Step::Resume => "Hand over the conversation".to_owned(),
        Step::Retire => "Archive the original".to_owned(),
    }
}

/// What a screen reader hears for one step: the step and where it stands.
#[must_use]
pub fn step_spoken(label: &str, standing: &str) -> String {
    format!("{label}: {standing}")
}

#[must_use]
pub fn agents_running(workspace: &str, sessions: usize) -> String {
    let agents = if sessions == 1 {
        "An agent is".to_owned()
    } else {
        format!("{sessions} agents are")
    };
    format!(
        "{agents} still working in {workspace}. Nothing has changed. Wait for the work to \
         finish, or stop it now and lose the turn in progress."
    )
}

#[must_use]
pub fn no_repository(machine: &str) -> String {
    format!("{machine} has no copy of this repository. Enter a folder there to clone it into.")
}

#[must_use]
pub fn clone_folder(machine: &str) -> String {
    format!("Folder on {machine}")
}

/// Why a copy or move stopped, for people. Core's own sentences are written
/// for a terminal and name its flags; these say the same without them.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn stopped(error: &TransferError) -> String {
    use TransferError as E;
    match error {
        E::Wire(_) => NOT_REACHED.to_owned(),
        E::Refused { machine, message } => match machine {
            Some(machine) => format!("{machine} refused: {message}"),
            None => message.clone(),
        },
        E::Unexpected { .. } => super::connection::NOT_UNDERSTOOD.to_owned(),
        E::SameDaemon { .. } | E::SameAddress { .. } => {
            "Both are the same machine, reached two ways. Choose a different one.".to_owned()
        }
        E::WorkspaceNotFound { workspace, machine } => {
            format!("{workspace} is no longer on {machine}.")
        }
        E::NoRemoteUrl { repository, .. } => format!(
            "The repository {repository} has no remote, so another machine has nothing to \
             fetch it from. Push it somewhere first."
        ),
        E::ChatNotFound { workspace, .. } => {
            format!("That chat is no longer open in {workspace}.")
        }
        E::LiveSessions {
            workspace,
            sessions,
            ..
        } => agents_running(workspace, sessions.len()),
        E::StopRefused {
            machine, message, ..
        } => format!("Couldn't stop an agent on {machine}: {message}"),
        E::StopSurvivors { machine, .. } => format!(
            "An agent on {machine} was stopped but left programs running. Nothing has been \
             pushed. Stop them there, then try again."
        ),
        E::StopUnconfirmed { machine, .. } => format!(
            "{machine} didn't confirm the agent stopped. Nothing has been pushed. Update \
             Archductor on {machine}, then try again."
        ),
        E::CommitFailed {
            workspace,
            machine,
            message,
        } => format!("Couldn't commit {workspace} on {machine}: {message}"),
        E::PushFailed {
            workspace,
            machine,
            message,
        } => format!("Couldn't push {workspace} from {machine}: {message}"),
        E::MissingRepository { machine, .. } => no_repository(
            machine
                .as_deref()
                .unwrap_or(super::connection::THIS_COMPUTER),
        ),
        E::CloneFailed { machine, message } => match machine {
            Some(machine) => format!("Couldn't clone the repository on {machine}: {message}"),
            None => format!("Couldn't clone the repository: {message}"),
        },
        E::RestoreFailed {
            workspace,
            machine,
            message,
        } => format!(
            "{workspace} is archived on {machine} and couldn't be restored: {message}. \
             Restore or delete it there, then try again."
        ),
        E::Diverged(diverged) => format!(
            "{} on {} has commits of its own on {}. Nothing has been changed. Bring that \
             branch up to date there, or rename that workspace, then try again.",
            diverged.workspace, diverged.machine, diverged.branch
        ),
        E::Retired {
            workspace,
            machine,
            branch,
        } => format!(
            "{workspace} is archived on {machine} and still holds the branch {branch}. \
             Nothing has been changed. Restore it there to move into it, or delete it."
        ),
        E::NameTaken {
            name,
            machine,
            used_by,
        } => format!(
            "{machine} already has a workspace called {name}, for {used_by}. Nothing has been \
             changed. Rename one of them, then try again."
        ),
        E::BranchRenamed {
            machine,
            requested,
            workspace,
            ..
        } => format!(
            "{machine} already had the branch {requested}, so it made {workspace} on another \
             one. The move stopped there and the original is untouched. Remove {workspace} on \
             {machine}, then try again."
        ),
        E::ConversationMissing {
            target_workspace,
            target,
            ..
        } => format!(
            "{target_workspace} is on {target} without its conversation. Remove it there, \
             then try again. The original is untouched."
        ),
        E::ChatNotOpened {
            workspace,
            machine,
            message,
        } => format!("Couldn't open a chat for {workspace} on {machine}: {message}"),
        E::StaleChatNotClosed {
            workspace,
            machine,
            message,
        } => format!("Couldn't close an old chat in {workspace} on {machine}: {message}"),
        E::TargetTooOld { machine } => format!(
            "Archductor on {machine} is too old to take a conversation into a workspace it \
             already has. Update it there, then try again."
        ),
        E::NothingToResume {
            workspace, machine, ..
        } => format!(
            "{workspace} is on {machine} and its branch is pushed, but its chat has nothing \
             to continue from. Start an agent there yourself."
        ),
        E::SessionNotStarted {
            workspace,
            machine,
            message,
        } => format!("Couldn't start an agent for {workspace} on {machine}: {message}"),
        E::HandoverRefused {
            workspace,
            machine,
            message,
        } => format!(
            "An agent started for {workspace} on {machine} but didn't take the conversation: \
             {message}"
        ),
        E::SessionEnded {
            workspace, machine, ..
        } => format!(
            "The agent started for {workspace} on {machine} stopped before it took the \
             conversation. The original is untouched. Check the agent there, then try again."
        ),
        E::HandoverTimedOut {
            workspace, machine, ..
        } => format!(
            "The agent for {workspace} on {machine} didn't take the conversation in time. \
             The original is untouched."
        ),
        E::ArchiveFailed {
            workspace,
            machine,
            message,
        } => format!(
            "{workspace} is running on its new machine, but the original on {machine} \
             couldn't be archived: {message}"
        ),
    }
}
