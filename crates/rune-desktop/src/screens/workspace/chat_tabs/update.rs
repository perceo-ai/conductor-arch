//! Opening, choosing and closing a chat.
//!
//! The daemon owns the list of chats. Each change here asks the daemon,
//! then folds its answer into the list the pane holds, so the tab moves at
//! once instead of after the next read.

use archductor_core::archcar::protocol::{ArchcarChatThread, ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;

use super::super::{ChatSummary, chats, file_tab};
use super::{background, closed, model, seams};
use crate::daemon::DaemonError;
use crate::domain::chat::card::subagent;
use crate::domain::chat::{Effort, Generation, timeline};
use crate::domain::{ChatId, WorkspaceId};
use crate::expect_response;
use crate::state::{AppState, Load, Route};
use crate::strings::chat_tabs as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;
use crate::update::{self as shell, save_prefs};

#[derive(Debug, Clone)]
pub enum Msg {
    /// Open a chat in the workspace and show it. `agent` is the agent's key
    /// in the daemon's registry; `None` takes the usual one.
    New {
        workspace: WorkspaceId,
        agent: Option<String>,
    },
    /// The daemon answered a request for a new chat. `asked` is whether a
    /// person asked for it, as opposed to the workspace having none.
    Started {
        workspace: WorkspaceId,
        asked: bool,
        result: Box<Result<ArchcarChatThread, DaemonError>>,
    },
    /// Show this chat. An open file stays in its tab, behind it.
    Select {
        workspace: WorkspaceId,
        chat: ChatId,
    },
    /// Show the work of the subagent under this card, in a tab beside its
    /// chat's.
    ShowSubagent { chat: ChatId, row: String },
    CloseSubagent { chat: ChatId, row: String },
    /// Bring the workspace's open file back in front of its chat.
    ShowFile(WorkspaceId),
    CloseFile(WorkspaceId),
    /// Close a chat, asking first when its agent is working.
    Close {
        workspace: WorkspaceId,
        chat: ChatId,
    },
    CloseNow {
        workspace: WorkspaceId,
        chat: ChatId,
    },
    Closed {
        workspace: WorkspaceId,
        chat: ChatId,
        result: Result<(), DaemonError>,
    },
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::New { workspace, agent } => start(app, workspace, agent, true),
        Msg::Started {
            workspace,
            asked,
            result,
        } => started(app, workspace, asked, *result),
        Msg::Select { workspace, chat } => show(app, workspace, chat),
        Msg::ShowSubagent { chat, row } => show_subagent(app, chat, row),
        Msg::CloseSubagent { chat, row } => close_subagent(app, chat, &row),
        Msg::ShowFile(workspace) => {
            app.screens.workspace.chat_tabs.file_behind.remove(&workspace);
        }
        Msg::CloseFile(workspace) => {
            if let Some(name) = model::name_of(app, workspace) {
                file_tab::update(app, file_tab::Msg::Close(name));
            }
            app.screens.workspace.chat_tabs.file_behind.remove(&workspace);
        }
        Msg::Close { workspace, chat } => close(app, workspace, chat),
        Msg::CloseNow { workspace, chat } => close_now(app, workspace, chat),
        Msg::Closed {
            workspace,
            chat,
            result,
        } => closed_chat(app, workspace, chat, result),
    }
}

/// Put `chat` on show in its workspace's pane.
pub(super) fn show(app: &mut AppState, workspace: WorkspaceId, chat: ChatId) {
    chats::select(app, workspace, chat);
    let tabs = &mut app.screens.workspace.chat_tabs;
    if let Some(subagents) = tabs.subagents.get_mut(&chat) {
        subagents.showing = None;
    }
    tabs.file_behind.insert(workspace);
    // The whole shell, so the tab's close button comes into view with it.
    tabs.reveal = Some(model::shell_key(chat));
}

fn show_subagent(app: &mut AppState, chat: ChatId, row: String) {
    let Some(workspace) = model::workspace_of(app, chat) else {
        return;
    };
    let rows = app.screens.workspace.chat.chat(chat.0).map(|chat| chat.rows.as_slice());
    let task = rows
        .and_then(|rows| timeline::find(rows, &row))
        .map(|card| subagent::task(&card.title));
    show(app, workspace, chat);
    let tabs = &mut app.screens.workspace.chat_tabs;
    let subagents = tabs.subagents.entry(chat).or_default();
    if !subagents.open.iter().any(|(open, _)| *open == row) {
        subagents.open.push((row.clone(), task.unwrap_or_default()));
    }
    tabs.reveal = Some(model::subagent_key(&row));
    subagents.showing = Some(row);
}

fn close_subagent(app: &mut AppState, chat: ChatId, row: &str) {
    let Some(subagents) = app.screens.workspace.chat_tabs.subagents.get_mut(&chat) else {
        return;
    };
    subagents.open.retain(|(open, _)| open != row);
    if subagents.showing.as_deref() == Some(row) {
        subagents.showing = None;
    }
}

/// Go to `chat` in the named workspace, from anywhere in the app. False, and
/// nothing changes, when the app lists no such open workspace.
pub fn go_to(app: &mut AppState, workspace: &str, chat: ChatId) -> bool {
    let listed = app.inventory.workspace(workspace);
    let Some(id) = listed
        .filter(|facts| facts.lifecycle.in_sidebar())
        .map(|facts| facts.id)
    else {
        return false;
    };
    // Remembered ahead of the list: a pane that has not read its chats yet,
    // or read them before this one was opened, shows it once it has.
    let daemon = app.daemon.identity();
    app.prefs.view_mut(&daemon).last_chats.insert(id, chat);
    save_prefs(app);
    let tabs = &mut app.screens.workspace.chat_tabs;
    if let Some(subagents) = tabs.subagents.get_mut(&chat) {
        subagents.showing = None;
    }
    tabs.file_behind.insert(id);
    tabs.reveal = Some(model::shell_key(chat));
    let name = workspace.to_owned();
    shell::update(app, shell::Msg::Navigate(Route::Workspace { name }));
    chats::refresh(app, id);
    true
}

/// Add a chat the daemon just made to its workspace's list, and show it.
pub(super) fn adopt(app: &mut AppState, workspace: WorkspaceId, thread: ArchcarChatThread) {
    let chat = ChatSummary {
        id: ChatId(thread.id),
        title: thread.title,
        agent: SessionKind::new(&thread.provider),
        effort: thread.effort_mode.as_deref().and_then(Effort::from_wire),
        model: thread.model,
        fast: thread.fast_mode,
    };
    let id = chat.id;
    chats::add(app, workspace, chat);
    show(app, workspace, id);
    // A read asked for before the chat existed may still be on its way; a
    // newer one makes sure its answer is not the last word.
    chats::refresh(app, workspace);
}

fn start(app: &mut AppState, workspace: WorkspaceId, agent: Option<String>, asked: bool) {
    let Some(name) = model::name_of(app, workspace) else {
        return;
    };
    let provider = agent.unwrap_or_else(|| seams::new_chat_agent(app, workspace));
    let tabs = &mut app.screens.workspace.chat_tabs;
    // One at a time: a second press while the first is on its way would
    // open two chats.
    if !tabs.starting.insert(workspace) {
        return;
    }
    tabs.start_failed.remove(&workspace);
    let request = ArchcarRequest::CreateChatThread {
        workspace: name,
        provider,
        title: copy::NEW_CHAT.to_owned(),
    };
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatThreadCreated { thread } => thread)
        });
        let result = Box::new(result);
        update(
            app,
            Msg::Started {
                workspace,
                asked,
                result,
            },
        );
    });
}

fn started(
    app: &mut AppState,
    workspace: WorkspaceId,
    asked: bool,
    result: Result<ArchcarChatThread, DaemonError>,
) {
    app.screens.workspace.chat_tabs.starting.remove(&workspace);
    match result {
        Ok(thread) => adopt(app, workspace, thread),
        // An answer from the machine the app has left: nothing happened.
        Err(DaemonError::Superseded) => {}
        Err(error) => {
            let reason = error.to_string();
            // A workspace with no chat says why where the chat would be; a
            // toast is for a press that came to nothing.
            if model::open_chats(app, workspace).is_empty() {
                let failed = &mut app.screens.workspace.chat_tabs.start_failed;
                failed.insert(workspace, reason.clone());
            }
            if asked {
                overlay::toast(app, Toast::error(copy::START_FAILED).detail(&reason));
            }
        }
    }
}

/// A workspace always has a chat: one with none is given one, once. A
/// failure is shown and not retried until a person asks.
pub(super) fn ensure_one(app: &mut AppState, workspace: WorkspaceId) {
    let state = &app.screens.workspace;
    let listed = state
        .chats
        .get(&workspace)
        .is_some_and(|chats| chats.load == Load::Ready && chats.threads.is_empty());
    if listed && !state.chat_tabs.start_failed.contains_key(&workspace) {
        start(app, workspace, None, false);
    }
}

fn close(app: &mut AppState, workspace: WorkspaceId, chat: ChatId) {
    let working = model::generation(app, chat) != Generation::Idle;
    if !(working && seams::CONFIRM_CLOSING_A_WORKING_CHAT) {
        return close_now(app, workspace, chat);
    }
    let prompt = Prompt::confirm(
        copy::CLOSE_WORKING_TITLE,
        copy::CLOSE_WORKING_DETAIL,
        copy::CLOSE_CONFIRM,
        move |app| close_now(app, workspace, chat),
    )
    .dismiss_label(copy::KEEP_OPEN)
    .opener(&model::tab_key(chat));
    overlay::ask(app, prompt);
}

fn close_now(app: &mut AppState, workspace: WorkspaceId, chat: ChatId) {
    let request = ArchcarRequest::CloseChatThread { thread_id: chat.0 };
    app.daemon.request(request, move |app, response| {
        let result =
            response.and_then(|response| expect_response!(response, ArchcarResponse::Ack => ()));
        update(
            app,
            Msg::Closed {
                workspace,
                chat,
                result,
            },
        );
    });
}

fn closed_chat(
    app: &mut AppState,
    workspace: WorkspaceId,
    chat: ChatId,
    result: Result<(), DaemonError>,
) {
    match result {
        Ok(()) => {}
        Err(DaemonError::Superseded) => return,
        Err(error) => {
            let toast = Toast::error(copy::CLOSE_FAILED).detail(&error.to_string());
            return overlay::toast(app, toast);
        }
    }
    let next = neighbour(app, workspace, chat);
    chats::remove(app, workspace, chat);
    let tabs = &mut app.screens.workspace.chat_tabs;
    tabs.asked.remove(&chat);
    tabs.subagents.remove(&chat);
    tabs.context.forget(chat);
    // `CloseChatThread` only marks the chat closed; it does not stop its
    // agent. `forget` keeps a live session's facts rather than losing them
    // for good, since the daemon will not announce that session again.
    background::forget(app, chat);
    if let Some(next) = next {
        show(app, workspace, next);
    }
    closed::read(app, workspace);
    ensure_one(app, workspace);
    // As in `adopt`: an older read must not bring the chat back.
    chats::refresh(app, workspace);
}

/// The chat to show once `chat` is closed: the one after it, or before it
/// when it was last. `None` when another chat is on show already, or there
/// is no other.
fn neighbour(app: &AppState, workspace: WorkspaceId, chat: ChatId) -> Option<ChatId> {
    if model::selected(app, workspace).map(|shown| shown.id) != Some(chat) {
        return None;
    }
    let open = model::open_chats(app, workspace);
    let at = open.iter().position(|have| have.id == chat)?;
    let after = open.get(at + 1);
    let before = at.checked_sub(1).and_then(|before| open.get(before));
    after.or(before).map(|next| next.id)
}
