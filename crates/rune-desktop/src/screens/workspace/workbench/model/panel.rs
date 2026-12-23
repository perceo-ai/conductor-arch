//! The twelve panels a workbench can show, and what the layout needs to know
//! about each: its stored id, how its leaf is drawn, and how small it may get.
//! Titles, icons and bodies are the registry's (`workbench::registry`).

use super::limits;

/// One panel. The order here is the registry order: menus list panels in it,
/// and `hidden_json` is written in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PanelId {
    Chat,
    Pr,
    Summary,
    Files,
    Changes,
    Checks,
    Terminal,
    Todos,
    Checkpoints,
    Processes,
    Timeline,
    Context,
}

/// How a panel's own leaf is drawn when the panel is alone in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelKind {
    /// An ordinary panel under a tab.
    Tab,
    /// One row of chrome with no tab bar: the pull request bar.
    Strip,
    /// A console with no tab bar: the terminal.
    Dock,
}

impl PanelId {
    pub const ALL: [Self; 12] = [
        Self::Chat,
        Self::Pr,
        Self::Summary,
        Self::Files,
        Self::Changes,
        Self::Checks,
        Self::Terminal,
        Self::Todos,
        Self::Checkpoints,
        Self::Processes,
        Self::Timeline,
        Self::Context,
    ];

    /// The id stored in a preset. Shared with Electron: never rename one.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Pr => "pr",
            Self::Summary => "summary",
            Self::Files => "files",
            Self::Changes => "changes",
            Self::Checks => "checks",
            Self::Terminal => "terminal",
            Self::Todos => "todos",
            Self::Checkpoints => "checkpoints",
            Self::Processes => "processes",
            Self::Timeline => "timeline",
            Self::Context => "context",
        }
    }

    /// The panel a stored id names, or `None` for one this build has no
    /// panel for.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|panel| panel.id() == id)
    }

    #[must_use]
    pub const fn kind(self) -> PanelKind {
        match self {
            Self::Pr => PanelKind::Strip,
            Self::Terminal => PanelKind::Dock,
            _ => PanelKind::Tab,
        }
    }

    /// The narrowest this panel is still usable.
    #[must_use]
    pub const fn min_width(self) -> f32 {
        match self {
            Self::Chat => limits::CHAT_MIN_WIDTH,
            Self::Terminal => limits::TERMINAL_MIN,
            _ => limits::PANEL_MIN_WIDTH,
        }
    }

    /// The shortest this panel is still usable.
    #[must_use]
    pub const fn min_height(self) -> f32 {
        match self {
            Self::Chat => limits::CHAT_MIN_HEIGHT,
            Self::Terminal => limits::TERMINAL_MIN,
            Self::Pr => limits::STRIP_HEIGHT,
            _ => limits::PANEL_MIN_HEIGHT,
        }
    }
}
