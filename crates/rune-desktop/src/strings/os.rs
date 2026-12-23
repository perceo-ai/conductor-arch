//! Opening things outside the app, and what goes wrong when it does.

use crate::os::Platform;
use crate::os::editors::Editor;
use crate::os::github::GithubError;
use crate::os::open::{LocalAction, Opener};

pub const SELECT_FOLDER: &str = "Select folder";
pub const LINK_REFUSED: &str = "That link was not opened. Archductor only opens web links, email links and files in the workspace.";

/// An editor's name. Product names keep their own capitals.
#[must_use]
pub const fn editor(editor: Editor) -> &'static str {
    match editor {
        Editor::Cursor => "Cursor",
        Editor::VsCode => "VS Code",
    }
}

/// What this platform calls its file manager.
#[must_use]
pub const fn file_manager(platform: Platform) -> &'static str {
    match platform {
        Platform::MacOs => "Finder",
        Platform::Windows => "File Explorer",
        Platform::Linux => "file manager",
    }
}

/// A menu item for one way of opening a path: "Open in Finder".
#[must_use]
pub fn opener(opener: Opener, platform: Platform) -> String {
    match opener {
        Opener::FileManager => format!("Open in {}", file_manager(platform)),
        Opener::DefaultApp => "Open in default app".to_owned(),
        Opener::Reveal => format!("Show in {}", file_manager(platform)),
        Opener::Editor(which) => format!("Open in {}", editor(which)),
    }
}

/// Why a local-only action is off while another machine is connected.
#[must_use]
pub fn needs_this_computer(action: LocalAction, machine: &str) -> String {
    let what = match action {
        LocalAction::OpenPath => "Opening this",
        LocalAction::OpenInEditor => "Opening this in an editor",
        LocalAction::RevealPath => "Showing this in the file manager",
        LocalAction::ListGithubWork => "Listing GitHub issues and pull requests",
    };
    format!(
        "{what} needs the files on this computer, but Archductor is connected to {machine}. \
         Switch to this computer in Settings to use it."
    )
}

#[must_use]
pub fn path_missing(path: &str) -> String {
    format!("{path} is no longer there, so it was not opened.")
}

#[must_use]
pub fn editor_not_installed(which: Editor) -> String {
    let name = editor(which);
    let command = which.spec().command;
    format!(
        "{name} was not found. Install it, or add its `{command}` command to your path, then try again."
    )
}

#[must_use]
pub fn editor_not_started(which: Editor, reason: &str) -> String {
    format!("{} did not start: {reason}", editor(which))
}

/// `action` is the menu item that failed: "Open in Finder".
#[must_use]
pub fn not_opened(action: &str, reason: &str) -> String {
    format!("{action} did not work: {reason}")
}

#[must_use]
pub fn link_not_opened(reason: &str) -> String {
    format!("The link was not opened: {reason}")
}

#[must_use]
pub fn folder_picker_unavailable(reason: &str) -> String {
    format!("The folder picker could not be shown ({reason}). Type the path instead.")
}

/// GitHub's command-line tool is missing.
pub const GITHUB_TOOL_MISSING: &str =
    "GitHub's command-line tool was not found. Install it from cli.github.com, then try again.";

pub const GITHUB_UNREADABLE: &str =
    "GitHub sent an answer this version of Archductor does not understand.";

/// Why a list from GitHub could not be loaded.
#[must_use]
pub fn github_problem(error: &GithubError) -> String {
    match error {
        GithubError::NotInstalled => GITHUB_TOOL_MISSING.to_owned(),
        GithubError::Failed { detail } => format!("GitHub could not be reached: {detail}"),
        GithubError::Unreadable => GITHUB_UNREADABLE.to_owned(),
    }
}
