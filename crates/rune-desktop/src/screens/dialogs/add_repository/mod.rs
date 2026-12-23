//! Add repository: one already on disk, or a clone of one from GitHub.

mod view;

use std::path::PathBuf;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{TextEdit, Tx};

use super::form::Submit;
use super::picker::Fetch;
use super::{Form as Open, Serial};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::os::github::{self, GithubRepository};
use crate::os::window::{self, FolderChoice};
use crate::state::AppState;
use crate::strings::dialogs::{self as shared, add_repository as copy, github as github_copy};

pub use view::view;

pub const KEY: &str = "add-repository";

/// Where the repository comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    /// A folder on the machine's disk.
    #[default]
    Local,
    /// A clone of one of the person's GitHub repositories.
    Clone,
}

impl Source {
    pub const ALL: [Self; 2] = [Self::Local, Self::Clone];
}

/// A field that failed its check before anything was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    Path,
    Repository,
    Destination,
}

#[derive(Default)]
pub struct Form {
    pub source: Source,
    pub path: TextEdit,
    pub name: TextEdit,
    pub destination: TextEdit,
    pub filter: TextEdit,
    pub repositories: Fetch<GithubRepository>,
    /// The `owner/name` of the repository to clone.
    pub selected: Option<String>,
    pub invalid: Option<Invalid>,
    pub submit: Submit,
}

impl Form {
    #[must_use]
    pub fn selected_repository(&self) -> Option<&GithubRepository> {
        let selected = self.selected.as_deref()?;
        self.repositories
            .items()
            .iter()
            .find(|repository| repository.full_name == selected)
    }

    /// Where the clone lands: the chosen folder plus the repository's name.
    #[must_use]
    pub fn clone_destination(&self) -> Option<String> {
        let parent = self.destination.text.trim();
        let repository = self.selected_repository()?;
        (!parent.is_empty()).then(|| join(parent, &repository.name))
    }
}

/// `parent/name`, whatever separators `parent` ends with.
fn join(parent: &str, name: &str) -> String {
    let parent = parent.trim_end_matches(['/', '\\']);
    if parent.is_empty() {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

pub enum Msg {
    Show(Source),
    /// The list of repositories arrived, or the reason it did not.
    Listed(Serial, Result<Vec<GithubRepository>, String>),
    Reload,
    Select(Option<String>),
    PickedPath(String),
    PickedDestination(String),
    Submit,
    Answered(Serial, Result<String, DaemonError>),
}

pub fn form(app: &AppState) -> Option<&Form> {
    match &app.screens.dialogs.form {
        Some(Open::AddRepository(form)) => Some(form),
        _ => None,
    }
}

pub fn form_mut(app: &mut AppState) -> Option<&mut Form> {
    match &mut app.screens.dialogs.form {
        Some(Open::AddRepository(form)) => Some(form),
        _ => None,
    }
}

pub fn update(app: &mut AppState, msg: Msg) {
    let serial = app.screens.dialogs.serial();
    let remote = app.daemon.is_remote();
    match msg {
        Msg::Show(source) => {
            let Some(form) = form_mut(app) else { return };
            form.source = source;
            form.invalid = None;
            form.submit = Submit::Idle;
            // GitHub is asked through this computer, so the list is only
            // read when the repositories will be cloned here too.
            if source == Source::Clone && form.repositories == Fetch::Idle && !remote {
                list(app, serial);
            }
        }
        Msg::Reload => list(app, serial),
        Msg::Listed(asked, listed) => {
            if asked != serial {
                return;
            }
            let Some(form) = form_mut(app) else { return };
            form.repositories = match listed {
                Ok(repositories) => Fetch::Ready(repositories),
                Err(reason) => Fetch::Failed(reason),
            };
        }
        Msg::Select(selected) => {
            let Some(form) = form_mut(app) else { return };
            form.selected = selected;
            if form.invalid == Some(Invalid::Repository) {
                form.invalid = None;
            }
        }
        Msg::PickedPath(path) => {
            let Some(form) = form_mut(app) else { return };
            form.path = TextEdit::new(&path);
            form.invalid = None;
        }
        Msg::PickedDestination(path) => {
            let Some(form) = form_mut(app) else { return };
            form.destination = TextEdit::new(&path);
            form.invalid = None;
        }
        Msg::Submit => submit(app, serial),
        Msg::Answered(asked, outcome) => answered(app, asked, outcome),
    }
}

fn list(app: &mut AppState, serial: Serial) {
    let Some(form) = form_mut(app) else { return };
    form.repositories = Fetch::Loading;
    crate::os::run(app, github::list_repositories, move |app, listed| {
        let listed = listed.map_err(|error| github_copy::problem(&error));
        update(app, Msg::Listed(serial, listed));
    });
}

/// The request the form describes, or the field that stops it.
fn request(form: &Form) -> Result<ArchcarRequest, Invalid> {
    let name = Some(form.name.text.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    match form.source {
        Source::Local => {
            let path = form.path.text.trim();
            if path.is_empty() {
                return Err(Invalid::Path);
            }
            Ok(ArchcarRequest::AddRepository {
                path: path.to_owned(),
                name,
                remote_name: None,
                default_branch: None,
                workspace_parent: None,
            })
        }
        Source::Clone => {
            let repository = form.selected_repository().ok_or(Invalid::Repository)?;
            let dest = form.clone_destination().ok_or(Invalid::Destination)?;
            Ok(ArchcarRequest::CloneRepository {
                url: repository.ssh_url.clone(),
                dest,
                name,
            })
        }
    }
}

fn submit(app: &mut AppState, serial: Serial) {
    let Some(form) = form_mut(app) else { return };
    if form.submit.is_busy() {
        return;
    }
    let request = match request(form) {
        Ok(request) => request,
        Err(invalid) => {
            form.invalid = Some(invalid);
            return;
        }
    };
    form.invalid = None;
    form.submit = Submit::Busy;
    app.daemon.clone().request(request, move |app, response| {
        let added = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::RepositoryAdded { name } => name)
        });
        update(app, Msg::Answered(serial, added));
    });
}

fn answered(app: &mut AppState, serial: Serial, outcome: Result<String, DaemonError>) {
    match outcome {
        Ok(_) => super::succeeded(app, serial, KEY, copy::ADDED),
        Err(error) if super::showing(app, serial, KEY) => {
            if let Some(form) = form_mut(app) {
                form.submit = Submit::Failed(error.to_string());
            }
        }
        Err(error) => super::failed_unseen(app, copy::WHAT, &error),
    }
}

/// Which folder the picker fills in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folder {
    Repository,
    Destination,
}

/// Show the operating system's folder picker and put the answer in the form.
pub fn browse(app: &mut AppState, tx: &mut Tx, folder: Folder) {
    let Some(form) = form(app) else { return };
    let typed = match folder {
        Folder::Repository => form.path.text.trim(),
        Folder::Destination => form.destination.text.trim(),
    };
    let start_in = (!typed.is_empty()).then(|| PathBuf::from(typed));
    let title = match folder {
        Folder::Repository => copy::PICK_REPOSITORY,
        Folder::Destination => copy::PICK_DESTINATION,
    };
    window::pick_folder(tx, title, start_in, move |app, choice| {
        let FolderChoice::Picked(path) = choice else {
            return;
        };
        let path = path.to_string_lossy().into_owned();
        update(
            app,
            match folder {
                Folder::Repository => Msg::PickedPath(path),
                Folder::Destination => Msg::PickedDestination(path),
            },
        );
    });
}

/// Why browsing is off, when it is: the folder is on another machine.
pub fn browse_blocked(app: &AppState) -> Option<String> {
    app.daemon
        .is_remote()
        .then(|| shared::path_on_machine(&app.daemon.label()))
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn a_clone_lands_in_the_chosen_folder_under_the_repository_name() {
        assert_eq!(join("/home/ada/code", "tokyo"), "/home/ada/code/tokyo");
        assert_eq!(join("/home/ada/code///", "tokyo"), "/home/ada/code/tokyo");
        assert_eq!(join("/", "tokyo"), "/tokyo");
    }
}
