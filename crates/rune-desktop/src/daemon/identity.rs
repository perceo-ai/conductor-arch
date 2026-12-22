//! Which daemon the app is talking to, as a value.
//!
//! Workspace names, workspace ids and chat ids only mean something on the
//! daemon that issued them, so everything remembered per daemon is keyed by a
//! [`DaemonId`]. It is an enum, not a string with a prefix: there is no
//! `"client:<id>"` to build or to split.

use archductor_core::archcar::client::{ArchcarClient, ArchcarEndpoint};
use archductor_core::archcar::remote;
use archductor_core::paths::AppPaths;
use serde::{Deserialize, Serialize};

/// One daemon this app can point at.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum DaemonId {
    /// The daemon on the computer the app runs on.
    #[default]
    Local,
    /// A saved connection, by the id core gave it in the saved-connections
    /// file. Stable when its label or address is edited.
    Saved(String),
    /// A daemon known only by its address: the environment pins the app to
    /// it, or an old remote profile names it and no saved connection does.
    EnvPinned(String),
}

impl DaemonId {
    /// The identity of the daemon `client` resolved to. Core decides where a
    /// client points (environment, then the saved connection, then this
    /// computer); this only names the result.
    #[must_use]
    pub fn of(client: &ArchcarClient, paths: &AppPaths) -> Self {
        let address = match client.endpoint() {
            ArchcarEndpoint::Local(_) => return Self::Local,
            ArchcarEndpoint::Remote { address, .. } => address.clone(),
            ArchcarEndpoint::Ssh(target) => target.to_address(),
        };
        if pinned_by_environment() {
            return Self::EnvPinned(address);
        }
        remote::load_clients(paths)
            .ok()
            .and_then(|saved| saved.active().map(|client| client.id.clone()))
            .map_or(Self::EnvPinned(address), Self::Saved)
    }
}

fn pinned_by_environment() -> bool {
    std::env::var(remote::REMOTE_ENV).is_ok_and(|address| !address.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::DaemonId;

    #[test]
    fn each_kind_of_daemon_has_its_own_spelling_on_disk() {
        let spelled = |id: &DaemonId| serde_json::to_string(id).unwrap();
        assert_eq!(spelled(&DaemonId::Local), r#"{"kind":"local"}"#);
        assert_eq!(
            spelled(&DaemonId::Saved("devbox".into())),
            r#"{"kind":"saved","id":"devbox"}"#
        );
        assert_eq!(
            spelled(&DaemonId::EnvPinned("10.0.0.4:7420".into())),
            r#"{"kind":"env_pinned","id":"10.0.0.4:7420"}"#
        );
        for id in [
            DaemonId::Local,
            DaemonId::Saved("local".into()),
            DaemonId::EnvPinned("local".into()),
        ] {
            let read: DaemonId = serde_json::from_str(&spelled(&id)).unwrap();
            assert_eq!(read, id, "a saved connection named local is not Local");
        }
    }
}
