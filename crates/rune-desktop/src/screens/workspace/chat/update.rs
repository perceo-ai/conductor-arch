//! What a person or a view asks of a chat. With `events` (what the daemon
//! announces) and `frame` (scrolling and timed work) these are the only
//! writers of chat state.

use super::keys;
use super::pull::{Limit, Pulled};
use super::scroll::Anchor;
use super::state::{Load, Phase, State};
use crate::daemon::DaemonError;
use crate::domain::chat::tunables::WINDOW_STEP;
use crate::domain::chat::{rail, timeline};
use crate::state::AppState;

/// A step along the reader's own messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkStep {
    Previous,
    Next,
    First,
    Last,
}

/// Something that happened to a chat.
#[derive(Debug, Clone)]
pub enum Msg {
    /// A chat is coming on screen: read it and put the reader back.
    Show { thread_id: i64 },
    /// One read of a chat came back.
    Pulled {
        thread_id: i64,
        result: Box<Result<Pulled, DaemonError>>,
    },
    /// Ask for older rows. `anchor` is the row at the top of the view.
    ShowEarlier {
        thread_id: i64,
        anchor: Option<Anchor>,
    },
    /// Read a chat that failed to load again.
    Retry { thread_id: i64 },
    /// Bring the reader's `mark`th message to the top.
    JumpToMark { thread_id: i64, mark: usize },
    /// Go to the newest message and follow what comes after it.
    ToEnd { thread_id: i64 },
    /// Move along the reader's messages from the one being read.
    StepMark { thread_id: i64, step: MarkStep },
    /// Bring a card to the top and open it.
    ShowCard { thread_id: i64, row: String },
    /// The reader sent `text`: show it before the daemon shows it back.
    Sent { thread_id: i64, text: String },
    /// The composer learned where the chat's agent session stands.
    Phase { thread_id: i64, phase: Phase },
    /// The daemon answered a change to the usage limit that stops the chat.
    Limit { thread_id: i64, limit: Option<Box<Limit>> },
    /// Something the composer asked for changed the chat: read it again.
    Refresh { thread_id: i64 },
}

pub(super) const fn chats(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.chat
}

/// Apply `msg`.
pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show { thread_id } => show(app, thread_id),
        Msg::Pulled { thread_id, result } => pulled(app, thread_id, *result),
        Msg::ShowEarlier { thread_id, anchor } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.limit += WINDOW_STEP;
                chat.scroll.hold(anchor);
                chat.sync.flush();
            }
        }
        Msg::Retry { thread_id } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.load = Load::Pending;
                chat.sync.flush();
            }
        }
        Msg::ToEnd { thread_id } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.scroll.return_to_end();
            }
        }
        Msg::JumpToMark { thread_id, mark } => jump_to_mark(app, thread_id, mark),
        Msg::StepMark { thread_id, step } => {
            let Some(chat) = chats(app).chats.get(&thread_id) else {
                return;
            };
            let last = chat.marks.len().saturating_sub(1);
            // From the message last jumped to, if the reader has not
            // scrolled since: the view may have stopped short of it.
            let jumped = chat.scroll.jumped().and_then(|row| {
                chat.marks.iter().position(|mark| keys::row(&mark.row_id) == row)
            });
            let current = jumped
                .or_else(|| rail::active_mark(&chat.marks, chat.top_row))
                .unwrap_or_default();
            let mark = match step {
                MarkStep::Previous => current.saturating_sub(1),
                MarkStep::Next => (current + 1).min(last),
                MarkStep::First => 0,
                MarkStep::Last => last,
            };
            jump_to_mark(app, thread_id, mark);
        }
        Msg::ShowCard { thread_id, row } => {
            let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
                return;
            };
            let Some(top) = timeline::top_level(&chat.rows, &row).map(|top| top.id.clone()) else {
                return;
            };
            chat.scroll.jump_to(keys::row(&top));
            for row in [top, row] {
                super::cards::update(app, super::cards::Msg::SetOpen { thread_id, row, open: true });
            }
        }
        Msg::Sent { thread_id, text } => {
            chats(app).show(thread_id).add_pending(&text);
        }
        Msg::Phase { thread_id, phase } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.phase = phase;
            }
        }
        Msg::Limit { thread_id, limit } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.usage_limit = limit.map(|limit| *limit);
                chat.sync.flush();
            }
        }
        Msg::Refresh { thread_id } => {
            if let Some(chat) = chats(app).chats.get_mut(&thread_id) {
                chat.sync.flush();
            }
        }
    }
}

/// Which chats are on screen this frame, by id. Whoever lays the screen out
/// says so once a frame; a chat that was not on screen the frame before is
/// read and has its reader put back where they were. One of `covered`, that
/// something stands in front of, stays read, but its viewport is gone: once
/// it is seen again its reader is put back too.
pub fn showing(app: &mut AppState, on_screen: &[i64], covered: &[i64]) {
    let state = chats(app);
    if state.covered != covered {
        for thread_id in std::mem::replace(&mut state.covered, covered.to_vec()) {
            if !covered.contains(&thread_id)
                && let Some(chat) = state.chats.get_mut(&thread_id)
            {
                chat.scroll.shown();
            }
        }
    }
    if state.on_screen == on_screen {
        return;
    }
    let before = std::mem::replace(&mut chats(app).on_screen, on_screen.to_vec());
    for thread_id in on_screen {
        if !before.contains(thread_id) {
            show(app, *thread_id);
        }
    }
}

/// A chat is coming on screen: put the reader back and read it now.
fn show(app: &mut AppState, thread_id: i64) {
    super::places::restore(app, thread_id);
    let chat = chats(app).show(thread_id);
    chat.scroll.shown();
    chat.sync.flush();
}

fn pulled(app: &mut AppState, thread_id: i64, result: Result<Pulled, DaemonError>) {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return;
    };
    chat.sync.finished();
    match result {
        Ok(pulled) => {
            chat.apply(pulled);
            super::prompts::read(chat);
            super::find::read(chat);
        }
        Err(error) => {
            chat.scroll.release_hold();
            // Rows already on screen are worth more than an error page.
            if chat.is_empty() {
                chat.load = Load::Failed(error.to_string());
            }
        }
    }
}

fn jump_to_mark(app: &mut AppState, thread_id: i64, mark: usize) {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return;
    };
    if let Some(mark) = chat.marks.get(mark) {
        chat.scroll.jump_to(keys::row(&mark.row_id));
    }
}
