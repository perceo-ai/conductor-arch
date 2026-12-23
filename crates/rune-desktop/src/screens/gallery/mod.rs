//! The component gallery: every shared control from `ui`, on one screen,
//! wired the way a real screen wires it. It is how the kit is reviewed and
//! tested (`tests.rs` snapshots each page in dark and light), and a place to
//! copy from. It is not in the sidebar; open it with `--scene gallery`.

mod controls;
mod feedback;
mod icon_pages;
mod overlays;
mod view;

#[cfg(test)]
mod tests;

use std::collections::HashSet;

use rune::{Cx, El, TextEdit};

use crate::screens::Screen;
use crate::state::{AppState, Route};
use crate::strings::gallery as copy;
use crate::ui::{AsyncAction, Ui};

/// Sample data the examples show: a workspace name and its branch. These
/// stand in for what the daemon would send; they are not copy.
pub const SAMPLE_WORKSPACE: &str = "payments-retry";
pub const SAMPLE_BRANCH: &str = "pranav/payments-retry";

/// The gallery's pages, in tab order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Controls,
    Overlays,
    Feedback,
    Icons,
    FileIcons,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::Controls,
        Self::Overlays,
        Self::Feedback,
        Self::Icons,
        Self::FileIcons,
    ];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Controls => copy::CONTROLS,
            Self::Overlays => copy::OVERLAYS,
            Self::Feedback => copy::FEEDBACK,
            Self::Icons => copy::ICONS,
            Self::FileIcons => copy::FILE_ICONS,
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|page| *page == self).unwrap_or(0)
    }
}

/// One of the on/off examples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Toggle {
    WrapLines,
    LiveUpdates,
    Pinned,
    ShowHidden,
}

/// One of the long-running actions on the feedback page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Check,
    Sync,
    Install,
}

/// What the gallery's controls are set to.
pub struct State {
    pub page: Page,
    pub layout: usize,
    pub diff: usize,
    pub density: usize,
    pub model: Option<String>,
    pub branch: String,
    /// The on/off examples that are on.
    pub on: HashSet<Toggle>,
    pub split: f32,
    pub name: TextEdit,
    pub check: AsyncAction,
    pub sync: AsyncAction,
    pub install: AsyncAction,
    /// What the last control pressed did, shown at the foot of the page.
    pub last: Option<String>,
}

impl State {
    #[must_use]
    pub fn is_on(&self, toggle: Toggle) -> bool {
        self.on.contains(&toggle)
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            page: Page::default(),
            layout: 0,
            diff: 0,
            density: 0,
            model: None,
            branch: "main".to_owned(),
            on: HashSet::from([Toggle::WrapLines, Toggle::LiveUpdates]),
            split: 0.4,
            name: TextEdit::new(""),
            check: AsyncAction::Idle,
            sync: AsyncAction::Failed(copy::SYNC_FAILED.to_owned()),
            install: AsyncAction::Busy,
            last: None,
        }
    }
}

/// Something that happened in the gallery.
#[derive(Debug, Clone)]
pub enum Msg {
    Show(Page),
    Layout(usize),
    Diff(usize),
    Density(usize),
    Model(String),
    Branch(String),
    Flip(Toggle),
    Split(f32),
    /// Start a job, or finish one that is running.
    Advance(Job),
    /// Record what a control did.
    Did(String),
}

pub fn update(app: &mut AppState, msg: Msg) {
    let state = &mut app.screens.gallery;
    match msg {
        Msg::Show(page) => state.page = page,
        Msg::Layout(index) => state.layout = index,
        Msg::Diff(index) => state.diff = index,
        Msg::Density(index) => state.density = index,
        Msg::Model(id) => state.model = Some(id),
        Msg::Branch(id) => state.branch = id,
        Msg::Flip(toggle) => {
            if !state.on.remove(&toggle) {
                state.on.insert(toggle);
            }
        }
        Msg::Split(ratio) => state.split = ratio,
        Msg::Advance(job) => {
            let slot = match job {
                Job::Check => &mut state.check,
                Job::Sync => &mut state.sync,
                Job::Install => &mut state.install,
            };
            *slot = if slot.is_busy() {
                AsyncAction::Done(copy::UP_TO_DATE.to_owned())
            } else {
                AsyncAction::Busy
            };
        }
        Msg::Did(what) => state.last = Some(what),
    }
}

/// A handler that sends `msg`.
fn send(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    move |app| update(app, msg.clone())
}

/// A handler that records `what` as the last thing done.
fn did(what: &str) -> impl Fn(&mut AppState) + Clone + 'static {
    send(Msg::Did(copy::chose(what)))
}

pub struct Registration;

impl Screen for Registration {
    type State = State;

    fn handles(route: &Route) -> bool {
        matches!(route, Route::Gallery)
    }

    fn title(_: &AppState) -> String {
        copy::TITLE.to_owned()
    }

    fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
        view::view(app, cx, ui)
    }
}
