//! The settings screen: a list of sections, a search over every row, and
//! the section that is open.
//!
//! General, Repository behavior and Advanced are built here, Appearance in
//! `appearance` and Machines in `machines`. Agents, Usage, the lower half
//! of Machines and the machine's update card under Advanced are host
//! setup's cards (`screens::host_setup`): this screen draws them, and asks
//! host setup to read what they show whenever one of those sections opens.
//!
//! A row is drawn by [`row::SettingRow`], so every section's rows look and
//! read the same; `search::index` lists them, so a new row is found by
//! search once it is added there.

mod advanced;
mod appearance;
/// The two changes to the look that are commands, for the palette.
pub use appearance::{next_accent, next_theme};
mod general;
pub mod machines;
mod repository;
pub mod row;
mod search;
mod view;

use rune::{Cx, El, Icon, TextEdit, Tx};

use crate::commands::CommandId;
use crate::screens::{Screen, host_setup};
use crate::state::{AppState, Route};
use crate::strings::settings as copy;
use crate::ui::{Ui, icons};

/// The sections, in the order the list shows them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    General,
    Appearance,
    Machines,
    Agents,
    Usage,
    Repository,
    Advanced,
}

impl Section {
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Appearance,
        Self::Machines,
        Self::Agents,
        Self::Usage,
        Self::Repository,
        Self::Advanced,
    ];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::General => copy::GENERAL,
            Self::Appearance => copy::APPEARANCE,
            Self::Machines => copy::MACHINES,
            Self::Agents => copy::AGENTS,
            Self::Usage => copy::USAGE,
            Self::Repository => copy::REPOSITORY,
            Self::Advanced => copy::ADVANCED,
        }
    }

    #[must_use]
    pub const fn icon(self) -> &'static Icon {
        match self {
            Self::General => &icons::SETTINGS,
            Self::Appearance => &icons::MONITOR,
            Self::Machines => &icons::CLOUD,
            Self::Agents => &icons::BRAIN,
            Self::Usage => &icons::GAUGE,
            Self::Repository => &icons::FOLDER,
            Self::Advanced => &icons::WRENCH,
        }
    }

    /// Which of host setup's cards this section shows, if any.
    #[must_use]
    pub const fn host(self) -> Option<host_setup::Section> {
        match self {
            Self::Machines => Some(host_setup::Section::Machine),
            Self::Agents => Some(host_setup::Section::Agents),
            Self::Usage => Some(host_setup::Section::Usage),
            Self::General | Self::Appearance | Self::Repository | Self::Advanced => None,
        }
    }

    /// The key of this section's row in the list.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::General => "settings-section-general",
            Self::Appearance => "settings-section-appearance",
            Self::Machines => "settings-section-machines",
            Self::Agents => "settings-section-agents",
            Self::Usage => "settings-section-usage",
            Self::Repository => "settings-section-repository",
            Self::Advanced => "settings-section-advanced",
        }
    }
}

/// Something the screen asked the daemon for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Loaded<T> {
    #[default]
    Loading,
    Ready(T),
    /// Why it could not be read, written for people.
    Failed(String),
}

pub struct State {
    pub section: Section,
    pub search: TextEdit,
    /// The row a search result led to. It is marked until another section
    /// is opened.
    pub found: Option<&'static str>,
    pub general: general::State,
    pub repository: repository::State,
    pub advanced: advanced::State,
    pub appearance: appearance::State,
    pub machines: machines::State,
}

impl Default for State {
    fn default() -> Self {
        Self {
            section: Section::default(),
            search: TextEdit::new(""),
            found: None,
            general: general::State::default(),
            repository: repository::State::default(),
            advanced: advanced::State::default(),
            appearance: appearance::State::default(),
            machines: machines::State::default(),
        }
    }
}

/// Something that happened on the settings screen.
#[derive(Debug, Clone)]
pub enum Msg {
    Show(Section),
    /// Open a search result: its section, and its row when it is one.
    Jump(Section, Option<&'static str>),
    ClearSearch,
    General(general::Msg),
    Repository(repository::Msg),
    Advanced(advanced::Msg),
    Appearance(appearance::Msg),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show(section) => {
            let state = &mut app.screens.settings;
            state.section = section;
            state.found = None;
            load_host(app);
        }
        Msg::Jump(section, row) => {
            let state = &mut app.screens.settings;
            state.section = section;
            state.found = row;
            state.search = TextEdit::new("");
            load_host(app);
        }
        Msg::ClearSearch => app.screens.settings.search = TextEdit::new(""),
        Msg::General(msg) => general::update(app, msg),
        Msg::Repository(msg) => repository::update(app, msg),
        Msg::Advanced(msg) => advanced::update(app, msg),
        Msg::Appearance(msg) => appearance::update(app, msg),
    }
}

/// Read what the open section's host setup cards show, when it has any.
fn load_host(app: &mut AppState) {
    let section = app.screens.settings.section;
    if let Some(cards) = section.host() {
        host_setup::show(app, cards);
    }
    // The machine's update card is under Advanced.
    if section == Section::Advanced {
        host_setup::daemon_update::load(app);
        advanced::disk::load(app);
    }
}

/// A handler that sends `msg`.
fn send(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    move |app| update(app, msg.clone())
}

/// A handler that opens a search result and brings its row into view.
fn jump(section: Section, row: Option<&'static str>) -> impl Fn(&mut AppState, &mut Tx) + 'static {
    move |app, tx| {
        update(app, Msg::Jump(section, row));
        if let Some(row) = row {
            tx.scroll_into_view(row::key(row));
        }
    }
}

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Settings)
    }

    fn title(_: &AppState) -> String {
        copy::TITLE.to_owned()
    }

    fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, cx, ui)
    }

    fn on_enter(app: &mut AppState) {
        general::load(app);
        repository::enter(app);
        appearance::enter(app);
        machines::update(app, machines::Msg::Load);
        load_host(app);
    }

    /// Save, while the section on show has changes to save.
    fn can_run(app: &AppState, command: CommandId) -> bool {
        let state = &app.screens.settings;
        command == CommandId::SaveFile
            && match state.section {
                Section::Repository => state.repository.changed() > 0,
                Section::Appearance => state.appearance.changed() > 0,
                _ => false,
            }
    }

    fn run_command(app: &mut AppState, command: CommandId, _: &mut Tx) {
        if command != CommandId::SaveFile {
            return;
        }
        match app.screens.settings.section {
            Section::Appearance => update(app, Msg::Appearance(appearance::Msg::Save)),
            _ => update(app, Msg::Repository(repository::Msg::Save)),
        }
    }

    /// The Appearance section previews its changes in the whole app.
    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        advanced::disk::tick(app, now, tx);
        appearance::tick(app)
    }

    fn on_resync(app: &mut AppState) {
        if matches!(app.nav.current(), Route::Settings) {
            general::load(app);
            machines::update(app, machines::Msg::Load);
            load_host(app);
        }
    }
}

#[cfg(test)]
mod tests;
