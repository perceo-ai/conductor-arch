//! Which daemon the app is talking to, as one typed value.
//!
//! Every request, cache and piece of persisted view state that belongs to a
//! machine is keyed by a [`DaemonId`], never by a string built from one.

use serde::{Deserialize, Serialize};

/// The daemon behind a connection.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum DaemonId {
    /// This computer's own background service.
    #[default]
    Local,
    /// A saved machine, by the id the CLI's `remote use` also takes.
    Saved(String),
    /// The machine the environment pins the app to, by its address. While
    /// pinned, the app cannot switch.
    EnvPinned(String),
}

impl DaemonId {
    #[must_use]
    pub const fn is_local(&self) -> bool {
        matches!(self, Self::Local)
    }

    /// Whether the person may choose another machine from here.
    #[must_use]
    pub const fn can_switch(&self) -> bool {
        !matches!(self, Self::EnvPinned(_))
    }
}

/// Counts the switches between daemons. Work started under one epoch must
/// not land under another: its answer describes a different machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Epoch(u64);

impl Epoch {
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

/// The selected daemon and how many times the selection has moved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    pub daemon: DaemonId,
    pub epoch: Epoch,
}

impl Selection {
    #[must_use]
    pub fn new(daemon: DaemonId) -> Self {
        Self {
            daemon,
            epoch: Epoch::default(),
        }
    }

    /// Point at `daemon`. Returns whether that was a change; only a change
    /// starts a new epoch.
    pub fn adopt(&mut self, daemon: DaemonId) -> bool {
        if self.daemon == daemon {
            return false;
        }
        self.daemon = daemon;
        self.epoch = self.epoch.next();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_change_starts_a_new_epoch() {
        let mut selection = Selection::default();
        let start = selection.epoch;
        assert!(!selection.adopt(DaemonId::Local));
        assert_eq!(selection.epoch, start);
        assert!(selection.adopt(DaemonId::Saved("devbox".into())));
        assert_eq!(selection.epoch, start.next());
        assert!(!selection.adopt(DaemonId::Saved("devbox".into())));
        assert_eq!(selection.epoch, start.next());
    }

    #[test]
    fn an_environment_pin_cannot_be_switched_away_from() {
        assert!(DaemonId::Local.can_switch());
        assert!(DaemonId::Saved("devbox".into()).can_switch());
        assert!(!DaemonId::EnvPinned("box:7420".into()).can_switch());
    }

    #[test]
    fn ids_round_trip_through_serde_as_tagged_values() {
        for id in [
            DaemonId::Local,
            DaemonId::Saved("dev:box".into()),
            DaemonId::EnvPinned("ssh://me@box".into()),
        ] {
            let text = serde_json::to_string(&id).unwrap();
            assert_eq!(serde_json::from_str::<DaemonId>(&text).unwrap(), id);
        }
        assert_eq!(
            serde_json::to_string(&DaemonId::Saved("devbox".into())).unwrap(),
            r#"{"kind":"saved","id":"devbox"}"#
        );
    }
}
