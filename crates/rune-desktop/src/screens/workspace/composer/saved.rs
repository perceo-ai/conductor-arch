//! Keeping unsent messages over a restart, and saying which chats have one.
//!
//! What is typed lives in [`State`](super::State). It is copied into the
//! preferences whenever they are saved, a moment after typing and on
//! quitting, and read back the first time a chat comes on screen. From then
//! on the copy only follows what is typed.

use super::document::{Chip, Document, Node};
use super::draft::Draft;
use super::model;
use crate::domain::{ChatId, WorkspaceId};
use crate::settings::DraftRun;
use crate::state::AppState;

/// Put the saved message of a chat that just came on screen back in its
/// input. Once per chat: after that, what is in the input is the message.
pub fn restore(app: &mut AppState, thread_id: i64) {
    let key = (app.daemon.identity(), thread_id);
    if app.screens.workspace.composer.home(&key).is_some() {
        return;
    }
    let Some(target) = model::target(app, thread_id) else {
        return;
    };
    let home = target.workspace_id;
    let view = app.prefs.view(&key.0);
    let saved = view.draft(home, ChatId(thread_id)).map(document);
    let composer = &mut app.screens.workspace.composer;
    composer.set_home(key.clone(), home);
    if let Some(saved) = saved {
        let mut unsent = Draft::default();
        unsent.append(&saved);
        composer.draft_mut((key.0, thread_id, None)).restore(unsent);
        composer.chat_mut(thread_id).menu_dismissed = true;
    }
}

/// Copy every unsent message into the preferences, and take out of them
/// those that were sent or cleared.
pub fn collect(app: &mut AppState) {
    let composer = &app.screens.workspace.composer;
    for (key, home) in composer.homes() {
        let (daemon, chat) = key;
        let document = composer.own_draft(key).document();
        let runs = if document.is_blank() { Vec::new() } else { runs(document) };
        app.prefs.daemons.keep_draft(daemon, *home, ChatId(*chat), runs);
    }
}

/// The preferences dropped what they knew of a workspace that is gone, or
/// whose id now means another one. Its messages go too, or the next save
/// would hand them to that other one.
pub fn drop_forgotten(app: &mut AppState) {
    let daemon = app.daemon.identity();
    let view = app.prefs.view(&daemon);
    let composer = &app.screens.workspace.composer;
    let gone: Vec<_> = composer
        .homes()
        .filter(|(key, home)| {
            let (on, chat) = key;
            let blank = composer.own_draft(key).is_blank();
            *on == daemon && home.is_some() && !blank && view.draft(**home, ChatId(*chat)).is_none()
        })
        .map(|(key, _)| key.clone())
        .collect();
    for key in gone {
        app.screens.workspace.composer.forget_draft(&key);
    }
}

/// Whether chat `chat` holds a message that was not sent.
#[must_use]
pub fn has_draft(app: &AppState, workspace: WorkspaceId, chat: ChatId) -> bool {
    let key = (app.daemon.identity(), chat.0);
    let composer = &app.screens.workspace.composer;
    if composer.home(&key).is_some() {
        !composer.own_draft(&key).is_blank()
    } else {
        app.prefs.view(&key.0).draft(Some(workspace), chat).is_some()
    }
}

/// Whether a chat of `workspace` holds a message that was not sent. A chat
/// that was closed does not count: there is no tab to find it in.
#[must_use]
pub fn workspace_has_draft(app: &AppState, workspace: WorkspaceId) -> bool {
    let lists = &app.screens.workspace.chats;
    let threads = lists.get(&workspace).map_or(&[][..], |chats| &chats.threads);
    // Until its chats have been read, any message saved there counts.
    let is_open = |chat: ChatId| threads.is_empty() || threads.iter().any(|thread| thread.id == chat);
    let daemon = app.daemon.identity();
    let typed = app.screens.workspace.composer.homes();
    let typed = typed
        .filter(|((on, _), home)| *on == daemon && **home == Some(workspace))
        .map(|((_, chat), _)| ChatId(*chat));
    let saved = app.prefs.view(&daemon).drafts_in(workspace);
    typed
        .chain(saved)
        .any(|chat| is_open(chat) && has_draft(app, workspace, chat))
}

/// Whether a person is in the middle of a message: something is typed, and
/// it changed a short while ago. A message left for longer is kept and does
/// not hold anything up.
#[must_use]
pub fn is_writing(app: &AppState) -> bool {
    let composer = &app.screens.workspace.composer;
    composer.changed_lately()
        && (composer.is_editing()
            || composer
                .homes()
                .any(|(key, _)| !composer.own_draft(key).is_blank()))
}

fn runs(document: Document) -> Vec<DraftRun> {
    let run = |node| match node {
        Node::Text(text) => DraftRun::Text { text },
        Node::Chip(Chip::File { path }) => DraftRun::File { path },
        Node::Chip(Chip::Command { name }) => DraftRun::Command { name },
        Node::Chip(Chip::Quote { text }) => DraftRun::Quote { text },
        Node::Chip(Chip::PullRequest { number, url }) => DraftRun::PullRequest { number, url },
    };
    document.0.into_iter().map(run).collect()
}

fn document(runs: &[DraftRun]) -> Document {
    let node = |run: &DraftRun| {
        let chip = match run.clone() {
            DraftRun::Text { text } => return Some(Node::Text(text)),
            DraftRun::File { path } => Chip::File { path },
            DraftRun::Command { name } => Chip::Command { name },
            DraftRun::Quote { text } => Chip::Quote { text },
            DraftRun::PullRequest { number, url } => Chip::PullRequest { number, url },
            DraftRun::Unknown => return None,
        };
        Some(Node::Chip(chip))
    };
    Document(runs.iter().filter_map(node).collect())
}
