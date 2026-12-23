//! Skills: what is installed across the machine's agents, and the dialog
//! that makes the agents agree.
//!
//! Each agent keeps its skills and MCP servers in its own configuration,
//! which drifts the moment something is installed in one of them. The card
//! shows the union and how far apart the agents are; [`sync`] closes the gap.

pub mod sync;
mod sync_view;
mod view;

#[cfg(test)]
pub(super) mod tests;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::skills::Skill;

use super::fetched::{Fetched, fetch};
use crate::expect_response;
use crate::state::AppState;

pub use view::view;

#[derive(Default)]
pub struct State {
    pub skills: Fetched<Vec<Skill>>,
    pub sync: sync::State,
}

/// Read the skills, and the plan that says how far apart the agents are.
pub fn load(app: &mut AppState) {
    fetch(
        app,
        |app| &mut app.screens.host_setup.skills.skills,
        ArchcarRequest::ListSkills,
        |response| expect_response!(response, ArchcarResponse::Skills { skills } => skills),
    );
    sync::load(app);
}
