//! What every waiting agent asked, in words, for the places outside its chat
//! that mention it: a workspace's card in the sidebar.
//!
//! An ask made while the app runs is announced with its words. The ones from
//! before that are read once, when the workspace list says there are some.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use archductor_core::provider_interactions::ProviderInteractionRecord;

use crate::domain::WorkspaceFacts;
use crate::domain::chat::ask::headline;
use crate::expect_response;
use crate::state::AppState;

#[derive(Debug, Default)]
pub(super) struct Asks {
    waiting: Vec<Ask>,
    reading: bool,
}

#[derive(Debug)]
struct Ask {
    id: String,
    thread_id: i64,
    words: String,
}

impl From<&ProviderInteractionRecord> for Ask {
    fn from(record: &ProviderInteractionRecord) -> Self {
        Self {
            id: record.id.clone(),
            thread_id: record.thread_id,
            words: headline(record),
        }
    }
}

const fn asks(app: &mut AppState) -> &mut Asks {
    &mut app.screens.workspace.alerts.asks
}

/// What the agent that has waited longest in this workspace asked.
#[must_use]
pub fn asked_in<'a>(app: &'a AppState, workspace: &WorkspaceFacts) -> Option<&'a str> {
    let waiting = workspace.waiting?;
    let mut known = app.screens.workspace.alerts.asks.waiting.iter();
    known
        .find(|ask| ask.thread_id == waiting.chat.0)
        .map(|ask| ask.words.as_str())
        .filter(|words| !words.is_empty())
}

pub(super) fn on_event(app: &mut AppState, event: &ArchcarEvent) {
    match event {
        ArchcarEvent::ProviderInteractionRequested { interaction } => {
            let known = &mut asks(app).waiting;
            known.retain(|ask| ask.id != interaction.id);
            known.push(Ask::from(interaction));
        }
        ArchcarEvent::ProviderInteractionResolved { interaction } => {
            asks(app).waiting.retain(|ask| ask.id != interaction.id);
        }
        _ => {}
    }
}

/// The workspaces were listed: read the asks when one waits that the app
/// has not heard of.
pub fn on_inventory(app: &mut AppState) {
    let known = &app.screens.workspace.alerts.asks;
    let heard = |chat: i64| known.waiting.iter().any(|ask| ask.thread_id == chat);
    let mut waiting = app.inventory.workspaces().iter();
    let unheard = waiting.any(|facts| facts.waiting.is_some_and(|ask| !heard(ask.chat.0)));
    if !unheard || known.reading {
        return;
    }
    asks(app).reading = true;
    let request = ArchcarRequest::ListProviderInteractions {
        thread_id: None,
        pending_only: true,
    };
    app.daemon.request(request, |app, response| {
        let listed = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ProviderInteractions { interactions } => interactions)
        });
        let known = asks(app);
        known.reading = false;
        // A failed read costs the card its words, nothing more: the row
        // still says that an agent waits.
        if let Ok(listed) = listed {
            known.waiting = listed.iter().map(Ask::from).collect();
        }
    });
}
