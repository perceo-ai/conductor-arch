//! The General section: what a new chat starts with, sounds, and keyboard
//! shortcuts, remembered on this computer (`app.prefs`), and what the
//! daemon remembers for its machine: whether chats continue after a usage
//! limit, and whether it is kept awake.

mod always_continue;
mod keep_awake;
mod shortcuts;
mod view;

use std::collections::HashMap;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune_kit::ShortcutRecorderState;

use super::search::Entry;
use super::{Loaded, Section};
use crate::domain::models;
use crate::expect_response;
use crate::commands::{COMMANDS, CommandId};
use crate::settings::{Keymap, ModelChoice};
use crate::state::AppState;
use crate::strings::settings::general as copy;
use crate::update::save_prefs;

pub use view::view;

pub const AGENT_ROW: &str = "default-agent";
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
    /// What each shortcut row's recorder shows.
    pub recorders: HashMap<CommandId, ShortcutRecorderState>,
    /// The last shortcut that was refused, and why.
    pub refusal: shortcuts::Refusal,
    pub always_continue: always_continue::State,
    pub keep_awake: keep_awake::State,
}

impl Default for State {
    fn default() -> Self {
        Self {
            agents: Loaded::Loading,
            recorders: shortcuts::recorders(&Keymap::default()),
            refusal: None,
            always_continue: always_continue::State::default(),
            keep_awake: keep_awake::State::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Reload,
    /// An agent and one of its models, picked together.
    Pick {
        agent: String,
        model: String,
    },
    FlipTurnSound,
    FlipQuiet,
    ReadAlwaysContinue,
    FlipAlwaysContinue,
    ReadKeepAwake,
    FlipKeepAwake,
}

/// The rows search can find.
pub fn entries() -> Vec<Entry> {
    let row = |id, title, detail| Entry::row(Section::General, id, title, detail);
    let mut entries = vec![
        row(AGENT_ROW, copy::AGENT, copy::AGENT_DETAIL),
        row(
            always_continue::ROW,
            copy::ALWAYS_CONTINUE,
            copy::ALWAYS_CONTINUE_DETAIL,
        ),
        row(TURN_SOUND_ROW, copy::TURN_SOUND, copy::TURN_SOUND_DETAIL),
        row(QUIET_ROW, copy::QUIET, copy::QUIET_DETAIL),
        row(keep_awake::ROW, copy::KEEP_AWAKE, copy::KEEP_AWAKE_DETAIL),
    ];
    entries.extend(
        COMMANDS
            .iter()
            .map(|command| row(command.id.id(), command.label, copy::KEYBOARD)),
    );
    entries
}

/// Ask the daemon which agents this machine has, whether chats continue by
/// themselves and whether it is kept awake, and show the shortcuts as they
/// are saved.
pub fn load(app: &mut AppState) {
    always_continue::load(app);
    keep_awake::load(app);
    let state = &mut app.screens.settings.general;
    state.recorders = shortcuts::recorders(&app.prefs.keymap);
    state.refusal = None;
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
        Msg::Pick { agent, model } => {
            app.prefs.chat.default_model = Some(ModelChoice { agent, model });
            save_prefs(app);
        }
        Msg::FlipTurnSound => {
            app.prefs.sounds.turn_finished = !app.prefs.sounds.turn_finished;
            save_prefs(app);
        }
        Msg::FlipQuiet => {
            app.prefs.sounds.quiet_when_viewing = !app.prefs.sounds.quiet_when_viewing;
            save_prefs(app);
        }
        Msg::ReadAlwaysContinue => always_continue::load(app),
        Msg::FlipAlwaysContinue => always_continue::flip(app),
        Msg::ReadKeepAwake => keep_awake::load(app),
        Msg::FlipKeepAwake => keep_awake::flip(app),
    }
}
