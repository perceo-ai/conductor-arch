//! Something a panel reads from the daemon: the value, whether a read is
//! under way, and why the last one failed. Every panel here reads through
//! [`read`], so a failure is always shown and never turns into an empty
//! list. Reads of one resource can overlap; only the latest one's answer is
//! taken, so a slow earlier answer never replaces a newer one.

use std::sync::atomic::{AtomicU64, Ordering};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::Panels;
use crate::daemon::DaemonError;
use crate::state::AppState;

pub struct Resource<T> {
    value: Option<T>,
    loading: bool,
    error: Option<String>,
    /// The latest read's [`Ticket`].
    latest: Ticket,
}

/// Which read of a [`Resource`] an answer is for: [`Resource::begin`] hands
/// one out and [`Resource::settle`] takes it back. No two are alike, in any
/// resource: one made afresh for something closed and opened again, such
/// as a checkpoint's comparison, cannot take an answer meant for the one
/// it replaced.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ticket(u64);

impl Ticket {
    /// One never handed out before. The default, 0, never is.
    fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

impl<T> Default for Resource<T> {
    fn default() -> Self {
        Self {
            value: None,
            loading: false,
            error: None,
            latest: Ticket::default(),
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

    /// A read is going out. What is on screen stays until it answers. Any
    /// read still out is overtaken: its answer will be dropped.
    pub fn begin(&mut self) -> Ticket {
        self.loading = true;
        self.overtake()
    }

    /// No read is wanted any more: the answer to one still out is dropped.
    pub fn cancel(&mut self) {
        self.loading = false;
        self.overtake();
    }

    /// Take a value known to be current, such as what a change the person
    /// made answered. A read that went out before it is overtaken.
    pub fn set(&mut self, value: T) {
        self.cancel();
        self.value = Some(value);
        self.error = None;
    }

    fn overtake(&mut self) -> Ticket {
        self.latest = Ticket::next();
        self.latest
    }

    /// Take the answer to the read `ticket` was handed out for, if it is
    /// the latest; an earlier read's answer, landing late, is dropped. A
    /// failed re-read keeps the value and records why; an answer from a
    /// machine the app has left is nothing.
    pub fn settle(&mut self, ticket: Ticket, result: Result<T, DaemonError>) {
        if ticket != self.latest {
            return;
        }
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
    let ticket = slot(panels).begin();
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        if let Some(panels) = app.screens.workspace.panels.of_mut(&workspace) {
            slot(panels).settle(ticket, response.and_then(extract));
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
        let ticket = resource.begin();
        assert!(resource.is_loading());
        resource.settle(ticket, Err(offline()));
        assert!(!resource.is_loading());
        assert!(matches!(resource.read(), Read::Failed(reason) if !reason.is_empty()));
    }

    #[test]
    fn a_failed_reread_keeps_the_value_and_says_it_is_stale() {
        let mut resource = Resource::default();
        let ticket = resource.begin();
        resource.settle(ticket, Ok(1));
        let ticket = resource.begin();
        resource.settle(ticket, Err(offline()));
        assert!(matches!(
            resource.read(),
            Read::Ready {
                value: 1,
                stale: Some(_)
            }
        ));
        let ticket = resource.begin();
        resource.settle(ticket, Ok(2));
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
        resource.set(1);
        let ticket = resource.begin();
        resource.settle(ticket, Err(DaemonError::Superseded));
        assert!(matches!(
            resource.read(),
            Read::Ready {
                value: 1,
                stale: None
            }
        ));
    }

    #[test]
    fn one_read_answered_once_is_taken() {
        let mut resource = Resource::default();
        let ticket = resource.begin();
        resource.settle(ticket, Ok(1));
        assert!(!resource.is_loading());
        assert_eq!(resource.value(), Some(&1));
    }

    #[test]
    fn an_earlier_read_answered_last_is_dropped() {
        let mut resource = Resource::default();
        let earlier = resource.begin();
        let later = resource.begin();
        resource.settle(later, Ok(2));
        resource.settle(earlier, Ok(1));
        assert_eq!(resource.value(), Some(&2), "the later read's answer stays");
        resource.settle(earlier, Err(offline()));
        assert!(matches!(resource.read(), Read::Ready { value: 2, stale: None }));
    }

    #[test]
    fn an_earlier_answer_does_not_end_the_later_read() {
        let mut resource: Resource<u8> = Resource::default();
        let earlier = resource.begin();
        let later = resource.begin();
        resource.settle(earlier, Ok(1));
        assert!(resource.is_loading(), "the later read is still out");
        assert_eq!(resource.value(), None);
        resource.settle(later, Ok(2));
        assert!(!resource.is_loading());
    }

    #[test]
    fn a_value_set_or_a_cancel_overtakes_a_read_still_out() {
        let mut resource = Resource::default();
        let read = resource.begin();
        resource.set(true);
        resource.settle(read, Ok(false));
        assert_eq!(resource.value(), Some(&true));
        let read = resource.begin();
        resource.cancel();
        assert!(!resource.is_loading());
        resource.settle(read, Ok(false));
        assert_eq!(resource.value(), Some(&true));
    }

    #[test]
    fn a_resource_made_afresh_takes_no_answer_meant_for_the_one_it_replaced() {
        let mut first: Resource<u8> = Resource::default();
        let before = first.begin();
        let mut again = Resource::default();
        let now = again.begin();
        assert_ne!(before, now);
        again.settle(now, Ok(2));
        again.settle(before, Ok(1));
        assert_eq!(again.value(), Some(&2));
    }
}
