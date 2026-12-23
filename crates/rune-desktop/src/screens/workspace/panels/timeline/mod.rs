//! The Timeline panel: what has happened to the workspace, newest first.

#[cfg(test)]
mod tests;
mod view;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, ArchcarTimelineEvent};

use super::{Resource, read};
use crate::expect_response;
use crate::state::AppState;

pub use view::view;

#[derive(Default)]
pub struct State {
    /// Newest first. The daemon sends them oldest first.
    pub events: Resource<Vec<ArchcarTimelineEvent>>,
}

#[derive(Debug, Clone, Copy)]
pub enum Msg {
    Load,
}

pub fn update(app: &mut AppState, workspace: &str, msg: Msg) {
    match msg {
        Msg::Load => read(
            app,
            workspace,
            ArchcarRequest::ListWorkspaceTimeline {
                workspace: workspace.to_owned(),
            },
            |panels| &mut panels.timeline.events,
            |response| {
                expect_response!(response, ArchcarResponse::WorkspaceTimeline { events, .. } => {
                    events.into_iter().rev().collect()
                })
            },
        ),
    }
}
