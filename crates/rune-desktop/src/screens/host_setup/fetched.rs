//! Something read from the daemon: the last answer, whether a read is under
//! way, and why the last one failed. Every card on this screen keeps its
//! daemon data in one of these, so they all load, refresh and fail the same
//! way.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use crate::daemon::DaemonError;
use crate::state::AppState;

/// See the module documentation.
#[derive(Debug)]
pub struct Fetched<T> {
    value: Option<T>,
    loading: bool,
    error: Option<String>,
}

impl<T> Default for Fetched<T> {
    fn default() -> Self {
        Self {
            value: None,
            loading: false,
            error: None,
        }
    }
}

impl<T> Fetched<T> {
    /// The last good answer. It stays while a refresh runs, so a card does
    /// not blank out each time it is refreshed.
    #[must_use]
    pub const fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    #[must_use]
    pub const fn is_loading(&self) -> bool {
        self.loading
    }

    /// Why the last read failed, written for people.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether nothing has been asked for yet.
    #[must_use]
    pub const fn is_untouched(&self) -> bool {
        self.value.is_none() && !self.loading && self.error.is_none()
    }

    /// Mark a read as started. Returns `false` when one is already running,
    /// so the caller does not start a second.
    pub const fn begin(&mut self) -> bool {
        if self.loading {
            return false;
        }
        self.loading = true;
        true
    }

    /// Record how a read ended. An answer about a machine the app has since
    /// left is dropped without a word.
    pub fn finish(&mut self, outcome: Result<T, DaemonError>) {
        self.loading = false;
        match outcome {
            Ok(value) => self.set(value),
            Err(DaemonError::Superseded) => {}
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    /// Replace the value with one an action just returned.
    pub fn set(&mut self, value: T) {
        self.value = Some(value);
        self.error = None;
    }
}

/// Read `request` into the slot `slot` picks, unless that read is already
/// running. `decode` turns the response into the value, at the boundary.
pub fn fetch<T: 'static>(
    app: &mut AppState,
    slot: fn(&mut AppState) -> &mut Fetched<T>,
    request: ArchcarRequest,
    decode: fn(ArchcarResponse) -> Result<T, DaemonError>,
) {
    if !slot(app).begin() {
        return;
    }
    app.daemon.request(request, move |app, outcome| {
        slot(app).finish(outcome.and_then(decode));
    });
}

#[cfg(test)]
mod tests {
    use super::Fetched;
    use crate::daemon::DaemonError;

    #[test]
    fn a_refresh_keeps_the_last_answer_and_a_failure_keeps_it_too() {
        let mut slot = Fetched::default();
        assert!(slot.is_untouched());
        assert!(slot.begin());
        assert!(!slot.begin(), "one read at a time");
        slot.finish(Ok(1));
        assert_eq!(slot.value(), Some(&1));
        assert!(slot.begin());
        slot.finish(Err(DaemonError::TimedOut));
        assert_eq!(slot.value(), Some(&1));
        assert!(slot.error().is_some());
        slot.finish(Err(DaemonError::Superseded));
        assert!(slot.error().is_some(), "a dropped answer changes nothing");
        slot.set(2);
        assert!(slot.error().is_none());
    }
}
