//! The agents the connected machine offers, read from its registry.
//!
//! Electron hard-coded `"codex"` and `"claude"` in the background-task form
//! and started the default-agent picker on `"codex"` whatever the machine
//! had. Here every picker lists what `list_agent_providers` returns.

use archductor_core::archcar::protocol::{AgentProviderSummary, ArchcarRequest, ArchcarResponse};

use super::picker::Fetch;
use crate::daemon::DaemonError;
use crate::domain::models;
use crate::expect_response;
use crate::settings::ModelChoice;
use crate::state::AppState;

/// What `tier` says for an agent that runs with every feature. Any other
/// tier is drawn with a "reduced features" note.
const FULL_TIER: &str = "full";

/// One agent a person can pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// The key in the daemon's registry; what requests carry.
    pub key: String,
    pub name: String,
    /// Driven through a managed harness, so it has turns and can work
    /// unattended.
    pub managed: bool,
    /// Runs with fewer features than a fully supported agent.
    pub reduced: bool,
}

impl Agent {
    fn from_summary(summary: AgentProviderSummary) -> Option<Self> {
        summary.launchable.then(|| Self {
            reduced: summary.managed && summary.tier != FULL_TIER,
            key: summary.provider_key,
            name: summary.display_name,
            managed: summary.managed,
        })
    }
}

#[derive(Debug, Default)]
pub struct Agents {
    pub fetch: Fetch<Agent>,
}

impl Agents {
    /// Every agent a chat can start with.
    #[must_use]
    pub fn launchable(&self) -> &[Agent] {
        self.fetch.items()
    }

    /// The agents that can work unattended: background tasks and first
    /// messages need turns, which a plain terminal does not have.
    pub fn managed(&self) -> impl Iterator<Item = &Agent> {
        self.launchable().iter().filter(|agent| agent.managed)
    }

    #[must_use]
    pub fn named(&self, key: &str) -> Option<&Agent> {
        self.launchable().iter().find(|agent| agent.key == key)
    }

    /// The agent and model a form sends: the pair picked in it, else the
    /// agent this device's new chats use (or the first that can work
    /// unattended) with the model remembered for it, else that agent's own
    /// default. The model is `None` for an agent with no choice of model.
    #[must_use]
    pub fn chosen(
        &self,
        picked: Option<&str>,
        picked_model: Option<&str>,
        remembered: Option<&ModelChoice>,
    ) -> Option<(String, Option<String>)> {
        let agent = match picked {
            Some(picked) => self.managed().find(|agent| agent.key == picked),
            None => self.preferred(remembered.map(|choice| choice.agent.as_str())),
        }?;
        let model = picked_model
            .or_else(|| {
                remembered
                    .filter(|choice| choice.agent == agent.key)
                    .map(|choice| choice.model.as_str())
            })
            .map(str::to_owned)
            .or_else(|| models::default_model(&agent.key).map(|model| model.id.clone()));
        Some((agent.key.clone(), model))
    }

    /// The agent a form starts on: the one this device's new chats use when
    /// the machine offers it, otherwise the first managed one.
    #[must_use]
    pub fn preferred(&self, remembered: Option<&str>) -> Option<&Agent> {
        remembered
            .and_then(|key| self.managed().find(|agent| agent.key == key))
            .or_else(|| self.managed().next())
    }
}

/// Read the list, unless it is already here or on its way.
pub fn load(app: &mut AppState) {
    let agents = &mut app.screens.dialogs.agents;
    if matches!(agents.fetch, Fetch::Loading | Fetch::Ready(_)) {
        return;
    }
    agents.fetch = Fetch::Loading;
    app.daemon
        .clone()
        .request(ArchcarRequest::ListAgentProviders, |app, response| {
            let listed = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::AgentProviders { providers } => providers)
            });
            app.screens.dialogs.agents.fetch = match listed {
                Ok(providers) => Fetch::Ready(
                    providers
                        .into_iter()
                        .filter_map(Agent::from_summary)
                        .collect(),
                ),
                // The machine changed; the new one's list is read on demand.
                Err(DaemonError::Superseded) => Fetch::Idle,
                Err(error) => Fetch::Failed(error.to_string()),
            };
        });
}
