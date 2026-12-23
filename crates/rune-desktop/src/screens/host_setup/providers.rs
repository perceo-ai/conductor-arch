//! Agent names. The daemon identifies an agent by a key (`claude`); people
//! know it by a name (Claude). This is the one place the key becomes the
//! name, so no card shows a key.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::fetched::{Fetched, fetch};
use crate::expect_response;
use crate::state::AppState;
use crate::strings::host_setup as copy;

/// The agents the connected machine knows, as `(key, name)`.
#[derive(Debug, Default)]
pub struct Names {
    known: Fetched<Vec<(String, String)>>,
}

impl Names {
    /// The name to show for `key`. Before the list has loaded, and for an
    /// agent the machine does not list, the key is shown with a capital: an
    /// honest fallback, not a guess at a product name.
    #[must_use]
    pub fn display(&self, key: &str) -> String {
        let listed = self.known.value().and_then(|known| {
            known
                .iter()
                .find(|(candidate, _)| candidate == key)
                .map(|(_, name)| name.clone())
        });
        listed.unwrap_or_else(|| {
            let mut letters = key.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        })
    }

    /// Several names as a list: "Claude, Codex".
    #[must_use]
    pub fn display_all(&self, keys: &[String]) -> String {
        let names: Vec<String> = keys.iter().map(|key| self.display(key)).collect();
        copy::names(&names)
    }
}

/// Read the agent list once. It changes only when the machine does, and a
/// machine switch starts this screen's state again.
pub fn load(app: &mut AppState) {
    if !app.screens.host_setup.providers.known.is_untouched() {
        return;
    }
    fetch(
        app,
        |app| &mut app.screens.host_setup.providers.known,
        ArchcarRequest::ListAgentProviders,
        |response| {
            expect_response!(
                response,
                ArchcarResponse::AgentProviders { providers } => providers
                    .into_iter()
                    .map(|provider| (provider.provider_key, provider.display_name))
                    .collect()
            )
        },
    );
}
