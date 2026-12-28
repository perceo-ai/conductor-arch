//! Host setup: everything that gets a machine ready to run agents and keeps
//! it that way. The background service, updating the daemon, pairing a
//! phone, registering Archductor's tools with each agent, skills, the
//! readiness checks with the setup gate, and how much of each agent's plan
//! is used.
//!
//! Each of those is one folder here with the same shape: `State`, `load`,
//! and `view` drawing one card. Nothing in a card knows where it is drawn.
//! The settings screen is where a person finds them: it draws [`cards`]
//! under Machines, Agents and Usage, reads what they need with [`show`],
//! and lists them in its search through [`topics`]. [`Route::HostSetup`]
//! shows the same cards on a page of their own, for `--scene host-setup`
//! and the cards' tests; nothing in the app links to it.
//!
//! The setup gate is not part of the page. The shell draws it above every
//! screen through [`gate`], and [`poll`] runs the checks behind it.

mod card;
mod fetched;
mod listen;
mod providers;
mod secret;
mod view;

pub mod daemon_update;
pub mod mcp;
pub mod pairing;
pub mod readiness;
pub mod service;
pub mod skills;
pub mod usage;

#[cfg(test)]
pub mod tests;

use rune::{Cx, El, Tx};

pub use card::Card;
pub use view::cards;

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings::host_setup as copy;
use crate::ui::Ui;

/// The groups of cards, in tab order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    /// The machine itself: service, daemon version, phone pairing.
    #[default]
    Machine,
    /// The agents on it: readiness, tools, skills.
    Agents,
    Usage,
}

impl Section {
    pub const ALL: [Self; 3] = [Self::Machine, Self::Agents, Self::Usage];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Machine => copy::MACHINE,
            Self::Agents => copy::AGENTS,
            Self::Usage => copy::USAGE,
        }
    }

    /// What this section's cards are called and are for, in reading order:
    /// what a search over the settings looks through.
    #[must_use]
    pub const fn topics(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Machine => &[
                (copy::service::TITLE, copy::service::DETAIL),
                (copy::pairing::TITLE, copy::pairing::DETAIL),
            ],
            Self::Agents => &[
                (copy::readiness::TITLE, copy::readiness::DETAIL),
                (copy::mcp::TITLE, copy::mcp::DETAIL),
                (copy::skills::TITLE, copy::skills::DETAIL),
            ],
            Self::Usage => &[(copy::usage::TITLE, copy::usage::DETAIL)],
        }
    }

    /// What the machine's update card is called and is for. Settings draws
    /// that card under Advanced, apart from the rest of this section.
    pub const UPDATE_TOPIC: (&'static str, &'static str) =
        (copy::daemon_update::TITLE, copy::daemon_update::DETAIL);

    /// The key of this section's cards where the settings screen draws them.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Machine => "settings-host-machine",
            Self::Agents => "settings-host-agents",
            Self::Usage => "settings-host-usage",
        }
    }

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|section| *section == self)
            .unwrap_or(0)
    }
}

/// Everything this screen keeps. A machine switch replaces it whole, so no
/// card can show one machine's answer for another.
#[derive(Default)]
pub struct State {
    pub section: Section,
    pub providers: providers::Names,
    pub service: service::State,
    pub daemon_update: daemon_update::State,
    pub pairing: pairing::State,
    pub mcp: mcp::State,
    pub skills: skills::State,
    pub readiness: readiness::State,
    pub usage: usage::State,
}

/// Show a section and read what its cards need.
pub fn show(app: &mut AppState, section: Section) {
    app.screens.host_setup.section = section;
    load(app);
}

/// Read what this machine calls its agents, unless it is known.
pub fn load_providers(app: &mut AppState) {
    providers::load(app);
}

/// Read what [`limits`] shows, wherever it is drawn.
pub fn load_limits(app: &mut AppState) {
    providers::load(app);
    usage::load(app);
}

/// Have the machine ask each agent's service for its limits again.
pub fn refresh_limits(app: &mut AppState) {
    providers::load(app);
    usage::refresh(app);
}

/// The card of plan limits, for the usage page too.
pub fn limits(app: &AppState, ui: &mut Ui) -> El {
    usage::view(app, ui)
}

/// Read what the cards of the current section need.
pub fn load(app: &mut AppState) {
    providers::load(app);
    match app.screens.host_setup.section {
        Section::Machine => {
            service::load(app);
            daemon_update::load(app);
            pairing::load(app);
        }
        Section::Agents => {
            readiness::load(app);
            mcp::load(app);
            skills::load(app);
        }
        Section::Usage => load_limits(app),
    }
}

/// This screen's turn at the start of each frame: the readiness check behind the
/// setup gate, and the waits that follow an update or a permission change.
/// Returns whether anything a person can see changed.
fn poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let readiness = readiness::poll(app, clock, tx);
    let update = daemon_update::poll(app, clock, tx);
    readiness || update
}

/// Draw the setup gate above the page, when the machine is not ready.
pub fn gate(app: &AppState, ui: &mut Ui) {
    readiness::gate::draw(app, ui);
}

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::HostSetup)
    }

    fn title(_: &AppState) -> String {
        copy::TITLE.to_owned()
    }

    fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, cx, ui)
    }

    fn on_enter(app: &mut AppState) {
        load(app);
    }

    fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        poll(app, now, tx)
    }

    fn on_resync(app: &mut AppState) {
        if matches!(app.nav.current(), Route::HostSetup) {
            load(app);
        }
    }
}
