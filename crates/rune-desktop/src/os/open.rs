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
use super::host::{Host, OpenBoundaryError, RunError};
use super::links::{self, FileLink, LinkTarget};
use super::platform::Platform;
use super::{Category, run};
use crate::domain::language::Language;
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
    OutsideWorkspace,
    Editor(Editor, RunError),
    System(String),
}

/// Open `path` with `opener`. Does nothing but explain itself while a
/// remote machine is connected.
pub fn open_path(app: &mut AppState, path: PathBuf, opener: Opener) {
    open_path_with_boundary(app, path, opener, None);
}

fn open_path_with_boundary(
    app: &mut AppState,
    path: PathBuf,
    opener: Opener,
    workspace_root: Option<PathBuf>,
) {
    let key = open_notice_key(&path, opener);
    if let Availability::Unavailable(reason) = availability(app, opener.action()) {
        report_recoverable(app, key, reason);
        return;
    }
    let platform = app.os.platform;
    run(
        app,
        move |host| {
            let outcome = open_on_host(host, platform, &path, opener, workspace_root.as_deref());
            (path, outcome)
        },
        move |app, (path, outcome)| match outcome {
            Ok(()) => {
                app.os
                    .log
                    .write(Category::Open, &format!("{opener:?}: {}", path.display()));
                clear_recovered(app, &key);
            }
            Err(failure) => {
                report_recoverable(app, key, describe(&failure, &path, opener, platform));
            }
        },
    );
}

fn open_on_host(
    host: &Host,
    platform: Platform,
    path: &Path,
    opener: Opener,
    workspace_root: Option<&Path>,
) -> Result<(), Failure> {
    if !host.exists(path) {
        return Err(Failure::Missing);
    }
    match opener {
        Opener::FileManager | Opener::DefaultApp => match workspace_root {
            Some(root) => host
                .open_path_inside(root, path)
                .map_err(|error| match error {
                    OpenBoundaryError::OutsideWorkspace => Failure::OutsideWorkspace,
                    OpenBoundaryError::System(reason) => Failure::System(reason),
                }),
            None => host.open_path(path).map_err(Failure::System),
        },
        Opener::Reveal => host.reveal_path(path).map_err(Failure::System),
        Opener::Editor(editor) => editor
            .open(host, platform, path)
            .map_err(|error| Failure::Editor(editor, error)),
    }
}

fn describe(failure: &Failure, path: &Path, opener: Opener, platform: Platform) -> String {
    match failure {
        Failure::Missing => copy::path_missing(&path.display().to_string()),
        Failure::OutsideWorkspace => copy::LINK_REFUSED.to_owned(),
        Failure::Editor(editor, RunError::NotFound { .. }) => copy::editor_not_installed(*editor),
        Failure::Editor(editor, error) => copy::editor_not_started(*editor, &error.to_string()),
        Failure::System(reason) => copy::not_opened(&copy::opener(opener, platform), reason),
    }
}

/// Open a web or mail link outside the app. Anything else is refused.
pub fn open_url(app: &mut AppState, tx: &mut Tx, url: &str) {
    if follow_link(app, tx, url, None).is_some() {
        report_recoverable(app, link_notice_key(url), copy::LINK_REFUSED.to_owned());
    }
}

/// Follow a link from agent output, shown for the workspace whose folder is
/// `folder`.
///
/// Web and mail links open outside the app. A link to a text-like file in
/// the workspace is returned, for the caller to show in a file tab. Common
/// artifact files open in the operating system's default app. Everything else
/// is refused, with a notice.
pub fn follow_link(
    app: &mut AppState,
    tx: &mut Tx,
    href: &str,
    folder: Option<&str>,
) -> Option<FileLink> {
    let link_key = link_notice_key(href);
    match links::classify(href, folder) {
        LinkTarget::External(url) => {
            match tx.open_url(&url) {
                Ok(()) => {
                    app.os.log.write(Category::Open, "a link, in the browser");
                    clear_recovered(app, &link_key);
                }
                Err(error) => {
                    report_recoverable(app, link_key, copy::link_not_opened(&error.to_string()));
                }
            }
            None
        }
        LinkTarget::File(file) if opens_in_default_app(&file.path) => {
            let Some(folder) = folder else {
                report_recoverable(app, link_key, copy::LINK_REFUSED.to_owned());
                return None;
            };
            let path = absolute_path(folder, &file.path);
            open_path_with_boundary(app, path, Opener::DefaultApp, Some(PathBuf::from(folder)));
            clear_recovered(app, &link_key);
            None
        }
        LinkTarget::File(file) => {
            clear_recovered(app, &link_key);
            Some(file)
        }
        LinkTarget::InPage => None,
        LinkTarget::Refused(_) => {
            report_recoverable(app, link_key, copy::LINK_REFUSED.to_owned());
            None
        }
    }
}

fn opens_in_default_app(path: &str) -> bool {
    if Language::of(path).preview.is_some() {
        return false;
    }
    let Some((_, extension)) = path.rsplit_once('.') else {
        return false;
    };
    [
        "pdf", "rtf", "doc", "docx", "odt", "pages", "epub", "xls", "xlsx", "ods", "numbers",
        "ppt", "pptx", "odp", "key", "csv", "tsv", "png", "jpg", "jpeg", "gif", "webp", "avif",
        "heic", "heif", "tif", "tiff", "bmp", "ico", "mp4", "mov", "m4v", "webm", "mp3", "m4a",
        "wav", "aiff", "flac", "zip", "gz", "tgz", "tar", "7z", "rar", "sqlite", "sqlite3", "db",
        "db3", "parquet", "feather", "arrow", "avro", "orc",
    ]
    .iter()
    .any(|known| extension.eq_ignore_ascii_case(known))
}

/// Log a problem and show it in the shell's notice line.
fn report(app: &mut AppState, message: String) {
    app.os.log.write(Category::Error, &message);
    app.shell.notice = Some(message);
}

fn report_recoverable(app: &mut AppState, key: String, message: String) {
    app.os.open_notice = Some((key, message.clone()));
    report(app, message);
}

fn clear_recovered(app: &mut AppState, key: &str) {
    let Some((stored_key, stored_message)) = &app.os.open_notice else {
        return;
    };
    if stored_key != key {
        return;
    }
    if app.shell.notice.as_deref() == Some(stored_message.as_str()) {
        app.shell.notice = None;
    }
    app.os.open_notice = None;
}

fn open_notice_key(path: &Path, opener: Opener) -> String {
    format!("{opener:?}:{}", path.display())
}

fn link_notice_key(href: &str) -> String {
    format!("link:{href}")
}

#[cfg(test)]
mod tests {
    use super::{Failure, Opener, absolute_path, open_on_host, workspace_folder};
    use crate::os::host::Host;
    use crate::os::platform::Platform;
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

    #[cfg(unix)]
    #[test]
    fn the_host_side_open_rechecks_workspace_boundaries() {
        use std::fs;
        use std::os::unix::fs as unix_fs;

        let base =
            std::env::temp_dir().join(format!("archductor-open-boundary-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let workspace = base.join("workspace");
        let outside = base.join("outside");
        fs::create_dir_all(&workspace).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("outside.pdf"), b"pdf").unwrap();

        let late = workspace.join("late.pdf");
        let host = Host::system();
        assert!(
            !host.exists(&late),
            "the link target was missing at click time"
        );
        unix_fs::symlink(outside.join("outside.pdf"), &late).unwrap();

        assert_eq!(
            open_on_host(
                &host,
                Platform::CURRENT,
                &late,
                Opener::DefaultApp,
                Some(&workspace)
            ),
            Err(Failure::OutsideWorkspace)
        );

        fs::remove_dir_all(base).unwrap();
    }
}
