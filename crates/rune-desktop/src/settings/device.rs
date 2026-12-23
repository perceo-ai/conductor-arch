//! What this app remembers on this device: one document, typed, versioned.
//!
//! It replaces the six browser-storage keys of the Electron app. Those lived
//! in Chromium's storage, which this app cannot read, so nothing is imported:
//! a person moving from the Electron app starts with these defaults.
//! Everything the daemon stores (appearance, repositories, layouts) carries
//! over untouched.
//!
//! To remember something new, add a field with a default to the section it
//! belongs to. To change what an existing field means, bump
//! [`PREFS_VERSION`] and add a step in `migrate.rs`.

use serde::{Deserialize, Serialize};

use super::Appearance;
use super::keymap::Keymap;
use super::view::{DaemonView, DaemonViews};
use crate::daemon::DaemonId;
use crate::theme::size;

/// The shape of the document this build writes.
pub const PREFS_VERSION: u32 = 2;

/// Device-local preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DevicePrefs {
    pub version: u32,
    pub chat: ChatPrefs,
    pub sounds: SoundPrefs,
    pub keymap: Keymap,
    pub window: WindowPrefs,
    pub updates: UpdatePrefs,
    /// What is remembered per daemon. Read it with [`Self::view`].
    pub daemons: DaemonViews,
    /// The look as last read from Archductor's background service. Not a
    /// second home for it: only what the window opens in, so a light theme
    /// does not start with a dark frame while the service answers.
    pub last_appearance: Option<Appearance>,
}

impl Default for DevicePrefs {
    fn default() -> Self {
        Self {
            version: PREFS_VERSION,
            chat: ChatPrefs::default(),
            sounds: SoundPrefs::default(),
            keymap: Keymap::default(),
            window: WindowPrefs::default(),
            updates: UpdatePrefs::default(),
            daemons: DaemonViews::default(),
            last_appearance: None,
        }
    }
}

impl DevicePrefs {
    /// Pins, panes and last positions on `daemon`.
    #[must_use]
    pub fn view(&self, daemon: &DaemonId) -> &DaemonView {
        self.daemons.of(daemon)
    }

    /// The same, to change it.
    pub fn view_mut(&mut self, daemon: &DaemonId) -> &mut DaemonView {
        self.daemons.of_mut(daemon)
    }

    /// Put every value a file could hold but the app could not use back in
    /// range. A file is edited by hand, or written by a build with other
    /// limits; neither may wedge the window.
    #[must_use]
    pub(super) fn repaired(mut self) -> Self {
        self.version = PREFS_VERSION;
        self.window.sidebar_width = if self.window.sidebar_width.is_finite() {
            self.window
                .sidebar_width
                .clamp(size::SIDEBAR_MIN, size::SIDEBAR_MAX)
        } else {
            size::SIDEBAR_DEFAULT
        };
        self.daemons.tidy();
        self
    }
}

/// An agent and one of its models, such as Claude with a named model. Two
/// fields, never one `"agent:model"` string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelChoice {
    /// The agent's key in the daemon's agent registry.
    pub agent: String,
    pub model: String,
}

/// How a new chat starts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatPrefs {
    /// `None` until the person picks one: the app's own default applies.
    pub default_model: Option<ModelChoice>,
}

/// Which sounds play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundPrefs {
    /// Play a sound when a chat stops generating.
    pub turn_finished: bool,
    /// ...but not for the chat on screen while the window has focus.
    pub quiet_when_viewing: bool,
}

impl Default for SoundPrefs {
    fn default() -> Self {
        Self {
            turn_finished: true,
            quiet_when_viewing: false,
        }
    }
}

/// How the window is arranged.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPrefs {
    pub sidebar_width: f32,
    pub sidebar_open: bool,
    /// Open until the person closes it, so the terminal is not a secret.
    pub terminal_dock_open: bool,
}

impl Default for WindowPrefs {
    fn default() -> Self {
        Self {
            sidebar_width: size::SIDEBAR_DEFAULT,
            sidebar_open: true,
            terminal_dock_open: true,
        }
    }
}

/// A released version of the app, as the update feed names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ReleaseVersion(pub String);

/// What the person told the updater.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatePrefs {
    /// The update the person said no to. It is not offered again; the one
    /// after it is.
    pub dismissed_version: Option<ReleaseVersion>,
}

#[cfg(test)]
pub(super) mod tests {
    use rune::Chord;

    use super::{DevicePrefs, ModelChoice, PREFS_VERSION, ReleaseVersion};
    use crate::daemon::DaemonId;
    use crate::domain::{ChatId, WorkspaceId};
    use crate::settings::CommandId;
    use crate::theme::size;

    /// A document with every section changed from its default.
    pub fn changed_everywhere() -> DevicePrefs {
        let mut prefs = DevicePrefs::default();
        prefs.chat.default_model = Some(ModelChoice {
            agent: "claude".into(),
            model: "claude-sonnet-5-6".into(),
        });
        prefs.sounds.turn_finished = false;
        prefs.sounds.quiet_when_viewing = true;
        let chord: Chord = "mod+p".parse().unwrap();
        prefs
            .keymap
            .bind(CommandId::new("open-palette").unwrap(), [chord]);
        prefs.window.sidebar_width = size::SIDEBAR_MIN;
        prefs.window.sidebar_open = false;
        prefs.window.terminal_dock_open = false;
        prefs.updates.dismissed_version = Some(ReleaseVersion("0.19.0".into()));
        let devbox = prefs.view_mut(&DaemonId::Saved("devbox".into()));
        devbox.toggle_pin(WorkspaceId(12));
        devbox.last_chats.insert(WorkspaceId(12), ChatId(40));
        prefs
            .view_mut(&DaemonId::Local)
            .toggle_section("repository-conductor".into());
        prefs
    }

    #[test]
    fn every_section_survives_being_written_and_read() {
        let prefs = changed_everywhere();
        let written = serde_json::to_string_pretty(&prefs).unwrap();
        let read: DevicePrefs = serde_json::from_str(&written).unwrap();
        assert_eq!(read, prefs);
        assert_ne!(read, DevicePrefs::default());
    }

    #[test]
    fn a_document_with_nothing_in_it_is_the_defaults() {
        let read: DevicePrefs = serde_json::from_str("{}").unwrap();
        assert_eq!(read, DevicePrefs::default());
        assert_eq!(read.version, PREFS_VERSION);
        assert!(read.sounds.turn_finished);
        assert!(read.window.terminal_dock_open);
        assert!(read.view(&DaemonId::Local).is_empty());
    }

    #[test]
    fn appearance_is_remembered_but_not_owned() {
        let written = serde_json::to_value(changed_everywhere()).unwrap();
        let sections: Vec<&str> = written
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            sections,
            [
                "chat",
                "daemons",
                "keymap",
                "last_appearance",
                "sounds",
                "updates",
                "version",
                "window"
            ],
            "the look has one home, the daemon: here is only the last one read"
        );
    }

    #[test]
    fn out_of_range_values_are_repaired() {
        let mut prefs = DevicePrefs {
            version: 0,
            ..DevicePrefs::default()
        };
        prefs.window.sidebar_width = 9000.0;
        let repaired = prefs.clone().repaired();
        assert_eq!(repaired.version, PREFS_VERSION);
        assert!((repaired.window.sidebar_width - size::SIDEBAR_MAX).abs() < f32::EPSILON);

        prefs.window.sidebar_width = f32::NAN;
        let repaired = prefs.repaired();
        assert!((repaired.window.sidebar_width - size::SIDEBAR_DEFAULT).abs() < f32::EPSILON);
    }
}
