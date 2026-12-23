//! Syncing skills and MCP servers across a machine's agents: what there is,
//! what the person left out, what would be written, and writing it.
//!
//! Two plans are kept on purpose. The inventory is the plan with nothing
//! left out, so it always lists everything there is to choose from. The
//! preview is the plan for the current choice, and is what gets written.

use std::collections::BTreeSet;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::skill_sync::{SyncAction, SyncPlan, SyncSelection};

use super::super::fetched::{Fetched, fetch};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::host_setup::skills as copy;
use crate::ui::AsyncAction;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// The dialog's key in the overlay stack.
pub const DIALOG: &str = "sync-skills";

/// Something that can be synced. A skill and an MCP server may share a
/// name, so the kind is part of what identifies it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Item {
    Skill(String),
    Server(String),
}

/// One checkbox in the dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Item(Item),
    /// An agent to write into, by key.
    Agent(String),
}

/// What kind of thing a planned write carries. The daemon sends a word;
/// this is the one place it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Skill,
    Server,
    /// A kind this build does not know: a newer daemon.
    Unknown,
}

/// One file the sync would write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    pub kind: Kind,
    pub item: String,
    /// The agent receiving it, by key.
    pub agent: String,
    /// The path on the machine that is created or changed.
    pub target: String,
    /// Whether a file is already there and gets replaced.
    pub overwrite: bool,
}

impl From<SyncAction> for Write {
    fn from(action: SyncAction) -> Self {
        Self {
            kind: match action.kind.as_str() {
                "skill" => Kind::Skill,
                "mcp" => Kind::Server,
                _ => Kind::Unknown,
            },
            item: action.item,
            agent: action.provider,
            target: action.target,
            overwrite: action.overwrite,
        }
    }
}

#[derive(Default)]
pub struct State {
    /// The plan with nothing left out.
    pub inventory: Fetched<SyncPlan>,
    /// What the current choice would write.
    pub preview: Fetched<Vec<Write>>,
    /// Everything starts chosen, so the state is what was unticked. Skills
    /// installed after the dialog opened are then chosen too.
    pub left_out: BTreeSet<Item>,
    pub agents_left_out: BTreeSet<String>,
    pub apply: AsyncAction,
    /// The choice changed while a preview was being read: read it again.
    stale: bool,
}

impl State {
    #[must_use]
    pub fn is_chosen(&self, choice: &Choice) -> bool {
        match choice {
            Choice::Item(item) => !self.left_out.contains(item),
            Choice::Agent(agent) => !self.agents_left_out.contains(agent),
        }
    }

    /// What to ask the daemon for, or `None` when the choice leaves
    /// nothing that could be written.
    #[must_use]
    pub fn selection(&self) -> Option<SyncSelection> {
        let Some(plan) = self.inventory.value() else {
            // Nothing to narrow yet: ask for everything.
            return Some(SyncSelection::default());
        };
        let chosen = |names: Vec<&String>, item: fn(String) -> Item| -> Vec<String> {
            names
                .into_iter()
                .filter(|name| !self.left_out.contains(&item(String::clone(name))))
                .cloned()
                .collect()
        };
        let skills = chosen(plan.skills.keys().collect(), Item::Skill);
        let servers = chosen(plan.mcp_servers.keys().collect(), Item::Server);
        let providers: Vec<String> = plan
            .providers
            .iter()
            .filter(|agent| !self.agents_left_out.contains(*agent))
            .cloned()
            .collect();
        if providers.is_empty() || (skills.is_empty() && servers.is_empty()) {
            return None;
        }
        Some(SyncSelection {
            skills: none_means_none(skills),
            mcp_servers: none_means_none(servers),
            providers,
        })
    }
}

/// The daemon reads an empty list as "all of them". When every skill is
/// unticked but a server is not, the list must still match nothing, so it
/// carries one name nothing can have: the empty one.
fn none_means_none(names: Vec<String>) -> Vec<String> {
    if names.is_empty() {
        vec![String::new()]
    } else {
        names
    }
}

fn request_plan(selection: SyncSelection) -> ArchcarRequest {
    ArchcarRequest::GetSyncPlan { selection }
}

fn decode_plan(response: ArchcarResponse) -> Result<SyncPlan, DaemonError> {
    expect_response!(response, ArchcarResponse::SyncPlan { plan } => plan)
}

/// Read the inventory. The skills card shows its size; the dialog lists it.
pub fn load(app: &mut AppState) {
    fetch(
        app,
        |app| &mut app.screens.host_setup.skills.sync.inventory,
        request_plan(SyncSelection::default()),
        decode_plan,
    );
}

/// Open the dialog with everything chosen.
pub fn open(app: &mut AppState) {
    let state = &mut app.screens.host_setup.skills.sync;
    state.left_out.clear();
    state.agents_left_out.clear();
    state.apply = AsyncAction::Idle;
    overlay::update(app, overlay::Msg::OpenDialog(DIALOG.to_owned()));
    load(app);
    refresh_preview(app);
}

/// Tick or untick one checkbox, then work out the plan again.
pub fn toggle(app: &mut AppState, choice: Choice) {
    let state = &mut app.screens.host_setup.skills.sync;
    match choice {
        Choice::Item(item) => flip(&mut state.left_out, item),
        Choice::Agent(agent) => flip(&mut state.agents_left_out, agent),
    }
    refresh_preview(app);
}

fn flip<T: Ord>(set: &mut BTreeSet<T>, value: T) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

/// Read what the current choice would write. One read at a time; a choice
/// made meanwhile is read as soon as the running one lands.
pub fn refresh_preview(app: &mut AppState) {
    let state = &mut app.screens.host_setup.skills.sync;
    let Some(selection) = state.selection() else {
        // Nothing can be written, which needs no daemon to say. A read
        // still in flight is for an older choice: mark it so its answer is
        // replaced when it lands.
        state.stale = state.preview.is_loading();
        state.preview.set(Vec::new());
        return;
    };
    if !state.preview.begin() {
        state.stale = true;
        return;
    }
    app.daemon.request(request_plan(selection), |app, outcome| {
        let state = &mut app.screens.host_setup.skills.sync;
        state.preview.finish(
            outcome
                .and_then(decode_plan)
                .map(|plan| plan.actions.into_iter().map(Write::from).collect()),
        );
        if std::mem::take(&mut state.stale) {
            refresh_preview(app);
        }
    });
}

/// Write what the preview shows. A failure stays in the dialog, where the
/// choice that caused it still is.
pub fn apply(app: &mut AppState) {
    let state = &mut app.screens.host_setup.skills.sync;
    if state.apply.is_busy() {
        return;
    }
    let Some(selection) = state.selection() else {
        return;
    };
    state.apply = AsyncAction::Busy;
    app.daemon
        .request(ArchcarRequest::ApplySync { selection }, |app, outcome| {
            let outcome = outcome.and_then(
                |response| expect_response!(response, ArchcarResponse::SyncApplied { applied } => applied.len()),
            );
            let state = &mut app.screens.host_setup.skills.sync;
            match outcome {
                Ok(written) => {
                    state.apply = AsyncAction::Idle;
                    overlay::update(app, overlay::Msg::Close(DIALOG.to_owned()));
                    let message = match written {
                        0 => copy::ALREADY_IN_SYNC.to_owned(),
                        written => copy::synced(written),
                    };
                    overlay::toast(app, Toast::success(&message));
                    super::load(app);
                }
                Err(DaemonError::Superseded) => state.apply = AsyncAction::Idle,
                Err(error) => {
                    state.apply = AsyncAction::Failed(copy::sync_failed(&error.to_string()));
                    refresh_preview(app);
                }
            }
        });
}
