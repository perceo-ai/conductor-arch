//! The chats of the workspaces in panes, and which one each pane shows.
//!
//! Only as much as a pane needs to come back on the chat it was left on. The
//! chat tabs and the timeline are other work packages; they read
//! [`selected`] and send `Msg::SelectChat`.

use archductor_core::archcar::protocol::{ArchcarChatThread, ArchcarRequest, ArchcarResponse};

use super::chat_tabs;
use super::state::{ChatSummary, Chats};
use super::update::layout;
use crate::daemon::DaemonError;
use crate::domain::chat::ThreadFacts;
use crate::domain::{ChatId, WorkspaceId};
use crate::expect_response;
use crate::state::{AppState, Load};
use crate::update::save_prefs;

/// Bring the lists in line with the panes: forget a closed pane's chats and
/// read the chats of a pane that has none yet.
pub fn sync(app: &mut AppState) {
    let open = layout(app).workspaces.clone();
    let chats = &mut app.screens.workspace.chats;
    chats.retain(|workspace, _| open.contains(workspace));
    let missing: Vec<WorkspaceId> = open
        .into_iter()
        .filter(|workspace| !chats.contains_key(workspace))
        .collect();
    for workspace in missing {
        read(app, workspace);
    }
}

/// Forget a closed pane's chats and read every open pane's again.
pub fn reload(app: &mut AppState) {
    let open = layout(app).workspaces.clone();
    let chats = &mut app.screens.workspace.chats;
    chats.retain(|workspace, _| open.contains(workspace));
    for workspace in open {
        read(app, workspace);
    }
}

/// Read one workspace's chats again, because this window just changed them:
/// opened a chat, closed one, brought one back. An answer already on its
/// way was written before that, so it is not used.
pub fn refresh(app: &mut AppState, workspace: WorkspaceId) {
    let Some(chats) = app.screens.workspace.chats.get_mut(&workspace) else {
        return;
    };
    if chats.reading {
        chats.behind = true;
    }
    read(app, workspace);
}

/// Take in a chat the daemon just opened, or reopened, ahead of the next
/// read.
pub fn add(app: &mut AppState, workspace: WorkspaceId, chat: ChatSummary) {
    let Some(chats) = app.screens.workspace.chats.get_mut(&workspace) else {
        return;
    };
    if chats.threads.iter().all(|thread| thread.id != chat.id) {
        chats.threads.push(chat);
    }
}

/// Drop a chat the daemon just closed, ahead of the next read.
pub fn remove(app: &mut AppState, workspace: WorkspaceId, chat: ChatId) {
    if let Some(chats) = app.screens.workspace.chats.get_mut(&workspace) {
        chats.threads.retain(|thread| thread.id != chat);
    }
}

fn read(app: &mut AppState, workspace: WorkspaceId) {
    let mut listed = app.inventory.workspaces().iter();
    let Some(name) = listed.find_map(|facts| (facts.id == workspace).then(|| facts.name.clone()))
    else {
        return;
    };
    let chats = app.screens.workspace.chats.entry(workspace).or_default();
    if chats.reading {
        chats.owed = true;
        return;
    }
    chats.reading = true;
    chats.asked += 1;
    let asked = chats.asked;
    let request = ArchcarRequest::ListChatThreads { workspace: name };
    app.daemon.request(request, move |app, response| {
        let threads = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatThreads { threads, .. } => threads)
        });
        loaded(app, workspace, asked, threads);
    });
}

/// One chat as the daemon lists it, as the app keeps it.
#[must_use]
pub fn summary(thread: ThreadFacts) -> ChatSummary {
    ChatSummary {
        id: ChatId(thread.id),
        title: thread.title,
        agent: thread.agent,
        model: thread.model,
        effort: thread.effort,
        fast: thread.fast,
    }
}

fn loaded(
    app: &mut AppState,
    workspace: WorkspaceId,
    asked: u64,
    threads: Result<Vec<ArchcarChatThread>, DaemonError>,
) {
    // The pane closed while the daemon was answering.
    let Some(chats) = app.screens.workspace.chats.get_mut(&workspace) else {
        return;
    };
    // The pane was closed and opened again, and that sent a read of its own;
    // this answer is to the one before.
    if chats.asked != asked {
        return;
    }
    // An answer from the machine the app has left: nothing happened, and
    // the read sent on arriving is still out.
    if matches!(threads, Err(DaemonError::Superseded)) {
        return;
    }
    chats.reading = false;
    let owed = std::mem::take(&mut chats.owed);
    // The list changed here after this was asked. Taking it would drop the
    // chat just opened, and with it the pane's place on that chat.
    if std::mem::take(&mut chats.behind) {
        read(app, workspace);
        return;
    }
    match threads {
        Err(error) => chats.load = Load::Failed(error.to_string()),
        Ok(threads) => {
            // The one place the list is narrowed to what a chat pane
            // shows: open, and run by an agent rather than a terminal.
            chats.threads = threads
                .into_iter()
                .map(ThreadFacts::from)
                .filter(ThreadFacts::is_chat)
                .map(summary)
                .collect();
            chats.load = Load::Ready;
            forget_closed_chat(app, workspace);
            chat_tabs::on_listed(app, workspace);
        }
    }
    if owed {
        read(app, workspace);
    }
}

/// A remembered chat may have been closed since, here or from another
/// surface. It is not a chat any more, so it is not remembered either.
fn forget_closed_chat(app: &mut AppState, workspace: WorkspaceId) {
    let daemon = app.daemon.identity();
    let Some(remembered) = app.prefs.view(&daemon).last_chats.get(&workspace) else {
        return;
    };
    if find(app, workspace, *remembered).is_none() {
        app.prefs.view_mut(&daemon).last_chats.remove(&workspace);
        save_prefs(app);
    }
}

fn find(app: &AppState, workspace: WorkspaceId, chat: ChatId) -> Option<&ChatSummary> {
    let chats = app.screens.workspace.chats.get(&workspace)?;
    chats.threads.iter().find(|thread| thread.id == chat)
}

/// Show `chat` in its workspace's pane and remember it. A chat the workspace
/// does not have is ignored.
pub fn select(app: &mut AppState, workspace: WorkspaceId, chat: ChatId) {
    if find(app, workspace, chat).is_none() {
        return;
    }
    let daemon = app.daemon.identity();
    let remembered = &mut app.prefs.view_mut(&daemon).last_chats;
    if remembered.insert(workspace, chat) != Some(chat) {
        save_prefs(app);
    }
}

/// The chat a workspace's pane shows: the one it was left on, or its first.
#[must_use]
pub fn selected<'a>(app: &'a AppState, chats: &'a Chats, workspace: WorkspaceId) -> Option<&'a ChatSummary> {
    let remembered = app.prefs.view(&app.daemon.identity()).last_chats.get(&workspace);
    remembered
        .and_then(|chat| chats.threads.iter().find(|thread| thread.id == *chat))
        .or_else(|| chats.threads.first())
}

/// The chat each pane is showing, by id, in pane order.
#[must_use]
pub fn on_screen(app: &AppState) -> Vec<i64> {
    let lists = &app.screens.workspace.chats;
    layout(app)
        .workspaces
        .iter()
        .filter_map(|workspace| selected(app, lists.get(workspace)?, *workspace))
        .map(|chat| chat.id.0)
        .collect()
}

/// The chats a person can see: each pane's chat, unless an open file or
/// diff stands in front of it.
#[must_use]
pub fn in_front(app: &AppState) -> Vec<i64> {
    let lists = &app.screens.workspace.chats;
    layout(app)
        .workspaces
        .iter()
        .filter(|workspace| !super::chat_tabs::chat_covered(app, **workspace))
        .filter_map(|workspace| selected(app, lists.get(workspace)?, *workspace))
        .map(|chat| chat.id.0)
        .collect()
}

/// The chats of the panes that something stands in front of: a file, a diff
/// or a subagent in the pane, or a page such as History over all of them.
#[must_use]
pub fn covered(app: &AppState) -> Vec<i64> {
    if app.nav.workspace().is_none() {
        return on_screen(app);
    }
    let in_front = in_front(app);
    let mut covered = on_screen(app);
    covered.retain(|chat| !in_front.contains(chat));
    covered
}

/// The chat showing in the pane with focus.
#[must_use]
pub fn focused(app: &AppState) -> Option<i64> {
    let layout = layout(app);
    let workspace = layout.workspaces.get(layout.focused)?;
    let chats = app.screens.workspace.chats.get(workspace)?;
    selected(app, chats, *workspace).map(|chat| chat.id.0)
}

/// Every chat drawn this frame: those of the panes, and the chat of the
/// Archductor page, which belongs to no pane.
#[must_use]
pub fn drawn(app: &AppState) -> Vec<i64> {
    let mut drawn = on_screen(app);
    drawn.extend(crate::screens::archductor::chat_on_screen(app));
    drawn
}

/// Follow a chat's new title ahead of the next read.
pub fn renamed(app: &mut AppState, chat: ChatId, title: &str) {
    for chats in app.screens.workspace.chats.values_mut() {
        for thread in &mut chats.threads {
            if thread.id == chat {
                title.clone_into(&mut thread.title);
            }
        }
    }
}

/// The daemon accepted a change to how `chat` runs: show it ahead of the
/// next read.
pub fn changed(app: &mut AppState, chat: ChatId, change: impl Fn(&mut ChatSummary)) {
    crate::screens::archductor::chat_changed(app, chat, &change);
    for chats in app.screens.workspace.chats.values_mut() {
        for thread in &mut chats.threads {
            if thread.id == chat {
                change(thread);
            }
        }
    }
}

#[cfg(test)]
mod tests;
