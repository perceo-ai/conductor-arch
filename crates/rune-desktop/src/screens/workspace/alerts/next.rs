//! Going to the next chat that needs the person: by the shortcut, from
//! anywhere, or by clicking the workspace that is already open.
//!
//! The daemon knows which agents asked, failed or got stuck, in every
//! workspace. Which finished chats have not been looked at is known only
//! here. The first kind comes first: those agents cannot go on alone.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::attention::{AttentionItem, AttentionKind};

use super::super::{chat_tabs, chats};
use super::find::Home;
use super::{duty, model, open};
use crate::daemon::DaemonError;
use crate::domain::alerts::{Mark, next_after};
use crate::expect_response;
use crate::state::{AppState, Route};
use crate::strings::alerts as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// Show the chat after the one on show that needs the person, wrapping.
pub fn go_to_next(app: &mut AppState) {
    app.daemon
        .request(ArchcarRequest::ListAttention {}, |app, response| {
            let queue = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::Attention { queue } => queue)
            });
            match queue {
                Ok(queue) => go_to_one_of(app, queue.items),
                Err(DaemonError::Superseded) => {}
                Err(error) => {
                    let toast = Toast::error(copy::NEXT_FAILED).detail(&error.to_string());
                    overlay::toast(app, toast);
                }
            }
        });
}

fn go_to_one_of(app: &mut AppState, items: Vec<AttentionItem>) {
    let mut waiting: Vec<(i64, Option<Home>)> = Vec::new();
    // Archductors that asked for a decision.
    let asking = app.inventory.archductors().iter();
    let asking = asking
        .filter(|archductor| !archductor.decisions.is_empty())
        .map(|archductor| {
            let home = Home::Archductor(archductor.clone());
            (archductor.thread_id, Some(home))
        });
    add(&mut waiting, asking);
    let stuck = items.into_iter().filter(|item| is_stuck(item.kind));
    let stuck = stuck.filter_map(|item| Some((item.thread_id?, Home::workspace(&item.workspace))));
    add(&mut waiting, stuck);
    let finished: Vec<i64> = finished(app).collect();
    let placed = finished
        .iter()
        .filter_map(|chat| Some((model::place(app, *chat)?.to_owned(), *chat)))
        .collect();
    // What finished under an Archductor is that Archductor's to read.
    duty::spoken_for(app, placed, move |app, quiet| {
        let mine = finished.into_iter().filter(|chat| !quiet.contains(chat));
        add(&mut waiting, mine.map(|chat| (chat, None)));
        go(app, waiting);
    });
}

fn add(
    waiting: &mut Vec<(i64, Option<Home>)>,
    chats: impl Iterator<Item = (i64, Option<Home>)>,
) {
    for (thread_id, home) in chats {
        if waiting.iter().all(|(listed, _)| *listed != thread_id) {
            waiting.push((thread_id, home));
        }
    }
}

fn go(app: &mut AppState, waiting: Vec<(i64, Option<Home>)>) {
    let ids: Vec<i64> = waiting.iter().map(|(thread_id, _)| *thread_id).collect();
    let next = next_after(&ids, current(app)).filter(|next| !model::on_screen(app, *next));
    let Some(next) = next else {
        return overlay::toast(app, Toast::info(copy::NOTHING_WAITING));
    };
    let home = waiting
        .into_iter()
        .find_map(|(thread_id, home)| (thread_id == next).then_some(home));
    open::go(app, next, home.flatten());
}

/// An agent that stopped short and needs a person to go on.
const fn is_stuck(kind: AttentionKind) -> bool {
    matches!(
        kind,
        AttentionKind::AgentAsked | AttentionKind::SessionFailed | AttentionKind::Stalled
    )
}

/// Chats that finished and have not been looked at, longest wait first.
fn finished(app: &AppState) -> impl Iterator<Item = i64> {
    let unseen = app.screens.workspace.alerts.unseen.iter().copied();
    unseen.filter(|thread_id| model::mark(app, *thread_id) == Some(Mark::Finished))
}

/// The chat the person is on.
fn current(app: &AppState) -> Option<i64> {
    match app.nav.current() {
        Route::Workspace { .. } => chats::focused(app),
        Route::Archductor { id } => app.inventory.archductor(*id).map(|one| one.thread_id),
        _ => None,
    }
}

/// Show the chat in workspace `name` that has waited longest: one that
/// asked something, or else one that finished unseen. Nothing happens when
/// there is none, or when it is on show already.
pub fn go_to_unread_in(app: &mut AppState, name: &str) {
    let listed = app.inventory.workspace(name).and_then(|facts| facts.waiting);
    let waiting = listed
        .map(|waiting| waiting.chat.0)
        .into_iter()
        .chain(chat_tabs::asking_in(app, name))
        .chain(finished(app).filter(|thread_id| model::place(app, *thread_id) == Some(name)))
        .find(|thread_id| !model::on_screen(app, *thread_id));
    if let Some(thread_id) = waiting {
        open::go(app, thread_id, Home::workspace(name));
    }
}
