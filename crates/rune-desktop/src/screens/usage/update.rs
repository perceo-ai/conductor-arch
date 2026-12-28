//! Every change to the usage page's state.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::usage_summary::UsageSummary;

use super::state::{Period, TABLES};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::screens::host_setup;
use crate::state::AppState;

#[derive(Debug, Clone)]
pub enum Msg {
    /// The page was opened, or what it shows may be behind.
    Enter,
    /// Read everything again, and have the machine ask each agent's service
    /// for its limits.
    Refresh,
    Show(Period),
    /// One table of read `number` came back.
    Arrived {
        number: u64,
        outcome: Box<Result<UsageSummary, DaemonError>>,
    },
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Enter => {
            host_setup::load_limits(app);
            read(app);
        }
        Msg::Refresh => {
            host_setup::refresh_limits(app);
            read(app);
        }
        Msg::Show(period) => {
            if app.screens.usage.period != period {
                app.screens.usage.period = period;
                read(app);
            }
        }
        Msg::Arrived { number, outcome } => arrived(app, number, *outcome),
    }
}

fn read(app: &mut AppState) {
    let state = &mut app.screens.usage;
    state.number += 1;
    state.reading = true;
    state.arrived.clear();
    let (number, days) = (state.number, state.period.days());
    for by in TABLES {
        let request = ArchcarRequest::GetUsageSummary { days, by };
        app.daemon.request(request, move |app, response| {
            let outcome = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::UsageSummary { summary } => summary)
            });
            let outcome = Box::new(outcome);
            update(app, Msg::Arrived { number, outcome });
        });
    }
}

fn arrived(app: &mut AppState, number: u64, outcome: Result<UsageSummary, DaemonError>) {
    let state = &mut app.screens.usage;
    if number != state.number || !state.reading {
        return;
    }
    match outcome {
        // About a machine the app has left; this state belongs to another.
        Err(DaemonError::Superseded) => {}
        Err(error) => {
            state.error = Some(error);
            state.reading = false;
        }
        Ok(summary) => {
            state.arrived.push(summary);
            if state.arrived.len() == TABLES.len() {
                state.shown = std::mem::take(&mut state.arrived);
                state.error = None;
                state.reading = false;
            }
        }
    }
}

/// A handler that sends `msg`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    move |app| update(app, msg.clone())
}
