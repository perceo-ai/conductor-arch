//! What the workspace screen's hooks mean for the chat tabs.

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::Tx;

use super::super::update::layout;
use super::update::{Msg, ensure_one, update};
use super::{closed, context, fork, model};
use crate::commands::CommandId;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::{AppState, Route};

/// A workspace's chats were just read.
pub fn on_listed(app: &mut AppState, workspace: WorkspaceId) {
    ensure_one(app, workspace);
    closed::read_once(app, workspace);
}

/// The inventory was read afresh: a workspace a fork made may be in it.
pub fn on_inventory(app: &mut AppState) {
    fork::land(app);
    let open = layout(app).workspaces.clone();
    let tabs = &mut app.screens.workspace.chat_tabs;
    tabs.closed.retain(|workspace, _| open.contains(workspace));
    tabs.file_behind.retain(|workspace| open.contains(workspace));
}

/// A file was opened in `workspace`: it comes to the front.
pub fn file_opened(app: &mut AppState, workspace: &str) {
    if let Some(workspace) = model::id_of(app, workspace) {
        app.screens.workspace.chat_tabs.file_behind.remove(&workspace);
    }
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        // A turn ended somewhere nobody is looking: its tab says so until
        // someone does. replace with WP-14's finished edge, which also
        // counts subagents still running.
        ArchcarEvent::TurnCompleted { thread_id, .. } => {
            let chat = ChatId(*thread_id);
            if !being_read(app, chat) {
                app.screens.workspace.chat_tabs.finished.insert(chat);
            }
        }
        ArchcarEvent::ProviderInteractionRequested { interaction } => {
            let asked = &mut app.screens.workspace.chat_tabs.asked;
            asked.insert(ChatId(interaction.thread_id));
        }
        ArchcarEvent::ProviderInteractionResolved { interaction } => {
            let asked = &mut app.screens.workspace.chat_tabs.asked;
            asked.remove(&ChatId(interaction.thread_id));
        }
        _ => {}
    }
}

/// Events may have been missed: a chat may have been closed elsewhere.
pub fn on_resync(app: &mut AppState) {
    for workspace in layout(app).workspaces.clone() {
        closed::read(app, workspace);
    }
}

/// The chats on show, each with its workspace: the chat a pane is on,
/// unless its open file is in front.
fn on_show(app: &AppState) -> Vec<(WorkspaceId, ChatId)> {
    layout(app)
        .workspaces
        .iter()
        .filter_map(|workspace| {
            let name = model::name_of(app, *workspace)?;
            let chat = model::selected(app, *workspace)?;
            (!model::file_showing(app, *workspace, &name)).then_some((*workspace, chat.id))
        })
        .collect()
}

/// Whether a person is looking at `chat`: it is on show on the workspace
/// screen, in a window that has the focus.
fn being_read(app: &AppState, chat: ChatId) -> bool {
    app.os.window_focused
        && matches!(app.nav.current(), Route::Workspace { .. })
        && on_show(app).iter().any(|(_, shown)| *shown == chat)
}

/// Once a frame: a finished turn that is being looked at is no longer news,
/// a new chat coming on screen has its sources read, and a tab asked into
/// view is scrolled to. Returns whether anything a person can see changed.
pub fn on_tick(app: &mut AppState, tx: &mut Tx) -> bool {
    let shown = on_show(app);
    let mut changed = false;
    if app.os.window_focused && matches!(app.nav.current(), Route::Workspace { .. }) {
        let finished = &mut app.screens.workspace.chat_tabs.finished;
        for (_, chat) in &shown {
            changed |= finished.remove(chat);
        }
    }
    let blank = shown
        .into_iter()
        .filter(|(_, chat)| model::is_blank(app, *chat))
        .collect();
    context::showing(app, blank);
    if let Some(tab) = app.screens.workspace.chat_tabs.reveal.take() {
        tx.scroll_into_view(tab);
        changed = true;
    }
    changed
}

#[must_use]
pub fn can_run(app: &AppState, command: CommandId) -> bool {
    let Some(workspace) = model::focused(app) else {
        return false;
    };
    match command {
        CommandId::NewChat => true,
        CommandId::CloseChat => close_target(app, workspace).is_some(),
        _ => false,
    }
}

pub fn run_command(app: &mut AppState, command: CommandId) {
    let Some(workspace) = model::focused(app) else {
        return;
    };
    match command {
        CommandId::NewChat => update(
            app,
            Msg::New {
                workspace,
                agent: None,
            },
        ),
        CommandId::CloseChat => {
            if let Some(msg) = close_target(app, workspace) {
                update(app, msg);
            }
        }
        _ => {}
    }
}

/// What "close" closes: the file when it is in front, otherwise the chat
/// on show.
fn close_target(app: &AppState, workspace: WorkspaceId) -> Option<Msg> {
    let name = model::name_of(app, workspace)?;
    if model::file_showing(app, workspace, &name) {
        return Some(Msg::CloseFile(workspace));
    }
    let chat = model::selected(app, workspace)?.id;
    Some(Msg::Close { workspace, chat })
}
