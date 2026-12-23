//! The General section: what a new chat starts with, sounds, and keyboard
//! shortcuts. All of it is remembered on this computer (`app.prefs`), not
//! by the daemon.

mod commands;
mod shortcuts;
mod view;

use std::collections::HashMap;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune_kit::ShortcutRecorderState;

use super::search::Entry;
use super::{Loaded, Section};
use crate::domain::models;
use crate::expect_response;
use crate::settings::{Keymap, ModelChoice};
use crate::state::AppState;
use crate::strings::settings::general as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;
use crate::update::save_prefs;

pub use view::view;

pub const AGENT_ROW: &str = "default-agent";
pub const MODEL_ROW: &str = "default-model";
pub const TURN_SOUND_ROW: &str = "turn-sound";
pub const QUIET_ROW: &str = "quiet-on-screen";

/// An agent a new chat can start with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub key: String,
    pub name: String,
}

pub struct State {
    /// The agents this machine can launch that have a model to choose.
    pub agents: Loaded<Vec<Agent>>,
    /// What each shortcut row's recorder shows, by command id.
    pub recorders: HashMap<&'static str, ShortcutRecorderState>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            agents: Loaded::Loading,
            recorders: shortcuts::recorders(&Keymap::default()),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Reload,
    PickAgent(String),
    PickModel(String),
    FlipTurnSound,
    FlipQuiet,
    ResetShortcut(&'static str),
    AskResetAll,
    ResetAll,
}

/// The rows search can find.
pub fn entries() -> Vec<Entry> {
    let row = |id, title, detail| Entry::row(Section::General, id, title, detail);
    let mut entries = vec![
        row(AGENT_ROW, copy::AGENT, copy::AGENT_DETAIL),
        row(MODEL_ROW, copy::MODEL, copy::MODEL_DETAIL),
        row(TURN_SOUND_ROW, copy::TURN_SOUND, copy::TURN_SOUND_DETAIL),
        row(QUIET_ROW, copy::QUIET, copy::QUIET_DETAIL),
    ];
    entries.extend(
        commands::COMMANDS
            .iter()
            .map(|command| row(command.id, command.label, copy::KEYBOARD)),
    );
    entries
}

/// Ask the daemon which agents this machine has, and show the shortcuts as
/// they are saved.
pub fn load(app: &mut AppState) {
    let state = &mut app.screens.settings.general;
    state.recorders = shortcuts::recorders(&app.prefs.keymap);
    if !matches!(state.agents, Loaded::Ready(_)) {
        state.agents = Loaded::Loading;
    }
    app.daemon
        .clone()
        .request(ArchcarRequest::ListAgentProviders, |app, response| {
            let agents = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::AgentProviders { providers } => providers)
            });
            app.screens.settings.general.agents = match agents {
                Ok(providers) => Loaded::Ready(
                    providers
                        .into_iter()
                        .filter(|provider| {
                            provider.launchable && !models::models(&provider.provider_key).is_empty()
                        })
                        .map(|provider| Agent {
                            key: provider.provider_key,
                            name: provider.display_name,
                        })
                        .collect(),
                ),
                Err(error) => Loaded::Failed(error.to_string()),
            };
        });
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Reload => load(app),
        Msg::PickAgent(agent) => {
            if let Some(model) = models::default_model(&agent) {
                app.prefs.chat.default_model = Some(ModelChoice {
                    agent,
                    model: model.id.clone(),
                });
                save_prefs(app);
            }
        }
        Msg::PickModel(model) => {
            if let Some(choice) = &mut app.prefs.chat.default_model {
                choice.model = model;
                save_prefs(app);
            }
        }
        Msg::FlipTurnSound => {
            app.prefs.sounds.turn_finished = !app.prefs.sounds.turn_finished;
            save_prefs(app);
        }
        Msg::FlipQuiet => {
            app.prefs.sounds.quiet_when_viewing = !app.prefs.sounds.quiet_when_viewing;
            save_prefs(app);
        }
        Msg::ResetShortcut(id) => shortcuts::reset(app, id),
        Msg::AskResetAll => overlay::ask(
            app,
            Prompt::confirm(
                copy::RESET_ALL_TITLE,
                copy::RESET_ALL_MESSAGE,
                copy::RESET_ALL_CONFIRM,
                |app| update(app, Msg::ResetAll),
            )
            .destructive()
            .opener("shortcuts-reset-all"),
        ),
        Msg::ResetAll => {
            app.prefs.keymap.reset_all();
            app.screens.settings.general.recorders = shortcuts::recorders(&app.prefs.keymap);
            save_prefs(app);
            overlay::toast(app, Toast::success(copy::SHORTCUTS_RESET));
        }
    }
}
