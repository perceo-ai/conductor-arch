//! The Appearance section: theme, accent, density, the sixteen colors a
//! person may set, fonts and the terminal's scrollback.
//!
//! The look is kept by this computer's daemon, in `[customization.view]` of
//! the shared settings file, whichever machine is selected
//! (`daemon::inventory::ask_look_owner`). The CLI and the previous app read
//! the same keys.
//!
//! Edits stay on the page until Save, and the app is drawn in them
//! meanwhile: a preview. Discard, or leaving Settings, puts the saved look
//! back. Saving reads the file again and changes only the edited keys
//! (`draft`), so comments, other settings and a change made elsewhere in the
//! meantime are kept.

mod daemon;
mod draft;
mod table;
mod view;

use rune::TextEdit;

use super::search::Entry;
use super::{Loaded, Section};
use crate::settings::{Appearance, SettingKey, SettingValue, SettingsSource, Stored};
use crate::state::{AppState, Route};
use crate::strings::appearance as copy;
use crate::theme::{Accent, AccentChoice, Density, ModePreference};
use crate::ui::overlay;
use crate::ui::toast::Toast;

pub use draft::{Draft, Saved};
pub use table::{ACCENT_ROW, CUSTOM_ACCENT_ROW, DENSITY_ROW, THEME_ROW};
pub use view::view;

/// The settings file as it was read, and what it says about the look.
pub struct Ready {
    pub source: SettingsSource,
    pub saved: Saved,
}

/// The look on screen while it is the draft's, with the changes it was
/// worked out from.
struct Preview {
    writes: Vec<(SettingKey, Stored)>,
    look: Option<Appearance>,
}

#[derive(Default)]
pub struct State {
    pub loaded: Loaded<Ready>,
    pub draft: Draft,
    pub saving: bool,
    preview: Option<Preview>,
}

impl State {
    /// How many rows differ from what is saved.
    #[must_use]
    pub fn changed(&self) -> usize {
        match &self.loaded {
            Loaded::Ready(ready) => self.draft.changes(&ready.saved).rows,
            Loaded::Loading | Loaded::Failed(_) => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Reload,
    Mode(ModePreference),
    Density(Density),
    /// Choose a preset. A custom accent is dropped.
    Accent(Accent),
    /// Choose a color of the person's own, starting from the one on show.
    CustomAccent(String),
    /// Empty a field, so the built-in look applies again.
    Reset(&'static str),
    Save,
    Discard,
}

/// The rows search can find.
pub fn entries() -> Vec<Entry> {
    let row = |id, title, detail| Entry::row(Section::Appearance, id, title, detail);
    [
        row(THEME_ROW, copy::THEME, copy::THEME_DETAIL),
        row(ACCENT_ROW, copy::ACCENT, copy::ACCENT_DETAIL),
        row(DENSITY_ROW, copy::DENSITY, copy::DENSITY_DETAIL),
    ]
    .into_iter()
    .chain(table::FIELDS.iter().map(|field| row(field.id, field.title, field.detail)))
    .collect()
}

/// The screen is showing. Read the look, unless that would throw away what
/// the person has changed.
pub fn enter(app: &mut AppState) {
    let state = &app.screens.settings.appearance;
    if state.changed() == 0 && !state.saving {
        daemon::load(app);
    }
}

fn field<'a>(app: &'a mut AppState, id: &'static str) -> &'a mut TextEdit {
    app.screens
        .settings
        .appearance
        .draft
        .fields
        .entry(id)
        .or_insert_with(|| TextEdit::new(""))
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Reload => daemon::load(app),
        Msg::Mode(mode) => app.screens.settings.appearance.draft.mode = mode,
        Msg::Density(density) => app.screens.settings.appearance.draft.density = density,
        Msg::Accent(preset) => {
            app.screens.settings.appearance.draft.preset = preset;
            *field(app, CUSTOM_ACCENT_ROW) = TextEdit::new("");
        }
        Msg::CustomAccent(color) => {
            if !app.screens.settings.appearance.draft.has_custom_accent() {
                *field(app, CUSTOM_ACCENT_ROW) = TextEdit::new(color);
            }
        }
        Msg::Reset(id) => *field(app, id) = TextEdit::new(""),
        Msg::Discard => {
            let state = &mut app.screens.settings.appearance;
            if let Loaded::Ready(ready) = &state.loaded {
                state.draft = Draft::showing(&ready.saved);
            }
        }
        Msg::Save => {
            let state = &app.screens.settings.appearance;
            let Loaded::Ready(ready) = &state.loaded else {
                return;
            };
            let changes = state.draft.changes(&ready.saved);
            if changes.blocked {
                overlay::toast(app, Toast::warning(copy::FIX_FIRST));
            } else if !changes.writes.is_empty() && !state.saving {
                daemon::save(app, changes.writes);
            }
        }
    }
}

/// The next of system, dark and light, saved at once. This is the palette's
/// "Switch theme": it saves only the theme, not the page's draft.
pub fn next_theme(app: &mut AppState) {
    let modes = ModePreference::ALL;
    let at = modes
        .iter()
        .position(|mode| *mode == app.appearance.mode)
        .unwrap_or(0);
    let Some(next) = modes.get((at + 1) % modes.len()) else {
        return;
    };
    save_now(app, vec![(table::THEME, named(next.name()))]);
}

/// The preset after the one in use, saved at once; the first preset when
/// the accent is a color of the person's own, which is dropped as choosing
/// a preset on the page drops it.
pub fn next_accent(app: &mut AppState) {
    let presets = Accent::ALL;
    let at = match app.appearance.accent {
        AccentChoice::Preset(preset) => presets.iter().position(|each| *each == preset),
        AccentChoice::Custom(_) => None,
    };
    let next = presets.get(at.map_or(0, |at| (at + 1) % presets.len()));
    let custom = table::FIELDS.iter().find(|field| field.id == CUSTOM_ACCENT_ROW);
    let (Some(next), Some(custom)) = (next, custom) else {
        return;
    };
    let writes = vec![
        (table::ACCENT, named(next.name())),
        (custom.key, Stored::Unset),
    ];
    save_now(app, writes);
}

fn named(name: &str) -> Stored {
    Stored::Value(SettingValue::Text(name.to_owned()))
}

/// Save `writes` alone, leaving the draft unsaved. One save at a time, as
/// on the page. Edits on the page that `writes` does not cover are kept
/// when the page takes up what was saved (`Draft::rebased`).
fn save_now(app: &mut AppState, writes: Vec<(SettingKey, Stored)>) {
    if !app.screens.settings.appearance.saving {
        daemon::save(app, writes);
    }
}

/// Keep the look on screen in step with the page: the draft while Settings
/// is showing and something is changed, the saved look otherwise. Runs at
/// the start of every frame; returns whether the look changed.
pub fn tick(app: &mut AppState) -> bool {
    let state = &app.screens.settings.appearance;
    let writes = match &state.loaded {
        Loaded::Ready(ready) if matches!(app.nav.current(), Route::Settings) => {
            state.draft.changes(&ready.saved).writes
        }
        _ => Vec::new(),
    };
    if writes.is_empty() {
        // The preview is over: put back the look last read from the daemon.
        if app.screens.settings.appearance.preview.take().is_none() {
            return false;
        }
        return show(app, app.prefs.last_appearance.clone().unwrap_or_default());
    }
    let fresh = match (&state.preview, &state.loaded) {
        (Some(preview), _) if preview.writes == writes => None,
        (_, Loaded::Ready(ready)) => Some(draft::preview(&ready.source, &writes)),
        _ => return false,
    };
    let state = &mut app.screens.settings.appearance;
    if let Some(look) = fresh {
        state.preview = Some(Preview { writes, look });
    }
    // A read of the inventory in the meantime drew the saved look again.
    match state.preview.as_ref().and_then(|preview| preview.look.clone()) {
        Some(look) => show(app, look),
        None => false,
    }
}

/// Draw the app in `look`. Returns whether that is a change.
fn show(app: &mut AppState, look: Appearance) -> bool {
    if app.appearance == look {
        return false;
    }
    app.appearance = look;
    true
}

/// What was just saved is the look now: it is drawn, and remembered for the
/// next launch, without waiting for the daemon to be read again.
fn adopt(app: &mut AppState, look: Appearance) {
    app.screens.settings.appearance.preview = None;
    app.prefs.last_appearance = Some(look.clone());
    app.appearance = look;
    crate::update::save_prefs(app);
}
