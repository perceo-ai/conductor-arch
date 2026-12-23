//! Updating Archductor on the machine: which version runs there, whether it
//! updates by itself, and updating it now.
//!
//! An update ends with the daemon restarting, so the answer to "did it
//! work" comes later: [`poll`] re-reads the version on the app's clock until
//! it is the new one, or gives up after a minute.

mod adapter;
mod view;

#[cfg(test)]
pub(super) mod tests;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::self_update::UpdateStatus;
use rune::Tx;

use super::fetched::{Fetched, fetch};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::host_setup::daemon_update as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;
use crate::ui::AsyncAction;

pub use adapter::{ApplyOutcome, classify};
pub use view::view;

/// Seconds after an update before the first look: the daemon needs that
/// long to stop and start.
const FIRST_LOOK: f64 = 2.0;
/// Seconds between looks after that.
const LOOK_EVERY: f64 = 1.0;
/// Seconds after which a daemon that has not come back is reported.
const GIVE_UP: f64 = 60.0;

/// An update that is installed and waiting for the daemon to come back
/// running it.
#[derive(Debug, Clone, PartialEq)]
pub struct Restart {
    pub to_version: String,
    /// When the wait began and when to look next, on the app's clock.
    /// `None` until the first frame after the update, which is the first
    /// time the clock is known.
    schedule: Option<(f64, f64)>,
    /// A look is in flight; do not start another.
    looking: bool,
}

#[derive(Default)]
pub struct State {
    pub status: Fetched<UpdateStatus>,
    pub apply: AsyncAction,
    /// The last update was refused because agents are working.
    pub agents_busy: bool,
    pub restart: Option<Restart>,
    /// The automatic-update switch is waiting for its answer.
    pub auto_busy: bool,
}

fn own(app: &mut AppState) -> &mut State {
    &mut app.screens.host_setup.daemon_update
}

fn decode(response: ArchcarResponse) -> Result<UpdateStatus, DaemonError> {
    expect_response!(response, ArchcarResponse::UpdateStatus { status } => status)
}

/// Read the version that is running and the latest one there is.
pub fn load(app: &mut AppState) {
    fetch(
        app,
        |app| &mut own(app).status,
        ArchcarRequest::GetUpdateStatus,
        decode,
    );
}

/// Turn automatic updates on or off: the opposite of what the machine last
/// reported.
pub fn toggle_auto(app: &mut AppState) {
    let state = own(app);
    let Some(enabled) = state.status.value().map(|status| !status.auto_update) else {
        return;
    };
    if state.auto_busy {
        return;
    }
    state.auto_busy = true;
    app.daemon
        .request(ArchcarRequest::SetAutoUpdate { enabled }, |app, outcome| {
            own(app).auto_busy = false;
            match outcome.and_then(decode) {
                Ok(status) => own(app).status.set(status),
                Err(DaemonError::Superseded) => {}
                Err(error) => overlay::toast(
                    app,
                    Toast::error(copy::AUTO_FAILED).detail(&error.to_string()),
                ),
            }
        });
}

/// Update now. Refused while agents are working; the card then offers
/// [`ask_force`].
pub fn apply(app: &mut AppState) {
    send(app, false);
}

/// Ask before updating over working agents: it stops them.
pub fn ask_force(app: &mut AppState) {
    overlay::ask(
        app,
        Prompt::confirm(
            copy::FORCE_ASK,
            copy::FORCE_ASK_DETAIL,
            copy::UPDATE_ANYWAY,
            |app| send(app, true),
        )
        .destructive()
        .opener("update-anyway"),
    );
}

fn send(app: &mut AppState, force: bool) {
    let state = own(app);
    if state.apply.is_busy() {
        return;
    }
    state.apply = AsyncAction::Busy;
    state.agents_busy = false;
    let request = ArchcarRequest::ApplyUpdate {
        version: None,
        force,
    };
    app.daemon.request(request, |app, outcome| {
        let state = own(app);
        match classify(outcome) {
            // Still busy: the update is not done until the daemon is back.
            ApplyOutcome::Applied(update) => {
                state.restart = Some(Restart {
                    to_version: update.to_version,
                    schedule: None,
                    looking: false,
                });
            }
            ApplyOutcome::AgentsBusy => {
                state.apply = AsyncAction::Idle;
                state.agents_busy = true;
            }
            ApplyOutcome::Dropped => state.apply = AsyncAction::Idle,
            ApplyOutcome::Failed(reason) => state.apply = AsyncAction::Failed(reason),
        }
    });
}

/// The frame hook: while an update waits for the daemon to come back, look
/// at its version on schedule. Returns whether the card changed.
pub fn poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let Some(restart) = own(app).restart.as_mut() else {
        return false;
    };
    let Some((began, next)) = restart.schedule else {
        restart.schedule = Some((clock, clock + FIRST_LOOK));
        tx.wake_at(clock + FIRST_LOOK);
        return false;
    };
    if clock - began >= GIVE_UP {
        let version = restart.to_version.clone();
        let state = own(app);
        state.restart = None;
        state.apply = AsyncAction::Failed(copy::restart_timed_out(&version));
        return true;
    }
    if clock < next || restart.looking {
        return false;
    }
    restart.schedule = Some((began, clock + LOOK_EVERY));
    restart.looking = true;
    tx.wake_at(clock + LOOK_EVERY);
    look(app);
    false
}

/// One look at the running version. A failure is expected while the daemon
/// is down, and says nothing.
fn look(app: &mut AppState) {
    app.daemon
        .request(ArchcarRequest::GetUpdateStatus, |app, outcome| {
            let state = own(app);
            let Some(restart) = state.restart.as_mut() else {
                return;
            };
            restart.looking = false;
            let Ok(status) = outcome.and_then(decode) else {
                return;
            };
            if status.current_version == restart.to_version {
                state.apply = AsyncAction::Done(copy::updated(&status.current_version));
                state.restart = None;
            }
            state.status.set(status);
        });
}
