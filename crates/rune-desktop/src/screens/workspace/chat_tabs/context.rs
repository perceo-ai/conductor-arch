//! What a new chat can start with: the workspace's past chats, saved plans
//! and summaries, and which of them a person picked for each new chat.
//!
//! Picks belong to one chat, live only in memory, and ride on that chat's
//! next message: the composer calls [`take`] when it sends and [`restore`]
//! if the send fails.

use std::collections::{BTreeMap, BTreeSet};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;

use super::super::Fetch;
use super::model;
use crate::daemon::DaemonError;
use crate::domain::chat::context::{Pick, PickId, summary_label};
use crate::domain::{ChatId, WorkspaceId};
use crate::expect_response;
use crate::state::AppState;
use crate::strings::chat_tabs as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// A past chat that can be attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastChat {
    pub id: i64,
    pub title: String,
    pub agent: SessionKind,
    /// How many messages the transcript would carry.
    pub messages: usize,
    pub updated_at: String,
}

/// A plan saved in the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanFile {
    pub path: String,
    pub title: String,
}

/// A saved summary of the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub id: i64,
    pub label: String,
    pub body: String,
    pub updated_at: String,
}

/// What one workspace offers a new chat.
#[derive(Debug, Default)]
pub struct Sources {
    pub chats: Fetch<Vec<PastChat>>,
    pub plans: Fetch<Vec<PlanFile>>,
    pub summaries: Fetch<Vec<Note>>,
}

/// Something a person pressed on the intro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Chat(PastChat),
    Plan(PlanFile),
    Summary(Note),
}

impl Source {
    #[must_use]
    pub fn id(&self) -> PickId {
        match self {
            Self::Chat(chat) => PickId::Transcript(chat.id),
            Self::Plan(plan) => PickId::Plan(plan.path.clone()),
            Self::Summary(note) => PickId::Summary(note.id),
        }
    }
}

#[derive(Debug, Default)]
pub struct State {
    sources: BTreeMap<WorkspaceId, Sources>,
    picks: BTreeMap<ChatId, Vec<Pick>>,
    /// Picks whose text is being read, each with the ticket of the read
    /// that counts. An answer carrying any other ticket is to a read taken
    /// back since.
    reading: BTreeMap<(ChatId, PickId), u64>,
    /// The ticket the next read is given.
    next_ticket: u64,
    /// The new chats on screen last frame, each with its workspace.
    shown: Vec<(WorkspaceId, ChatId)>,
}

impl State {
    #[must_use]
    pub fn sources(&self, workspace: WorkspaceId) -> Option<&Sources> {
        self.sources.get(&workspace)
    }

    /// What is attached to `chat`'s next message, in the order picked.
    #[must_use]
    pub fn picks(&self, chat: ChatId) -> &[Pick] {
        self.picks.get(&chat).map_or(&[], Vec::as_slice)
    }

    #[must_use]
    pub fn is_picked(&self, chat: ChatId, id: &PickId) -> bool {
        self.picks(chat).iter().any(|pick| pick.id == *id)
    }

    /// The chat is gone: so is what was picked for it.
    pub fn forget(&mut self, chat: ChatId) {
        self.picks.remove(&chat);
        self.reading.retain(|(owner, _), _| *owner != chat);
    }

    fn add(&mut self, chat: ChatId, pick: Pick) {
        let picks = self.picks.entry(chat).or_default();
        if picks.iter().all(|have| have.id != pick.id) {
            picks.push(pick);
        }
    }

    /// A read of `id` for `chat` is starting. Returns its ticket.
    fn begin_read(&mut self, chat: ChatId, id: PickId) -> u64 {
        self.next_ticket += 1;
        self.reading.insert((chat, id), self.next_ticket);
        self.next_ticket
    }

    /// The read with `ticket` came back. Returns whether it is still the
    /// one that counts, and if so it no longer waits.
    fn end_read(&mut self, chat: ChatId, id: &PickId, ticket: u64) -> bool {
        let key = (chat, id.clone());
        if self.reading.get(&key) != Some(&ticket) {
            return false;
        }
        self.reading.remove(&key);
        true
    }
}

const fn state(app: &mut AppState) -> &mut State {
    &mut app.screens.workspace.chat_tabs.context
}

/// The picks leave with the message being sent.
pub fn take(app: &mut AppState, chat: ChatId) -> Vec<Pick> {
    state(app).picks.remove(&chat).unwrap_or_default()
}

/// The send failed: put back what [`take`] took.
pub fn restore(app: &mut AppState, chat: ChatId, picks: Vec<Pick>) {
    for pick in picks {
        state(app).add(chat, pick);
    }
}

/// Which new chats are on screen this frame. One that was not there the
/// frame before has its workspace's sources read again: a chat closed or a
/// plan saved since the last look belongs in the list.
pub fn showing(app: &mut AppState, blank: Vec<(WorkspaceId, ChatId)>) {
    if state(app).shown == blank {
        return;
    }
    let before = std::mem::replace(&mut state(app).shown, blank.clone());
    let mut read = BTreeSet::new();
    for shown in blank {
        if !before.contains(&shown) && read.insert(shown.0) {
            load(app, shown.0);
        }
    }
}

fn settle<T>(
    app: &mut AppState,
    workspace: WorkspaceId,
    result: Result<T, DaemonError>,
    slot: impl FnOnce(&mut Sources) -> &mut Fetch<T>,
) {
    // An answer from the machine the app has left: nothing happened.
    if matches!(result, Err(DaemonError::Superseded)) {
        return;
    }
    let sources = state(app).sources.entry(workspace).or_default();
    slot(sources).settle(result.map_err(|error| error.to_string()));
}

fn load(app: &mut AppState, workspace: WorkspaceId) {
    let Some(name) = model::name_of(app, workspace) else {
        return;
    };
    state(app).sources.entry(workspace).or_default();
    let request = ArchcarRequest::ListChatTranscripts {
        workspace: name.clone(),
        limit: None,
    };
    app.daemon.request(request, move |app, response| {
        let listed = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatTranscripts { transcripts, .. } => transcripts)
        });
        let listed = listed.map(|transcripts| {
            transcripts
                .into_iter()
                .map(|chat| PastChat {
                    id: chat.thread_id,
                    title: model::named(&chat.title).to_owned(),
                    agent: SessionKind::new(&chat.provider),
                    messages: chat.message_count,
                    updated_at: chat.updated_at,
                })
                .collect()
        });
        settle(app, workspace, listed, |sources| &mut sources.chats);
    });
    let request = ArchcarRequest::ListContextPlans {
        workspace: name.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let listed = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ContextPlans { plans, .. } => plans)
        });
        let listed = listed.map(|plans| {
            plans
                .into_iter()
                .map(|plan| PlanFile {
                    path: plan.path,
                    title: plan.title,
                })
                .collect()
        });
        settle(app, workspace, listed, |sources| &mut sources.plans);
    });
    let request = ArchcarRequest::ListSummaries { workspace: name };
    app.daemon.request(request, move |app, response| {
        let listed = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::Summaries { summaries, .. } => summaries)
        });
        let listed = listed.map(|summaries| {
            summaries
                .into_iter()
                .filter(|summary| !summary.body_markdown.trim().is_empty())
                .map(|summary| Note {
                    id: summary.id,
                    label: summary_label(&summary.body_markdown)
                        .unwrap_or(copy::UNTITLED_SUMMARY)
                        .to_owned(),
                    body: summary.body_markdown,
                    updated_at: summary.updated_at,
                })
                .collect()
        });
        settle(app, workspace, listed, |sources| &mut sources.summaries);
    });
}

/// Attach `source` to `chat`'s next message, or take it off again.
pub fn toggle(app: &mut AppState, workspace: WorkspaceId, chat: ChatId, source: Source) {
    let id = source.id();
    let context = state(app);
    if context.is_picked(chat, &id) {
        if let Some(picks) = context.picks.get_mut(&chat) {
            picks.retain(|pick| pick.id != id);
        }
        return;
    }
    // A second press while the text is on its way takes the pick back. Its
    // answer still lands, and finds its ticket gone.
    if context.reading.remove(&(chat, id.clone())).is_some() {
        return;
    }
    match source {
        Source::Summary(note) => context.add(chat, Pick::summary(note.id, &note.label, &note.body)),
        Source::Chat(past) => {
            let ticket = context.begin_read(chat, id.clone());
            let request = ArchcarRequest::GetChatTranscript { thread_id: past.id };
            app.daemon.request(request, move |app, response| {
                let pick = response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::ChatTranscript { messages, .. } => {
                        Pick::transcript(past.id, &past.title, &messages)
                    })
                });
                read(app, chat, &id, ticket, pick);
            });
        }
        Source::Plan(plan) => {
            let Some(name) = model::name_of(app, workspace) else {
                return;
            };
            let ticket = state(app).begin_read(chat, id.clone());
            let request = ArchcarRequest::ReadWorkspaceFile {
                workspace: name,
                path: plan.path.clone(),
            };
            app.daemon.request(request, move |app, response| {
                let pick = response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::WorkspaceFileContent { content, .. } => {
                        Pick::plan(&plan.title, &plan.path, &content)
                    })
                });
                read(app, chat, &id, ticket, pick);
            });
        }
    }
}

/// The text of a pick came back, or did not.
fn read(
    app: &mut AppState,
    chat: ChatId,
    id: &PickId,
    ticket: u64,
    pick: Result<Pick, DaemonError>,
) {
    // Taken back, or the chat closed, while the text was on its way; or
    // taken back and picked again, so a newer read is the one that counts.
    if !state(app).end_read(chat, id, ticket) {
        return;
    }
    match pick {
        Ok(pick) => state(app).add(chat, pick),
        Err(DaemonError::Superseded) => {}
        Err(error) => {
            let toast = Toast::error(copy::ATTACH_FAILED).detail(&error.to_string());
            overlay::toast(app, toast);
        }
    }
}
