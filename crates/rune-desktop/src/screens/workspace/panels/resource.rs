//! Something a panel reads from the daemon: the value, whether a read is
//! under way, and why the last one failed. Every panel here reads through
//! [`read`], so a failure is always shown and never turns into an empty
//! list.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::Panels;
use crate::daemon::DaemonError;
use crate::state::AppState;

pub struct Resource<T> {
    value: Option<T>,
    loading: bool,
    error: Option<String>,
}

impl<T> Default for Resource<T> {
    fn default() -> Self {
        Self {
            value: None,
            loading: false,
            error: None,
        }
    }
}

/// What a view draws for a [`Resource`].
pub enum Read<'a, T> {
    /// Nothing has arrived yet.
    Loading,
    /// The first read failed. Holds the reason, written for people.
    Failed(&'a str),
    /// There is a value. `stale` is why the latest re-read failed, when it
    /// did: what is on screen may be out of date, and says so.
    Ready { value: &'a T, stale: Option<&'a str> },
}

impl<T> Resource<T> {
    #[must_use]
    pub const fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    pub const fn value_mut(&mut self) -> Option<&mut T> {
        self.value.as_mut()
    }

    #[must_use]
    pub const fn is_loading(&self) -> bool {
        self.loading
    }

    #[must_use]
    pub fn read(&self) -> Read<'_, T> {
        match (&self.value, &self.error) {
            (Some(value), stale) => Read::Ready {
                value,
                stale: stale.as_deref(),
            },
            (None, Some(reason)) => Read::Failed(reason),
            (None, None) => Read::Loading,
        }
    }

    /// A read is going out. What is on screen stays until it answers.
    pub const fn begin(&mut self) {
        self.loading = true;
    }

    /// Take the answer to a read. A failed re-read keeps the value and
    /// records why; an answer from a machine the app has left is nothing.
    pub fn settle(&mut self, result: Result<T, DaemonError>) {
        self.loading = false;
        match result {
            Ok(value) => {
                self.value = Some(value);
                self.error = None;
            }
            Err(DaemonError::Superseded) => {}
            Err(error) => self.error = Some(error.to_string()),
        }
    }
}

/// Read one of `workspace`'s resources: `slot` says which, `extract` takes
/// the value out of the answer. An answer for a workspace that has since
/// been renamed or closed is dropped.
pub fn read<T: 'static>(
    app: &mut AppState,
    workspace: &str,
    request: ArchcarRequest,
    slot: fn(&mut Panels) -> &mut Resource<T>,
    extract: fn(ArchcarResponse) -> Result<T, DaemonError>,
) {
    let Some(panels) = app.screens.workspace.panels.of_mut(workspace) else {
        return;
    };
    slot(panels).begin();
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        if let Some(panels) = app.screens.workspace.panels.of_mut(&workspace) {
            slot(panels).settle(response.and_then(extract));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{Read, Resource};
    use crate::daemon::DaemonError;

    fn offline() -> DaemonError {
        DaemonError::Unreachable("offline".to_owned())
    }

    #[test]
    fn a_failed_first_read_says_why() {
        let mut resource: Resource<u8> = Resource::default();
        assert!(matches!(resource.read(), Read::Loading));
        resource.begin();
        assert!(resource.is_loading());
        resource.settle(Err(offline()));
        assert!(!resource.is_loading());
        assert!(matches!(resource.read(), Read::Failed(reason) if !reason.is_empty()));
    }

    #[test]
    fn a_failed_reread_keeps_the_value_and_says_it_is_stale() {
        let mut resource = Resource::default();
        resource.settle(Ok(1));
        resource.settle(Err(offline()));
        assert!(matches!(
            resource.read(),
            Read::Ready {
                value: 1,
                stale: Some(_)
            }
        ));
        resource.settle(Ok(2));
        assert!(matches!(
            resource.read(),
            Read::Ready {
                value: 2,
                stale: None
            }
        ));
    }

    #[test]
    fn an_answer_from_a_machine_the_app_left_changes_nothing() {
        let mut resource = Resource::default();
        resource.settle(Ok(1));
        resource.begin();
        resource.settle(Err(DaemonError::Superseded));
        assert!(matches!(
            resource.read(),
            Read::Ready {
                value: 1,
                stale: None
            }
        ));
    }
}
