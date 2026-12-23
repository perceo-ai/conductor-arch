//! The rows History lists, derived from the inventory.

use super::state::Filter;
use crate::domain::text::workspace_title;
use crate::domain::{Stage, parse_timestamp};
use crate::state::Inventory;

/// One workspace in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub title: String,
    pub repository: String,
    pub branch: String,
    pub stage: Stage,
    pub additions: usize,
    pub deletions: usize,
    pub open_todos: usize,
    /// When the daemon last recorded a change, as it sent it.
    pub updated_at: String,
    /// The same moment in seconds, for sorting. Zero when it is not a time.
    updated: i64,
}

impl Row {
    #[must_use]
    pub const fn has_diff(&self) -> bool {
        self.additions > 0 || self.deletions > 0
    }
}

impl Filter {
    #[must_use]
    pub const fn admits(self, stage: Stage) -> bool {
        match self {
            Self::All => true,
            Self::Active => !stage.is_archived(),
            Self::Archived => stage.is_archived(),
        }
    }
}

/// The workspaces `filter` admits: most urgent stage first, and within a
/// stage the most recently changed first.
#[must_use]
pub fn rows(inventory: &Inventory, filter: Filter) -> Vec<Row> {
    let mut rows: Vec<Row> = inventory
        .workspaces()
        .iter()
        .filter_map(|facts| {
            let stage = Stage::of(facts).filter(|stage| filter.admits(*stage))?;
            let updated_at = inventory
                .workspace_summary(&facts.name)
                .map(|summary| summary.updated_at.clone())
                .unwrap_or_default();
            Some(Row {
                name: facts.name.clone(),
                title: workspace_title(&facts.name),
                repository: facts.repository.clone(),
                branch: facts.branch.clone(),
                stage,
                additions: facts.additions,
                deletions: facts.deletions,
                open_todos: facts.open_todos,
                updated: parse_timestamp(&updated_at).unwrap_or(0),
                updated_at,
            })
        })
        .collect();
    // Stable, so workspaces that tie keep the daemon's order.
    rows.sort_by(|a, b| {
        a.stage
            .urgency()
            .cmp(&b.stage.urgency())
            .then(b.updated.cmp(&a.updated))
    });
    rows
}
