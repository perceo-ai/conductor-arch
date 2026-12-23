//! Whose saved look the app draws.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use super::read_view;
use crate::daemon::{DaemonError, DaemonId, Transport};
use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

/// Two machines with different saved looks. `local` is `None` when this
/// computer's own service does not answer.
#[derive(Clone)]
struct Machines {
    selected: DaemonId,
    local: Option<&'static str>,
    remote: &'static str,
}

impl Transport for Machines {
    fn exchange(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        assert!(matches!(request, ArchcarRequest::GetSettingsSource { .. }));
        let toml = if self.selected.is_local() {
            self.local
                .ok_or_else(|| DaemonError::Unreachable("no local service".into()))?
        } else {
            self.remote
        };
        Ok(ArchcarResponse::SettingsSource {
            scope: "app-shared".to_owned(),
            layer: "global".to_owned(),
            toml: toml.to_owned(),
        })
    }

    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError> {
        Err(DaemonError::Unreachable("not under test".into()))
    }

    fn identity(&self) -> DaemonId {
        self.selected.clone()
    }

    fn label(&self) -> String {
        String::new()
    }

    fn pinned(&self, daemon: &DaemonId) -> Result<Arc<dyn Transport>, DaemonError> {
        Ok(Arc::new(Self {
            selected: daemon.clone(),
            ..self.clone()
        }))
    }

    fn select(&self, _daemon: &DaemonId) -> Result<(), DaemonError> {
        Err(DaemonError::Pinned)
    }

    fn directory(&self) -> &dyn crate::daemon::Directory {
        unreachable!("reading a saved look never touches the saved machines")
    }
}

const LIGHT: &str = "[customization.view]\ntheme = \"light\"\n";
const DARK: &str = "[customization.view]\ntheme = \"dark\"\n";

fn on(selected: DaemonId, local: Option<&'static str>) -> Machines {
    Machines {
        selected,
        local,
        remote: DARK,
    }
}

fn devbox() -> DaemonId {
    DaemonId::Saved("devbox".into())
}

#[test]
fn the_look_is_read_from_this_computer() {
    let view = read_view(&on(DaemonId::Local, Some(LIGHT)));
    assert_eq!(view.and_then(|view| view.theme).as_deref(), Some("light"));
}

#[test]
fn another_machine_does_not_bring_its_own_look() {
    let view = read_view(&on(devbox(), Some(LIGHT)));
    assert_eq!(view.and_then(|view| view.theme).as_deref(), Some("light"));
}

#[test]
fn with_no_local_service_the_current_look_is_kept() {
    assert!(read_view(&on(devbox(), None)).is_none());
}
