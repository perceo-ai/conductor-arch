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

/// What to call `model` of `agent`: the one place a model's id becomes a
/// name. A model in the catalogue has its catalogue name. One this build
/// does not know, such as a model newer than the build, is named from its
/// id by [`readable`], never shown as the raw id.
#[must_use]
pub fn label(agent: &str, model: &str) -> String {
    models(agent)
        .iter()
        .find(|known| known.id == model)
        .map_or_else(|| readable(model), |known| known.label.clone())
}

/// What to call `model` when it is not said whose it is: the catalogue
/// knows.
#[must_use]
pub fn name(model: &str) -> String {
    corpus()
        .providers
        .values()
        .flat_map(|offer| &offer.models)
        .find(|known| known.id == model)
        .map_or_else(|| readable(model), |known| known.label.clone())
}

/// A name made from a model id nobody named: `claude-fable-5-2` is
/// "Claude Fable 5.2" and `claude-opus-6[1m]` is "Claude Opus 6 1M".
///
/// The words are the catalogue's own rule (the fallback of `modelLabel` in
/// the Electron app and of the daemon's notifications): split on `-` and
/// `_`, capitalise, "GPT" in capitals, `[1m]` as "1M". One step more: a
/// version written as two short numbers is joined with a point, as every
/// catalogue name writes it. A longer number, such as a date, stands
/// alone.
#[must_use]
pub fn readable(model: &str) -> String {
    let model = model.trim();
    let (base, long_context) = match model.strip_suffix("[1m]") {
        Some(base) => (base, true),
        None => (model, false),
    };
    let mut words: Vec<String> = Vec::new();
    let mut joined = false;
    for part in base.split(['-', '_']).filter(|part| !part.is_empty()) {
        let version = part.len() <= VERSION_DIGITS && part.bytes().all(|b| b.is_ascii_digit());
        match words.last_mut() {
            Some(last) if version && !joined && is_whole_number(last) => {
                last.push('.');
                last.push_str(part);
                joined = true;
            }
            _ => {
                words.push(word(part));
                joined = false;
            }
        }
    }
    if long_context {
        words.push("1M".to_owned());
    }
    if words.is_empty() {
        return model.to_owned();
    }
    words.join(" ")
}

/// The most digits a part of a version number has.
const VERSION_DIGITS: usize = 2;

fn is_whole_number(word: &str) -> bool {
    word.len() <= VERSION_DIGITS && word.bytes().all(|b| b.is_ascii_digit())
}

fn word(part: &str) -> String {
    if part.eq_ignore_ascii_case("gpt") {
        return "GPT".to_owned();
    }
    let mut letters = part.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use archductor_core::model_registry::{
        CLAUDE_DEFAULT_MODEL, CLAUDE_PROVIDER, CODEX_DEFAULT_MODEL, CODEX_PROVIDER,
        model_choices_for_provider,
    };

    use super::{default_model, label, models, readable};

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
        assert_eq!(models("shell"), []);
        assert_eq!(models("an agent from a newer build"), []);
        assert!(default_model("shell").is_none());
        assert_eq!(label("claude", "claude-next-9"), "Claude Next 9");
        assert_ne!(label("claude", CLAUDE_DEFAULT_MODEL), CLAUDE_DEFAULT_MODEL);
    }

    #[test]
    fn a_model_nobody_named_is_named_from_its_id() {
        for (id, name) in [
            ("claude-fable-5-2", "Claude Fable 5.2"),
            ("claude-opus-5-6", "Claude Opus 5.6"),
            ("claude-opus-6[1m]", "Claude Opus 6 1M"),
            ("claude-sonnet-4-7[1m]", "Claude Sonnet 4.7 1M"),
            ("claude-haiku-4-5-20251001", "Claude Haiku 4.5 20251001"),
            ("claude-3-5-sonnet", "Claude 3.5 Sonnet"),
            ("gpt-6.4-sol", "GPT 6.4 Sol"),
            ("GPT-6-mini", "GPT 6 Mini"),
            ("some_new-model", "Some New Model"),
            ("v-1-2-3", "V 1.2 3"),
            ("  ", ""),
        ] {
            assert_eq!(readable(id), name, "{id}");
        }
    }

    /// Whatever the catalogue names, the rule for an unnamed id would name
    /// the same way or the catalogue chose otherwise on purpose: the two
    /// never disagree about where a version's point goes.
    #[test]
    fn the_rule_agrees_with_the_catalogue_on_versions() {
        for agent in [CODEX_PROVIDER, CLAUDE_PROVIDER] {
            for model in models(agent) {
                let made = readable(&model.id);
                // The catalogue marks some models "1M" that their id does not.
                let named = model.label.trim_end_matches(" 1M");
                assert_eq!(made.trim_end_matches(" 1M"), named, "{}", model.id);
            }
        }
    }
}
