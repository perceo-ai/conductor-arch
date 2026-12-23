//! Opening things outside the app: links in the browser, files and folders
//! in the file manager, the default app or an editor.
//!
//! Paths only mean something on the computer that holds the files. While the
//! app is connected to another machine, every action here that takes a path
//! is unavailable, and says why ([`availability`]). A view asks before it
//! draws, so the control is disabled with the reason as its help text; the
//! functions that act check again, so nothing slips through a shortcut.
//!
//! Problems are written to the log and shown in the shell's notice line.

use std::path::{Path, PathBuf};

use rune::Tx;

use super::editors::Editor;
use super::host::{Host, RunError};
use super::links::{self, FileLink, LinkTarget};
use super::platform::Platform;
use super::{Category, run};
use crate::state::AppState;
use crate::strings::os as copy;

/// What a path names. It decides which ways of opening it are offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    Folder,
    File,
}

/// A way to open a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opener {
    /// A folder, in the file manager.
    FileManager,
    /// A file, in whatever app the operating system uses for its type.
    DefaultApp,
    /// A file, selected in the file manager.
    Reveal,
    Editor(Editor),
}

/// Something that needs the files, or the programs, of this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalAction {
    OpenPath,
    OpenInEditor,
    RevealPath,
    /// Listing a repository's GitHub issues and pull requests.
    ListGithubWork,
}

/// Whether an action can run right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    Available,
    /// It cannot, and this is the sentence that says why.
    Unavailable(String),
}

impl Availability {
    #[must_use]
    pub const fn is_available(&self) -> bool {
        matches!(self, Self::Available)
    }

    /// The reason to show beside a disabled control.
    #[must_use]
    pub fn reason(&self) -> Option<&str> {
        match self {
            Self::Available => None,
            Self::Unavailable(reason) => Some(reason),
        }
    }
}

/// Whether `action` can run: it cannot while a remote machine is connected.
#[must_use]
pub fn availability(app: &AppState, action: LocalAction) -> Availability {
    if app.daemon.is_remote() {
        Availability::Unavailable(copy::needs_this_computer(action, &app.daemon.label()))
    } else {
        Availability::Available
    }
}

/// One row of an "Open in" menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenEntry {
    pub opener: Opener,
    pub label: String,
    pub availability: Availability,
}

/// The ways to open a path of this kind, in menu order: the operating
/// system's own first, then each editor.
#[must_use]
pub fn entries(app: &AppState, kind: PathKind) -> Vec<OpenEntry> {
    let system: &[Opener] = match kind {
        PathKind::Folder => &[Opener::FileManager],
        PathKind::File => &[Opener::DefaultApp, Opener::Reveal],
    };
    system
        .iter()
        .copied()
        .chain(Editor::ALL.map(Opener::Editor))
        .map(|opener| OpenEntry {
            opener,
            label: copy::opener(opener, app.os.platform),
            availability: availability(app, opener.action()),
        })
        .collect()
}

impl Opener {
    const fn action(self) -> LocalAction {
        match self {
            Self::FileManager | Self::DefaultApp => LocalAction::OpenPath,
            Self::Reveal => LocalAction::RevealPath,
            Self::Editor(_) => LocalAction::OpenInEditor,
        }
    }
}

/// The folder "Open in" should use for a workspace: its own worktree, and
/// the repository's checkout only while the workspace has no folder yet.
#[must_use]
pub fn workspace_folder<'a>(
    worktree: Option<&'a str>,
    repository: Option<&'a str>,
) -> Option<&'a str> {
    worktree
        .filter(|path| !path.is_empty())
        .or(repository.filter(|path| !path.is_empty()))
}

/// The absolute path of a file given relative to a workspace folder: the
/// opposite direction to [`links::workspace_file`].
#[must_use]
pub fn absolute_path(folder: &str, relative: &str) -> PathBuf {
    Path::new(folder).join(relative.trim_start_matches(['/', '\\']))
}

/// Why a path did not open.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    Missing,
    Editor(Editor, RunError),
    System(String),
}

/// Open `path` with `opener`. Does nothing but explain itself while a
/// remote machine is connected.
pub fn open_path(app: &mut AppState, path: PathBuf, opener: Opener) {
    if let Availability::Unavailable(reason) = availability(app, opener.action()) {
        report(app, reason);
        return;
    }
    let platform = app.os.platform;
    run(
        app,
        move |host| {
            let outcome = open_on_host(host, platform, &path, opener);
            (path, outcome)
        },
        move |app, (path, outcome)| match outcome {
            Ok(()) => app
                .os
                .log
                .write(Category::Open, &format!("{opener:?}: {}", path.display())),
            Err(failure) => report(app, describe(&failure, &path, opener, platform)),
        },
    );
}

fn open_on_host(
    host: &Host,
    platform: Platform,
    path: &Path,
    opener: Opener,
) -> Result<(), Failure> {
    if !host.exists(path) {
        return Err(Failure::Missing);
    }
    match opener {
        Opener::FileManager | Opener::DefaultApp => host.open_path(path).map_err(Failure::System),
        Opener::Reveal => host.reveal_path(path).map_err(Failure::System),
        Opener::Editor(editor) => editor
            .open(host, platform, path)
            .map_err(|error| Failure::Editor(editor, error)),
    }
}

fn describe(failure: &Failure, path: &Path, opener: Opener, platform: Platform) -> String {
    match failure {
        Failure::Missing => copy::path_missing(&path.display().to_string()),
        Failure::Editor(editor, RunError::NotFound { .. }) => copy::editor_not_installed(*editor),
        Failure::Editor(editor, error) => copy::editor_not_started(*editor, &error.to_string()),
        Failure::System(reason) => copy::not_opened(&copy::opener(opener, platform), reason),
    }
}

/// Open a web or mail link outside the app. Anything else is refused.
pub fn open_url(app: &mut AppState, tx: &mut Tx, url: &str) {
    if follow_link(app, tx, url, None).is_some() {
        report(app, copy::LINK_REFUSED.to_owned());
    }
}

/// Follow a link from agent output, shown for the workspace whose folder is
/// `folder`.
///
/// Web and mail links open outside the app. A link to a file in the
/// workspace is returned, for the caller to show in a file tab. Everything
/// else is refused, with a notice.
pub fn follow_link(
    app: &mut AppState,
    tx: &mut Tx,
    href: &str,
    folder: Option<&str>,
) -> Option<FileLink> {
    match links::classify(href, folder) {
        LinkTarget::External(url) => {
            match tx.open_url(&url) {
                Ok(()) => app.os.log.write(Category::Open, "a link, in the browser"),
                Err(error) => report(app, copy::link_not_opened(&error.to_string())),
            }
            None
        }
        LinkTarget::File(file) => Some(file),
        LinkTarget::InPage => None,
        LinkTarget::Refused(_) => {
            report(app, copy::LINK_REFUSED.to_owned());
            None
        }
    }
}

/// Log a problem and show it in the shell's notice line.
fn report(app: &mut AppState, message: String) {
    app.os.log.write(Category::Error, &message);
    app.shell.notice = Some(message);
}

#[cfg(test)]
mod tests {
    use super::{absolute_path, workspace_folder};
    use std::path::Path;

    #[test]
    fn a_workspace_opens_its_own_folder_before_the_repository() {
        assert_eq!(
            workspace_folder(Some("/w/tokyo"), Some("/repo")),
            Some("/w/tokyo")
        );
        assert_eq!(workspace_folder(Some(""), Some("/repo")), Some("/repo"));
        assert_eq!(workspace_folder(None, Some("/repo")), Some("/repo"));
        assert_eq!(workspace_folder(None, None), None);
    }

    #[test]
    fn a_relative_file_is_joined_to_the_folder() {
        assert_eq!(
            absolute_path("/w/tokyo/", "src/a.rs"),
            Path::new("/w/tokyo/src/a.rs")
        );
        assert_eq!(
            absolute_path("/w/tokyo", "/src/a.rs"),
            Path::new("/w/tokyo/src/a.rs")
        );
    }
}
