//! Every change to the achievements screen's state.
//!
//! Achievements are a toy, and stay one: nothing is pushed and nothing
//! refreshes in the background. One read when a person opens the page,
//! kept for a minute; "Rescan" reads again.

use archductor_core::achievements::AchievementsSummary;
use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::Tx;

use super::model::{FRESH_FOR, Tab};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;

#[derive(Debug, Clone)]
pub enum Msg {
    /// The page was opened.
    Enter,
    /// Read again, whatever is cached.
    Rescan,
    /// A read came back.
    Loaded(Box<Result<AchievementsSummary, DaemonError>>),
    Show(Tab),
    ToggleLocked,
    /// Open or close one achievement's "What counts", by id.
    ToggleExplained(String),
}

pub fn update(app: &mut AppState, msg: Msg) {
    let state = &mut app.screens.achievements;
    match msg {
        Msg::Enter => {
            let fresh = state.summary.value().is_some() && state.fresh.is_set();
            if !fresh {
                update(app, Msg::Rescan);
            }
        }
        Msg::Rescan => {
            if state.summary.begin() {
                app.daemon
                    .request(ArchcarRequest::GetAchievements, |app, response| {
                        let summary = response.and_then(|response| {
                            expect_response!(response, ArchcarResponse::Achievements { summary } => summary)
                        });
                        update(app, Msg::Loaded(Box::new(summary)));
                    });
            }
        }
        Msg::Loaded(outcome) => {
            let read = outcome.is_ok();
            // A rescan asked for mid-read wanted what this read just
            // brought, so the follow-up it would earn is not sent.
            let _ = state.summary.finish(*outcome);
            if read {
                state.fresh.set(FRESH_FOR);
            }
        }
        Msg::Show(tab) => state.tab = tab,
        Msg::ToggleLocked => state.hide_locked = !state.hide_locked,
        Msg::ToggleExplained(id) => {
            if !state.explained.remove(&id) {
                state.explained.insert(id);
            }
        }
    }
}

/// A handler that sends `msg`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    move |app| update(app, msg.clone())
}

/// The frame hook: lets the summary go stale. Nothing a person sees changes
/// when it does; the next time the page opens, it reads.
pub fn poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let _ = app.screens.achievements.fresh.poll(clock, tx);
    false
}
