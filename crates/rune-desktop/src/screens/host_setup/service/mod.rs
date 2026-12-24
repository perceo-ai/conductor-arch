//! The background service: whether the machine keeps Archductor running by
//! itself, installing and removing that, and checking that the service can
//! use the tools agents need.
//!
//! Electron's card kept a busy flag and a feedback string per action by
//! hand. Here each action is one [`AsyncAction`] drawn by `ui::AsyncRow`.

mod view;

#[cfg(test)]
pub(super) mod tests;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::service::{
    InstallService, ServiceDoctorReport, ServiceDoctorRow, ServiceStatus,
};
use rune::TextEdit;

use super::fetched::{Fetched, fetch};
use super::listen::ListenChoice;
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::host_setup::service as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::AsyncAction;

pub use view::view;

/// What keeps the service running. The daemon names it with an id
/// (`launchd`); that id is decoded here and never shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Launchd,
    Systemd,
    ScheduledTask,
    /// The machine has nothing that can run a service.
    Unsupported,
    /// An id this build does not know: a newer daemon.
    Unknown,
}

impl Manager {
    #[must_use]
    pub fn decode(id: &str) -> Self {
        match id {
            "launchd" => Self::Launchd,
            "systemd" => Self::Systemd,
            "scheduled-task" => Self::ScheduledTask,
            "unsupported" => Self::Unsupported,
            _ => Self::Unknown,
        }
    }

    /// Whether a service can be installed at all.
    #[must_use]
    pub const fn can_install(self) -> bool {
        !matches!(self, Self::Unsupported)
    }
}

/// Where one tool stands, from the service's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Found,
    /// On the machine, but not where the service looks. Installing the
    /// service again fixes it.
    OutsideService,
    Missing,
}

impl ToolState {
    #[must_use]
    pub fn of(row: &ServiceDoctorRow) -> Self {
        if row.found() {
            Self::Found
        } else if row.found_on_host_only() {
            Self::OutsideService
        } else {
            Self::Missing
        }
    }
}

#[derive(Default)]
pub struct State {
    pub status: Fetched<ServiceStatus>,
    /// The last tool check, until the service changes under it.
    pub tools: Option<ServiceDoctorReport>,
    /// What the person typed for the address other devices connect to.
    pub listen: TextEdit,
    pub install: AsyncAction,
    pub remove: AsyncAction,
    pub check: AsyncAction,
}

fn own(app: &mut AppState) -> &mut State {
    &mut app.screens.host_setup.service
}

fn decode(response: ArchcarResponse) -> Result<ServiceStatus, DaemonError> {
    expect_response!(response, ArchcarResponse::ServiceStatus { status } => status)
}

/// Read the service's status.
pub fn load(app: &mut AppState) {
    fetch(
        app,
        |app| &mut own(app).status,
        ArchcarRequest::GetServiceStatus,
        decode,
    );
}

/// How an action that answers with the new status ended.
fn settle(
    app: &mut AppState,
    slot: fn(&mut State) -> &mut AsyncAction,
    outcome: Result<ArchcarResponse, DaemonError>,
    done: fn(&ServiceStatus) -> &'static str,
) {
    let state = own(app);
    let next = match outcome.and_then(decode) {
        Ok(status) => {
            let message = done(&status).to_owned();
            state.status.set(status);
            // The check described the service that was just replaced.
            state.tools = None;
            state.check = AsyncAction::Idle;
            AsyncAction::Done(message)
        }
        Err(DaemonError::Superseded) => AsyncAction::Idle,
        Err(error) => AsyncAction::Failed(error.to_string()),
    };
    *slot(state) = next;
}

/// Install the service, or install it again, with the typed address. Text
/// that is not an address sends nothing; the field says what to enter.
pub fn install(app: &mut AppState) {
    let state = own(app);
    if state.install.is_busy() {
        return;
    }
    let Ok(choice) = ListenChoice::parse(&state.listen.text) else {
        return;
    };
    state.install = AsyncAction::Busy;
    state.remove = AsyncAction::Idle;
    let input = InstallService {
        listen: choice.request_value(),
        // The machine finds its own binary: a path from this computer would
        // be wrong on any other.
        archcar_path: None,
        // The field is the whole choice here, and blank says "no listener".
        // Without this the daemon would keep the address already installed.
        no_listen: choice == ListenChoice::Off,
    };
    app.daemon
        .request(ArchcarRequest::InstallService { input }, |app, outcome| {
            settle(
                app,
                |state| &mut state.install,
                outcome,
                |status| {
                    if status.running {
                        copy::INSTALLED
                    } else {
                        copy::INSTALLED_STOPPED
                    }
                },
            );
        });
}

/// Ask before removing: other devices lose their connection.
pub fn ask_remove(app: &mut AppState) {
    overlay::ask(
        app,
        Prompt::confirm(copy::REMOVE_ASK, copy::REMOVE_ASK_DETAIL, copy::REMOVE, remove)
            .destructive()
            .opener("service-remove-button"),
    );
}

fn remove(app: &mut AppState) {
    let state = own(app);
    if state.remove.is_busy() {
        return;
    }
    state.remove = AsyncAction::Busy;
    state.install = AsyncAction::Idle;
    app.daemon
        .request(ArchcarRequest::UninstallService, |app, outcome| {
            settle(app, |state| &mut state.remove, outcome, |_| copy::REMOVED);
        });
}

/// Ask the service which of the tools agents need it can use.
pub fn check(app: &mut AppState) {
    let state = own(app);
    if state.check.is_busy() {
        return;
    }
    state.check = AsyncAction::Busy;
    app.daemon
        .request(ArchcarRequest::ServiceDoctor, |app, outcome| {
            let report = outcome.and_then(|response| {
                expect_response!(
                    response,
                    ArchcarResponse::ServiceDoctorReport { report } => report
                )
            });
            let state = own(app);
            state.check = match report {
                Ok(report) => {
                    let message = if report.ok {
                        copy::TOOLS_OK
                    } else {
                        copy::TOOLS_NOT_OK
                    };
                    state.status.set(report.status.clone());
                    state.tools = Some(report);
                    AsyncAction::Done(message.to_owned())
                }
                Err(DaemonError::Superseded) => AsyncAction::Idle,
                Err(error) => AsyncAction::Failed(error.to_string()),
            };
        });
}
