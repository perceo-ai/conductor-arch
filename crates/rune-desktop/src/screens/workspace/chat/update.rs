//! What a person or a view asks of a chat. With `events` (what the daemon
//! announces) and `frame` (scrolling and timed work) these are the only
//! writers of chat state.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::keys;
use super::pull::Pulled;
use super::scroll::Anchor;
use super::state::{Load, State};
use crate::daemon::DaemonError;
use crate::domain::chat::tunables::WINDOW_STEP;
use crate::domain::chat::{ThreadFacts, rail};
use crate::expect_response;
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
    /// A workspace came on screen: list its chats and show one.
    Open { workspace: String },
    /// The daemon listed a workspace's chats.
    Listed {
        workspace: String,
        result: Result<Vec<ThreadFacts>, DaemonError>,
    },
    /// Show this chat in its workspace's pane.
    Select { workspace: String, thread_id: i64 },
    /// Show a chat outside a workspace pane, such as an Archductor's.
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
    /// Move along the reader's messages from the one being read.
    StepMark { thread_id: i64, step: MarkStep },
    /// The reader sent `text`: show it before the daemon shows it back.
    Sent { thread_id: i64, text: String },
}

pub(super) const fn chats(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.chat
}

/// Apply `msg`.
pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Open { workspace } => open(app, workspace),
        Msg::Listed { workspace, result } => listed(app, &workspace, result),
        Msg::Select {
            workspace,
            thread_id,
        } => {
            let threads = chats(app).threads.entry(workspace).or_default();
            if threads.selected != Some(thread_id) {
                threads.selected = Some(thread_id);
                show(app, thread_id);
            }
        }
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
        Msg::JumpToMark { thread_id, mark } => jump_to_mark(app, thread_id, mark),
        Msg::StepMark { thread_id, step } => {
            let Some(chat) = chats(app).chats.get(&thread_id) else {
                return;
            };
            let last = chat.marks.len().saturating_sub(1);
            let current = rail::active_mark(&chat.marks, chat.top_row).unwrap_or_default();
            let mark = match step {
                MarkStep::Previous => current.saturating_sub(1),
                MarkStep::Next => (current + 1).min(last),
                MarkStep::First => 0,
                MarkStep::Last => last,
            };
            jump_to_mark(app, thread_id, mark);
        }
        Msg::Sent { thread_id, text } => {
            chats(app).show(thread_id).add_pending(&text);
        }
    }
}

fn open(app: &mut AppState, workspace: String) {
    let remembered = chats(app)
        .threads
        .entry(workspace.clone())
        .or_default()
        .selected;
    if let Some(thread_id) = remembered {
        show(app, thread_id);
    }
    let request = ArchcarRequest::ListChatThreads {
        workspace: workspace.clone(),
    };
    app.daemon.clone().request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::ChatThreads { threads, .. } => threads
            )
        });
        let result = result.map(|threads| threads.into_iter().map(ThreadFacts::from).collect());
        update(app, Msg::Listed { workspace, result });
    });
}

fn listed(app: &mut AppState, workspace: &str, result: Result<Vec<ThreadFacts>, DaemonError>) {
    let threads = chats(app).threads.entry(workspace.to_owned()).or_default();
    let list = match result {
        Ok(list) => list,
        Err(error) => {
            threads.load = Load::Failed(error.to_string());
            return;
        }
    };
    threads.load = Load::Ready;
    threads.list = list.into_iter().filter(ThreadFacts::is_chat).collect();
    let still_listed = threads
        .selected
        .filter(|selected| threads.list.iter().any(|thread| thread.id == *selected));
    if still_listed.is_some() {
        return;
    }
    threads.selected = threads.list.first().map(|thread| thread.id);
    if let Some(thread_id) = threads.selected {
        show(app, thread_id);
    }
}

/// A chat is coming on screen: put the reader back and read it now.
fn show(app: &mut AppState, thread_id: i64) {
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
        Ok(pulled) => chat.apply(pulled),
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
