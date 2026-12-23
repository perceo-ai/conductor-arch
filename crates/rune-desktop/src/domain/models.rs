//! The models each agent offers, with the names people read.
//!
//! One source: `model-corpus.json` at the repository root, the same file the
//! CLI, the daemon's notifications and the phone app are generated from. It is
//! compiled in and read once, so a model added there appears here with its
//! proper name and nothing is typed twice.
//!
//! The daemon's agent registry lists agents but not their models (see
//! `docs/rune/CLEANUP.md`, "Model catalogue"). When it does, this module
//! reads that instead and the compiled-in copy goes away.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

const CORPUS: &str = include_str!("../../../../model-corpus.json");

/// One model an agent can run.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Model {
    /// What the agent's own tool calls it.
    pub id: String,
    /// What people read.
    pub label: String,
}

#[derive(Debug, Default, Deserialize)]
struct Offer {
    #[serde(default)]
    default: Option<String>,
    #[serde(default)]
    models: Vec<Model>,
}

#[derive(Debug, Default, Deserialize)]
struct Corpus {
    #[serde(default)]
    providers: BTreeMap<String, Offer>,
}

fn corpus() -> &'static Corpus {
    static READ: OnceLock<Corpus> = OnceLock::new();
    // The file is checked by `tests::the_catalogue_matches_core`; a copy
    // that somehow did not parse offers no models rather than stopping the
    // app.
    READ.get_or_init(|| serde_json::from_str(CORPUS).unwrap_or_default())
}

/// The models `agent` offers, in the order pickers show them. Empty for an
/// agent that has no model choice, such as a shell.
#[must_use]
pub fn models(agent: &str) -> &'static [Model] {
    corpus()
        .providers
        .get(agent)
        .map(|offer| offer.models.as_slice())
        .unwrap_or_default()
}

/// The model a new chat with `agent` starts on when nobody chose one.
#[must_use]
pub fn default_model(agent: &str) -> Option<&'static Model> {
    let offer = corpus().providers.get(agent)?;
    let chosen = offer.default.as_deref()?;
    offer.models.iter().find(|model| model.id == chosen)
}

/// What to call `model` of `agent`. A model this build does not know is
/// shown by its id, which is still the right thing to recognise it by.
#[must_use]
pub fn label(agent: &str, model: &str) -> String {
    models(agent)
        .iter()
        .find(|known| known.id == model)
        .map_or_else(|| model.to_owned(), |known| known.label.clone())
}

#[cfg(test)]
mod tests {
    use archductor_core::model_registry::{
        CLAUDE_DEFAULT_MODEL, CLAUDE_PROVIDER, CODEX_DEFAULT_MODEL, CODEX_PROVIDER,
        model_choices_for_provider,
    };

    use super::{default_model, label, models};

    #[test]
    fn the_catalogue_matches_core() {
        for agent in [CODEX_PROVIDER, CLAUDE_PROVIDER] {
            let ids: Vec<&str> = models(agent)
                .iter()
                .map(|model| model.id.as_str())
                .collect();
            assert_eq!(ids, model_choices_for_provider(agent), "{agent}");
            assert!(models(agent).iter().all(|model| !model.label.is_empty()));
        }
        assert_eq!(
            default_model(CODEX_PROVIDER).map(|model| model.id.as_str()),
            Some(CODEX_DEFAULT_MODEL)
        );
        assert_eq!(
            default_model(CLAUDE_PROVIDER).map(|model| model.id.as_str()),
            Some(CLAUDE_DEFAULT_MODEL)
        );
    }

    #[test]
    fn an_agent_without_models_and_an_unknown_model_are_not_errors() {
        assert!(models("shell").is_empty());
        assert!(models("an agent from a newer build").is_empty());
        assert!(default_model("shell").is_none());
        assert_eq!(label("claude", "claude-next-9"), "claude-next-9");
        assert_ne!(label("claude", CLAUDE_DEFAULT_MODEL), CLAUDE_DEFAULT_MODEL);
    }
}
