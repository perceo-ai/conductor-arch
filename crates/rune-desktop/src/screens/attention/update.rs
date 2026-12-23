//! Every change to the attention screen's state, and when it reads.
//!
//! The page reads when it opens, when the person asks, a short while after
//! the daemon announces something that can change the queue, and on a slow
//! poll. While it is closed it reads nothing: opening always re-reads, so
//! there is nothing to keep warm.

use std::time::{SystemTime, UNIX_EPOCH};

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use rune::Tx;

use super::model::{Queue, Target, pace};
use crate::daemon::DaemonError;
use crate::domain::{ChatId, WorkspaceId};
use crate::expect_response;
use crate::state::{AppState, Route};
use crate::update::{self as shell, save_prefs};

#[derive(Debug, Clone)]
pub enum Msg {
    /// The page was opened.
    Enter,
    /// Read now: the person asked, or a wait ended.
    Refresh,
    /// Something happened that can change the queue.
    Invalidate,
    /// A read came back.
    Loaded(Result<Queue, DaemonError>),
    /// Open what the row at this place in the queue points at.
    Open(usize),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Enter => {
            let state = &mut app.screens.attention;
            state.now = wall_clock();
            state.clock.set(pace::CLOCK);
            state.poll.set(pace::POLL);
            update(app, Msg::Refresh);
        }
        Msg::Refresh => {
            // This read answers whatever the window was waiting to ask.
            app.screens.attention.debounce.clear();
            read(app);
        }
        Msg::Invalidate => {
            if is_showing(app) {
                app.screens.attention.debounce.set_once(pace::DEBOUNCE);
            }
        }
        Msg::Loaded(outcome) => loaded(app, outcome),
        Msg::Open(index) => open(app, index),
    }
}

/// A handler that sends `msg`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    move |app| update(app, msg.clone())
}

fn is_showing(app: &AppState) -> bool {
    matches!(app.nav.current(), Route::Attention)
}

/// Seconds since 1970 on this computer's clock.
fn wall_clock() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0)
}

/// Ask for the queue, unless a read is already out: then this ask is
/// remembered and earns one follow-up.
fn read(app: &mut AppState) {
    if !app.screens.attention.queue.begin() {
        return;
    }
    app.daemon
        .request(ArchcarRequest::ListAttention {}, |app, response| {
            let queue = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::Attention { queue } => queue)
            });
            update(app, Msg::Loaded(queue.map(Queue::decode)));
        });
}

fn loaded(app: &mut AppState, outcome: Result<Queue, DaemonError>) {
    let showing = is_showing(app);
    let state = &mut app.screens.attention;
    let owed = state.queue.finish(outcome);
    state.now = wall_clock();
    if !showing {
        // Nobody is looking. Opening the page reads again, so the follow-up
        // would be a sweep for no one.
        return;
    }
    state.poll.set(pace::POLL);
    if owed {
        state.debounce.set_once(pace::DEBOUNCE);
    }
}

fn open(app: &mut AppState, index: usize) {
    let target = app
        .screens
        .attention
        .queue
        .value()
        .and_then(|queue| queue.items.get(index))
        .map(|item| Target::of(item, &app.inventory));
    let Some(Target::Workspace { id, name, chat }) = target else {
        return;
    };
    if let Some(chat) = chat {
        show_chat(app, id, chat);
    }
    shell::update(app, shell::Msg::Navigate(Route::Workspace { name }));
}

/// Make `chat` the one `workspace` shows when it opens. The workspace's
/// chats are read only once it is on screen, so `workspace::Msg::SelectChat`
/// would not know this chat yet and would ignore it. Remembering it as the
/// workspace's last chat is what the workspace screen restores from, and it
/// checks the chat still exists when it does.
fn show_chat(app: &mut AppState, workspace: WorkspaceId, chat: ChatId) {
    let daemon = app.daemon.identity();
    app.prefs.view_mut(&daemon).last_chats.insert(workspace, chat);
    save_prefs(app);
}

/// The frame hook: runs the page's three waits. Returns whether anything a
/// person can see changed.
pub fn poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let showing = is_showing(app);
    let state = &mut app.screens.attention;
    if !showing {
        state.debounce.clear();
        state.poll.clear();
        state.clock.clear();
        return false;
    }
    let ticked = state.clock.poll(clock, tx);
    if ticked {
        state.now = wall_clock();
        state.clock.restart(pace::CLOCK, clock, tx);
    }
    // Both are stepped every frame: `||` would leave the second undated.
    let burst_over = state.debounce.poll(clock, tx);
    let poll_due = state.poll.poll(clock, tx);
    if burst_over || poll_due {
        state.poll.restart(pace::POLL, clock, tx);
        update(app, Msg::Refresh);
    }
    ticked || burst_over || poll_due
}

/// Each of these can change what needs a person. An inventory change is
/// here because without it a merged pull request stays listed as waiting
/// for review.
pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    if matches!(
        event,
        ArchcarEvent::TurnCompleted { .. }
            | ArchcarEvent::SessionError { .. }
            | ArchcarEvent::SessionExited { .. }
            | ArchcarEvent::ProviderInteractionRequested { .. }
            | ArchcarEvent::ProviderInteractionResolved { .. }
            | ArchcarEvent::BackgroundTaskUpdated { .. }
            | ArchcarEvent::ChatQueueUpdated { .. }
            | ArchcarEvent::InventoryChanged { .. }
    ) {
        update(app, Msg::Invalidate);
    }
}

/// Announcements were missed. An open page reads again; a closed one will
/// when it opens.
pub fn on_resync(app: &mut AppState) {
    if is_showing(app) {
        update(app, Msg::Refresh);
    }
}
