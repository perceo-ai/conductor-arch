//! The Advanced section: check for a newer version, and finish work that
//! was interrupted.
//!
//! SEAM: the app's own updater is WP-29's. What is here asks the daemon
//! for the latest published version, which is the same release the app
//! ships in, and says whether this build is behind it. Downloading and
//! installing ("Restart to update") arrive with WP-29, which replaces
//! `check_for_updates`.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{El, col};

use super::row::group;
use super::search::Entry;
use super::{Msg as Settings, Section, send};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::settings as page;
use crate::strings::settings::advanced as copy;
use crate::theme::space;
use crate::ui::{AsyncAction, AsyncRow, PageHeader, Ui};

pub const UPDATE_ROW: &str = "app-updates";
pub const RECOVERY_ROW: &str = "recovery";

/// This build's version.
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
pub struct State {
    pub update: AsyncAction,
    pub recovery: AsyncAction,
}

#[derive(Debug, Clone, Copy)]
pub enum Msg {
    CheckForUpdates,
    Recover,
}

/// The rows search can find.
pub fn entries() -> Vec<Entry> {
    vec![
        Entry::row(Section::Advanced, UPDATE_ROW, copy::APP_UPDATES, copy::CHECK),
        Entry::row(Section::Advanced, RECOVERY_ROW, copy::RECOVERY, copy::RECOVERY_DETAIL),
    ]
}

fn failed(what: &str, error: &DaemonError) -> AsyncAction {
    AsyncAction::Failed(page::because(what, &error.to_string()))
}

fn check_for_updates(app: &mut AppState) {
    app.screens.settings.advanced.update = AsyncAction::Busy;
    app.daemon
        .clone()
        .request(ArchcarRequest::GetUpdateStatus, |app, response| {
            let status = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::UpdateStatus { status } => status)
            });
            app.screens.settings.advanced.update = match status {
                Ok(status) => match status.latest_version {
                    Some(latest) if latest.trim_start_matches('v') != VERSION => {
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
        Msg::CheckForUpdates => check_for_updates(app),
        Msg::Recover => recover(app),
    }
}

pub fn view(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.settings.advanced;
    let updates = AsyncRow::new(UPDATE_ROW, copy::APP_UPDATES, copy::CHECK, copy::CHECKING)
        .detail(&copy::version(VERSION))
        .build(ui, &state.update, send(Settings::Advanced(Msg::CheckForUpdates)));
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
        .child(group(ui, copy::REPAIR, vec![padded(recovery, RECOVERY_ROW)]))
}
