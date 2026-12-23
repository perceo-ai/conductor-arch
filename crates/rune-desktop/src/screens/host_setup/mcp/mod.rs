//! Archductor's own MCP server, offered to each agent on the machine.
//!
//! Registration goes through the agent's own command, so the entry sits in
//! that agent's configuration beside every other MCP server. This card
//! shows, per agent, whether it is there, and adds or removes it.

mod view;

#[cfg(test)]
pub(super) mod tests;

use std::collections::BTreeMap;

use archductor_core::archcar::protocol::{
    ArchcarRequest, ArchcarResponse, McpClientRegistration,
};

use super::fetched::{Fetched, fetch};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::host_setup::mcp as copy;
use crate::ui::AsyncAction;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;

pub use view::view;

/// Where one agent stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Registered,
    NotRegistered,
    /// The agent is not on this machine, so there is nothing to register with.
    NotInstalled,
}

/// One agent, as the daemon reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    /// The agent's key. Shown only through `providers::Names`.
    pub key: String,
    pub standing: Standing,
    /// What the agent's own command said, when it said anything.
    pub detail: String,
}

impl From<McpClientRegistration> for Client {
    fn from(client: McpClientRegistration) -> Self {
        Self {
            standing: match (client.installed, client.registered) {
                (false, _) => Standing::NotInstalled,
                (true, true) => Standing::Registered,
                (true, false) => Standing::NotRegistered,
            },
            key: client.client,
            detail: client.detail,
        }
    }
}

/// What an action applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    One(String),
    All,
}

#[derive(Default)]
pub struct State {
    pub clients: Fetched<Vec<Client>>,
    /// Where each agent's own action stands, by agent key.
    pub actions: BTreeMap<String, AsyncAction>,
    pub register_all: AsyncAction,
    pub remove_all: AsyncAction,
}

impl State {
    /// Where the action on one agent stands.
    #[must_use]
    pub fn action(&self, key: &str) -> &AsyncAction {
        const IDLE: &AsyncAction = &AsyncAction::Idle;
        self.actions.get(key).unwrap_or(IDLE)
    }

    /// Whether any action is running. One at a time: two writes to the
    /// same agent's configuration would race.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.register_all.is_busy()
            || self.remove_all.is_busy()
            || self.actions.values().any(AsyncAction::is_busy)
    }

    fn slot(&mut self, target: &Target, register: bool) -> &mut AsyncAction {
        match (target, register) {
            (Target::One(key), _) => self.actions.entry(key.clone()).or_default(),
            (Target::All, true) => &mut self.register_all,
            (Target::All, false) => &mut self.remove_all,
        }
    }
}

fn decode(response: ArchcarResponse) -> Result<Vec<Client>, DaemonError> {
    expect_response!(
        response,
        ArchcarResponse::McpRegistration { clients } => clients.into_iter().map(Client::from).collect()
    )
}

/// Read where each agent stands.
pub fn load(app: &mut AppState) {
    fetch(
        app,
        |app| &mut app.screens.host_setup.mcp.clients,
        ArchcarRequest::GetMcpRegistration,
        decode,
    );
}

/// Ask before removing: an agent in a session loses the tools at once.
pub fn ask_remove(app: &mut AppState, target: Target, opener: &str) {
    let message = match &target {
        Target::One(key) => copy::confirm_remove(&app.screens.host_setup.providers.display(key)),
        Target::All => copy::CONFIRM_REMOVE_ALL.to_owned(),
    };
    let prompt = Prompt::confirm(copy::CONFIRM_REMOVE_TITLE, &message, copy::REMOVE, move |app| {
        set(app, target.clone(), false);
    })
    .destructive()
    .opener(opener);
    overlay::ask(app, prompt);
}

/// Register or remove, for one agent or all of them.
pub fn set(app: &mut AppState, target: Target, register: bool) {
    let state = &mut app.screens.host_setup.mcp;
    if state.is_busy() {
        return;
    }
    *state.slot(&target, register) = AsyncAction::Busy;
    let clients = match &target {
        Target::One(key) => vec![key.clone()],
        // An empty list is how the daemon is asked for every agent.
        Target::All => Vec::new(),
    };
    let request = ArchcarRequest::SetMcpRegistration {
        register,
        clients,
        session_profile: true,
    };
    app.daemon.request(request, move |app, outcome| {
        let outcome = outcome.and_then(decode);
        let result = match &outcome {
            Ok(clients) => finished(app, &target, register, clients),
            Err(DaemonError::Superseded) => AsyncAction::Idle,
            Err(error) => AsyncAction::Failed(error.to_string()),
        };
        let state = &mut app.screens.host_setup.mcp;
        *state.slot(&target, register) = result;
        if let Ok(clients) = outcome {
            state.clients.set(clients);
        }
    });
}

/// What to say once the daemon answered. The answer lists every agent, so
/// one that did not end up as asked is named with what its command said.
fn finished(app: &AppState, target: &Target, register: bool, clients: &[Client]) -> AsyncAction {
    let names = &app.screens.host_setup.providers;
    let wanted = if register {
        Standing::Registered
    } else {
        Standing::NotRegistered
    };
    let failures: Vec<String> = clients
        .iter()
        .filter(|client| match target {
            Target::One(key) => client.key == *key,
            Target::All => true,
        })
        .filter(|client| client.standing != Standing::NotInstalled && client.standing != wanted)
        .map(|client| copy::did_not_take(&names.display(&client.key), &client.detail))
        .collect();
    if !failures.is_empty() {
        return AsyncAction::Failed(failures.join(&String::from(' ')));
    }
    AsyncAction::Done(match (target, register) {
        (Target::One(key), true) => copy::registered(&names.display(key)),
        (Target::One(key), false) => copy::removed(&names.display(key)),
        (Target::All, true) => copy::DONE_REGISTER_ALL.to_owned(),
        (Target::All, false) => copy::DONE_REMOVE_ALL.to_owned(),
    })
}
