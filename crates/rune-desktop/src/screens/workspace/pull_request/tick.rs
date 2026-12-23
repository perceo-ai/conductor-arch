//! The timer: what has no event is read on a schedule.
//!
//! A check or a run script finishing, and anything that happens on GitHub,
//! are not announced. So the checks summary is read again every ten seconds
//! while something runs and every minute otherwise, and the pull request is
//! read from GitHub every minute. Only for the workspace on screen.

use rune::Tx;

use super::seams;
use super::update::{read_summary, sync_with_github};
use crate::domain::pull_request::{SYNC_EVERY, summary_due, worth_syncing};
use crate::state::AppState;

/// The wake-up this timer owns, so asking again moves it instead of adding
/// another.
const WAKE: rune::WakeKey = rune::WakeKey::new(0x5750_3137);

/// The start of a frame. Does what is due and asks to be woken for what is
/// next. Draws nothing itself: answers arrive as state changes of their own.
pub fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let focused = app.os.window_focused;
    let state = &mut app.screens.workspace.pull_request;
    let regained_focus = focused && !state.window_focused;
    state.clock = now;
    state.window_focused = focused;

    let Some(workspace) = seams::shown_workspace(app).map(str::to_owned) else {
        return false;
    };
    let Some(facts) = app.inventory.workspace(&workspace) else {
        return false;
    };
    let worth_syncing = worth_syncing(facts);
    let pull_request = facts.pull_request.map(|pull_request| pull_request.number);
    let Some(entry) = app.screens.workspace.pull_request.entry(&workspace) else {
        return false;
    };
    let (summary_read, github_sync) = (entry.summary_read, entry.github_sync);
    let synced_for_this = entry.synced_for == Some(pull_request);
    let busy = entry.summary.is_some_and(|summary| summary.busy);

    let mut next: Option<f64> = None;
    let mut wake = |due: f64| next = Some(next.map_or(due, |sooner: f64| sooner.min(due)));

    if regained_focus {
        // Whatever finished while the window was away was not announced.
        read_summary(app, &workspace);
    } else if !summary_read.in_flight {
        match summary_due(summary_read.answered_at.unwrap_or(now), busy, focused) {
            Some(due) if due <= now => read_summary(app, &workspace),
            Some(due) => wake(due),
            None => {}
        }
    }

    if worth_syncing && !github_sync.in_flight {
        // A pull request that just appeared, or a branch that just gained
        // work, is asked about at once; after that, on the timer.
        let due = match github_sync.answered_at {
            Some(answered_at) if synced_for_this => answered_at + SYNC_EVERY,
            _ => now,
        };
        if due <= now {
            sync_with_github(app, &workspace);
        } else {
            wake(due);
        }
    }

    if let Some(due) = next {
        tx.wake_at_key(WAKE, due);
    }
    false
}
