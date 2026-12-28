//! The Advanced section: the app's updates, disk space, and finishing work
//! that was interrupted.
//!
//! The update row shows where `app.os.updater` stands and is the way to an
//! update the person closed the prompt for. A copy of the app that does
//! not update itself (a build from source) can still ask Archductor's
//! background service which version is the latest, and says whether it is
//! behind.

pub mod disk;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{El, col};

use super::row::group;
use super::search::Entry;
use super::{Msg as Settings, Section, send};
use crate::daemon::DaemonError;
use crate::domain::updates::{Delivery, Status};
use crate::expect_response;
use crate::os::updater::{identity, prompt};
use crate::state::AppState;
use crate::strings::settings as page;
use crate::strings::settings::advanced as copy;
use crate::strings::updates;
use crate::theme::space;
use crate::ui::{AsyncAction, AsyncRow, PageHeader, Ui};

pub const UPDATE_ROW: &str = "app-updates";
pub const RECOVERY_ROW: &str = "recovery";

#[derive(Default)]
pub struct State {
    /// What the background service said about the latest version, for a
    /// copy of the app that does not update itself.
    pub update: AsyncAction,
    pub recovery: AsyncAction,
    pub disk: disk::State,
}

#[derive(Debug, Clone, Copy)]
pub enum Msg {
    CheckForUpdates,
    /// Install the update that is ready, or open its download.
    InstallUpdate,
    Recover,
    ReadDisk,
    FreeUpDisk,
}

/// The rows search can find.
pub fn entries() -> Vec<Entry> {
    vec![
        Entry::row(Section::Advanced, UPDATE_ROW, copy::APP_UPDATES, copy::CHECK),
        Entry::row(Section::Advanced, disk::ROW, copy::DISK, copy::DISK_FREE_UP),
        Entry::row(Section::Advanced, RECOVERY_ROW, copy::RECOVERY, copy::RECOVERY_DETAIL),
    ]
}

fn failed(what: &str, error: &DaemonError) -> AsyncAction {
    AsyncAction::Failed(page::because(what, &error.to_string()))
}

/// Ask the background service which version is the latest. Only for a
/// copy of the app that has no updater of its own.
fn ask_the_service(app: &mut AppState) {
    let version = identity::current_version();
    app.screens.settings.advanced.update = AsyncAction::Busy;
    app.daemon
        .clone()
        .request(ArchcarRequest::GetUpdateStatus, move |app, response| {
            let status = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::UpdateStatus { status } => status)
            });
            app.screens.settings.advanced.update = match status {
                Ok(status) => match status.latest_version {
                    Some(latest) if latest.trim_start_matches('v') != version => {
                        AsyncAction::Done(copy::available(&latest))
                    }
                    Some(_) => AsyncAction::Done(copy::UP_TO_DATE.to_owned()),
                    None => AsyncAction::Failed(copy::NEVER_CHECKED.to_owned()),
                },
                Err(DaemonError::Superseded) => AsyncAction::Idle,
                Err(error) => failed(copy::CHECK_FAILED, &error),
            };
        });
}

fn recover(app: &mut AppState) {
    app.screens.settings.advanced.recovery = AsyncAction::Busy;
    app.daemon
        .clone()
        .request(ArchcarRequest::RecoverWorkspaceLifecycleJobs, |app, response| {
            let outcome = response.and_then(|response| {
                expect_response!(
                    response,
                    ArchcarResponse::WorkspaceLifecycleRecovery { recovered, reconciled_processes }
                        => (recovered, reconciled_processes)
                )
            });
            app.screens.settings.advanced.recovery = match outcome {
                Ok((0, 0)) => AsyncAction::Done(copy::NOTHING_TO_RECOVER.to_owned()),
                Ok((jobs, processes)) => AsyncAction::Done(copy::recovered(jobs, processes)),
                Err(DaemonError::Superseded) => AsyncAction::Idle,
                Err(error) => failed(copy::RECOVERY_FAILED, &error),
            };
        });
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::CheckForUpdates if app.os.updater.is_on() => {
            prompt::update(app, prompt::Msg::Check);
        }
        Msg::CheckForUpdates => ask_the_service(app),
        Msg::InstallUpdate => prompt::update(app, prompt::Msg::Install),
        Msg::Recover => recover(app),
        Msg::ReadDisk => disk::load(app),
        Msg::FreeUpDisk => disk::ask_first(app),
    }
}

/// The update row as the updater has it: what the button says and does,
/// what it says while busy, and the status line.
struct UpdateRow {
    button: &'static str,
    busy: String,
    press: Msg,
    status: AsyncAction,
}

impl UpdateRow {
    fn of(status: &Status, asked: &AsyncAction) -> Self {
        let check = |status| Self {
            button: copy::CHECK,
            busy: updates::CHECKING.to_owned(),
            press: Msg::CheckForUpdates,
            status,
        };
        let busy = |label: String| Self {
            busy: label,
            ..check(AsyncAction::Busy)
        };
        match status {
            // No updater: the row shows what the background service said.
            Status::Off(_) => check(asked.clone()),
            Status::Idle => check(AsyncAction::Idle),
            Status::Checking => busy(updates::CHECKING.to_owned()),
            Status::UpToDate => check(AsyncAction::Done(updates::UP_TO_DATE.to_owned())),
            Status::Downloading { version, progress } => {
                busy(updates::downloading(version.as_str(), *progress))
            }
            Status::Installing(_) => busy(updates::RESTARTING.to_owned()),
            Status::Ready(ready) => {
                let version = ready.version.as_str();
                let (button, line) = match ready.delivery {
                    Delivery::Restart => (updates::RESTART, updates::ready_status(version)),
                    Delivery::Download => (updates::DOWNLOAD, updates::available_status(version)),
                };
                Self {
                    button,
                    press: Msg::InstallUpdate,
                    ..check(AsyncAction::Done(line))
                }
            }
            Status::Failed(failure) => check(AsyncAction::Failed(updates::failure_status(
                failure.kind,
                &failure.detail,
            ))),
        }
    }
}

/// The line under "App updates": the version, and why this copy does not
/// update itself when it does not.
fn update_detail(status: &Status) -> String {
    let version = identity::current_version();
    match status {
        Status::Off(why) => copy::version_and_why(version, updates::off(*why)),
        _ => copy::version(version),
    }
}

pub fn view(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.settings.advanced;
    let status = app.os.updater.status();
    let update = UpdateRow::of(status, &state.update);
    let updates = AsyncRow::new(UPDATE_ROW, copy::APP_UPDATES, update.button, &update.busy)
        .detail(&update_detail(status))
        .build(ui, &update.status, send(Settings::Advanced(update.press)));
    let recovery = AsyncRow::new(RECOVERY_ROW, copy::RECOVERY, copy::RECOVER, copy::RECOVERING)
        .detail(copy::RECOVERY_DETAIL)
        .build(ui, &state.recovery, send(Settings::Advanced(Msg::Recover)));
    let padded = |row: El, id: &str| {
        col()
            .w_full()
            .padding(space::LG)
            .child(row)
            .key(super::row::key(id))
    };
    col()
        .w_full()
        .gap(space::XL)
        .child(
            PageHeader::new(page::ADVANCED)
                .detail(page::ADVANCED_DETAIL)
                .build(ui),
        )
        .child(group(ui, copy::UPDATES, vec![padded(updates, UPDATE_ROW)]))
        .child(group(ui, copy::STORAGE, vec![padded(disk::view(app, ui), disk::ROW)]))
        .child(group(ui, copy::REPAIR, vec![padded(recovery, RECOVERY_ROW)]))
}
