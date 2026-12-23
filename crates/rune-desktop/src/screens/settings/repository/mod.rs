//! The Repository behavior section: prompts, commands, workspace defaults
//! and git behavior, kept by the daemon as layered TOML.
//!
//! There are three layers. "Every repository" is the fallback. A repository
//! can set its own in two places: shared (saved in the repository, for
//! everyone) and local (this machine only, and it wins). The page edits one
//! layer at a time and says, row by row, where the value in force comes
//! from.
//!
//! Edits are kept on the page until Save. Saving reads the layer again and
//! changes only the keys that were edited (`draft::apply`), so a change
//! made elsewhere in the meantime, comments, and settings this page does
//! not know are all kept.

mod daemon;
mod draft;
mod table;
mod view;

use rune::TextEdit;

use super::search::Entry;
use super::{Loaded, Section};
use crate::settings::Stored;
use crate::state::AppState;
use crate::strings::settings::repository as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;

pub use draft::{Edits, Sources, apply};
pub use view::view;

pub const PACK_ROW: &str = "prompt-pack";
/// The key of the scope picker.
pub const SCOPE_KEY: &str = "repository-scope";
/// Its button, which confirmations return focus to.
const SCOPE_TRIGGER: &str = "repository-scope-trigger";

/// Whose settings are being edited.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Scope {
    /// The fallback for every repository.
    #[default]
    Global,
    /// One repository, by name.
    Repository(String),
}

/// Which of a repository's two layers is being edited.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Layer {
    /// Saved in the repository, for everyone who works on it.
    #[default]
    Shared,
    /// This machine only.
    Local,
}

impl Layer {
    pub const ALL: [Self; 2] = [Self::Shared, Self::Local];

    /// What the daemon calls it.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Shared => "repository",
            Self::Local => "local",
        }
    }
}

/// The scope and layer on the page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Target {
    pub scope: Scope,
    /// Ignored for [`Scope::Global`], which has one layer.
    pub layer: Layer,
}

impl Target {
    #[must_use]
    pub fn repository(&self) -> Option<&str> {
        match &self.scope {
            Scope::Global => None,
            Scope::Repository(name) => Some(name),
        }
    }
}

/// A repository's prompt packs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Packs {
    pub names: Vec<String>,
    pub active: Option<String>,
}

#[derive(Default)]
pub struct State {
    pub target: Target,
    pub sources: Loaded<Sources>,
    pub edits: Edits,
    pub packs: Packs,
    pub saving: bool,
}

impl State {
    /// How many rows differ from what is saved.
    #[must_use]
    pub fn changed(&self) -> usize {
        match &self.sources {
            Loaded::Ready(sources) => self.edits.changed(&sources.here),
            Loaded::Loading | Loaded::Failed(_) => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Reload,
    /// Choose a scope or layer. Asks first when there are unsaved changes.
    Choose(Target),
    /// Change scope or layer now, dropping unsaved changes.
    Switch(Target),
    /// Set a choice or switch row.
    Pick(&'static str, Stored),
    /// Stop setting a row in this layer.
    Clear(&'static str),
    Save,
    Discard,
    PickPack(String),
}

/// The rows search can find.
pub fn entries() -> Vec<Entry> {
    let pack = Entry::row(Section::Repository, PACK_ROW, copy::ACTIVE_PACK, copy::ACTIVE_PACK_DETAIL);
    table::ROWS
        .iter()
        .map(|row| Entry::row(Section::Repository, row.id, row.title, row.detail))
        .chain([pack])
        .collect()
}

/// The screen is showing. Read the settings, unless that would throw away
/// what the person has typed.
pub fn enter(app: &mut AppState) {
    let state = &app.screens.settings.repository;
    if state.changed() == 0 && !state.saving {
        daemon::load(app);
    }
}

fn field<'a>(app: &'a mut AppState, id: &'static str) -> &'a mut TextEdit {
    app.screens
        .settings
        .repository
        .edits
        .fields
        .entry(id)
        .or_insert_with(|| TextEdit::new(""))
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Reload => daemon::load(app),
        Msg::Choose(target) => {
            let state = &app.screens.settings.repository;
            if target == state.target {
                return;
            }
            if state.changed() == 0 {
                return update(app, Msg::Switch(target));
            }
            overlay::ask(
                app,
                Prompt::confirm(
                    copy::DISCARD_TITLE,
                    copy::DISCARD_MESSAGE,
                    copy::DISCARD_CONFIRM,
                    move |app| update(app, Msg::Switch(target.clone())),
                )
                .destructive()
                .opener(SCOPE_TRIGGER),
            );
        }
        Msg::Switch(target) => {
            app.screens.settings.repository.target = target;
            daemon::load(app);
        }
        Msg::Pick(id, value) => {
            app.screens.settings.repository.edits.picks.insert(id, value);
        }
        Msg::Clear(id) => {
            let edits = &mut app.screens.settings.repository.edits;
            if let Some(field) = edits.fields.get_mut(id) {
                *field = TextEdit::new("");
            } else {
                edits.picks.insert(id, Stored::Unset);
            }
        }
        Msg::Discard => {
            let state = &mut app.screens.settings.repository;
            if let Loaded::Ready(sources) = &state.sources {
                state.edits = Edits::showing(&sources.here);
            }
        }
        Msg::Save => {
            let state = &app.screens.settings.repository;
            let Loaded::Ready(sources) = &state.sources else {
                return;
            };
            match state.edits.changes(&sources.here) {
                Some(changes) if !changes.is_empty() && !state.saving => daemon::save(app, changes),
                Some(_) => {}
                None => overlay::toast(app, Toast::warning(copy::FIX_FIRST)),
            }
        }
        Msg::PickPack(pack) => daemon::switch_pack(app, pack),
    }
}
