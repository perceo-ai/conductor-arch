//! What the workspace screen's hooks mean for the chat tabs.

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::Tx;

use super::super::file_tab::Mode;
use super::super::update::layout;
use super::update::{Msg, ensure_one, update};
use super::{at_work, background, closed, context, fork, model, stopped};
use crate::commands::CommandId;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::AppState;

/// A workspace's chats were just read.
pub fn on_listed(app: &mut AppState, workspace: WorkspaceId) {
    ensure_one(app, workspace);
    background::on_listed(app, workspace);
    // A chat closed elsewhere has just left the open list: it joins this one.
    closed::read(app, workspace);
}

/// The inventory was read afresh: a workspace a fork made may be in it.
pub fn on_inventory(app: &mut AppState) {
    fork::land(app);
    stopped::read(app);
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

/// Whether something stands in front of the chat in `workspace`'s pane: an
/// open commit, or the open file while its tab is the one in front. A chat
/// that finishes behind one has finished unseen.
#[must_use]
pub fn chat_covered(app: &AppState, workspace: WorkspaceId) -> bool {
    let Some(name) = model::name_of(app, workspace) else {
        return false;
    };
    let subagent = model::selected(app, workspace)
        .is_some_and(|chat| model::subagent_showing(app, chat.id).is_some());
    subagent
        || super::super::review::commit_open(app, &name)
        || model::file_showing(app, workspace, &name)
}

/// The name of `workspace` while its pane shows a diff: an open commit's, or
/// the open file's.
#[must_use]
pub fn diff_showing(app: &AppState, workspace: WorkspaceId) -> Option<String> {
    let name = model::name_of(app, workspace)?;
    let file = app.screens.workspace.file_tab.tab(&name).open.as_ref();
    let in_file = file.is_some_and(|file| file.mode == Mode::Diff)
        && model::file_showing(app, workspace, &name);
    (super::super::review::commit_open(app, &name) || in_file).then_some(name)
}

pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
    background::on_daemon_event(app, event);
    at_work::on_daemon_event(app, event);
    match event {
        ArchcarEvent::ProviderInteractionRequested { interaction } => {
            let asked = &mut app.screens.workspace.chat_tabs.asked;
            asked.insert(ChatId(interaction.thread_id));
        }
        ArchcarEvent::ProviderInteractionResolved { interaction } => {
            let asked = &mut app.screens.workspace.chat_tabs.asked;
            asked.remove(&ChatId(interaction.thread_id));
        }
        ArchcarEvent::ChatStopChanged { .. } => stopped::read(app),
        _ => {}
    }
}

/// Events may have been missed: a chat may have been closed elsewhere, and
/// a session may have stopped work or exited.
pub fn on_resync(app: &mut AppState) {
    at_work::on_resync(app);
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

/// Once a frame: a new chat coming on screen has its sources read, and a
/// tab asked into view is scrolled to. Returns whether anything a person
/// can see changed.
pub fn on_tick(app: &mut AppState, tx: &mut Tx) -> bool {
    let shown = on_show(app);
    let mut changed = false;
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

/// What "close" closes: the file when it is in front, then a subagent's
/// tab, otherwise the chat on show.
fn close_target(app: &AppState, workspace: WorkspaceId) -> Option<Msg> {
    let name = model::name_of(app, workspace)?;
    if model::file_showing(app, workspace, &name) {
        return Some(Msg::CloseFile(workspace));
    }
    let chat = model::selected(app, workspace)?.id;
    if let Some(row) = model::subagent_showing(app, chat) {
        return Some(Msg::CloseSubagent { chat, row: row.to_owned() });
    }
    Some(Msg::Close { workspace, chat })
}
