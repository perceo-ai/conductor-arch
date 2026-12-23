//! What a screen needs to keep something read from the daemon: the last good
//! value, why the last read failed, and the bookkeeping that stops reads
//! overlapping. Plus [`Deadline`], for a screen that waits on the clock.
//!
//! Electron wrote this skeleton out by hand for each store (attention,
//! achievements, Archductors). Here it is once.

use rune::Tx;

use crate::daemon::DaemonError;

/// One value read from the daemon, re-read on demand.
///
/// ```ignore
/// if state.queue.begin() {
///     app.daemon.request(request, |app, response| update(app, Msg::Loaded(response)));
/// }
/// // ...and in `Msg::Loaded(outcome)`:
/// let again = state.queue.finish(outcome);
/// ```
///
/// A daemon switch needs no handling here: the shell resets every screen's
/// state, and the old daemon's answer arrives as
/// [`DaemonError::Superseded`], which [`finish`](Self::finish) ignores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource<T> {
    value: Option<T>,
    error: Option<DaemonError>,
    reading: bool,
    owed: bool,
    answered: bool,
}

impl<T> Default for Resource<T> {
    fn default() -> Self {
        Self {
            value: None,
            error: None,
            reading: false,
            owed: false,
            answered: false,
        }
    }
}

impl<T> Resource<T> {
    /// The last good value. It stays when a later read fails.
    #[must_use]
    pub const fn value(&self) -> Option<&T> {
        self.value.as_ref()
    }

    /// Why the last read failed. `None` once a read succeeds.
    #[must_use]
    pub const fn error(&self) -> Option<&DaemonError> {
        self.error.as_ref()
    }

    /// A read is in flight.
    #[must_use]
    pub const fn is_reading(&self) -> bool {
        self.reading
    }

    /// Another read was asked for while one was in flight, so what is on
    /// show is known to be behind.
    #[must_use]
    pub const fn is_owed(&self) -> bool {
        self.owed
    }

    /// Some read has come back, well or badly. Until then "empty" is not a
    /// fact, only the absence of an answer.
    #[must_use]
    pub const fn has_answered(&self) -> bool {
        self.answered
    }

    /// Ask to read. `true` means send the request now. `false` means one is
    /// in flight: the ask is remembered, and [`finish`](Self::finish) says so.
    #[must_use]
    pub const fn begin(&mut self) -> bool {
        if self.reading {
            self.owed = true;
            return false;
        }
        self.reading = true;
        true
    }

    /// Take a read's outcome. Returns whether another read is owed, because
    /// one was asked for while this one was in flight.
    #[must_use]
    pub fn finish(&mut self, outcome: Result<T, DaemonError>) -> bool {
        match outcome {
            // About the daemon the app has left. This state already belongs
            // to the new one, and may have its own read in flight.
            Err(DaemonError::Superseded) => return false,
            Ok(value) => {
                self.value = Some(value);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        self.reading = false;
        self.answered = true;
        std::mem::take(&mut self.owed)
    }
}

/// A wait on the app clock.
///
/// Update functions have no clock, so they ask for a wait in seconds; the
/// screen's frame hook ([`Screen::on_tick`](crate::screens::Screen::on_tick)) dates
/// it and reports when it is over.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Deadline {
    #[default]
    Off,
    /// Asked for, this many seconds from the next frame.
    After(f32),
    /// Due at this time on the app clock.
    At(f64),
}

impl Deadline {
    #[must_use]
    pub const fn is_set(&self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Start the wait, or start it over.
    pub const fn set(&mut self, seconds: f32) {
        *self = Self::After(seconds);
    }

    /// Start the wait unless one is already running: the first ask opens the
    /// window and later ones ride along.
    pub const fn set_once(&mut self, seconds: f32) {
        if !self.is_set() {
            self.set(seconds);
        }
    }

    pub const fn clear(&mut self) {
        *self = Self::Off;
    }

    /// Start the wait from inside the frame hook, where the clock is known.
    pub fn restart(&mut self, seconds: f32, now: f64, tx: &mut Tx) {
        let due = now + f64::from(seconds);
        *self = Self::At(due);
        tx.wake_at(due);
    }

    /// The frame hook's step. Dates a wait that was just asked for and books
    /// a frame for when it ends. Returns `true`, once, when the wait is over.
    pub fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let (next, wake, over) = self.step(now);
        *self = next;
        if let Some(due) = wake {
            tx.wake_at(due);
        }
        over
    }

    /// What [`poll`](Self::poll) does at `now`: the next state, a time to
    /// wake at, and whether the wait just ended.
    fn step(self, now: f64) -> (Self, Option<f64>, bool) {
        match self {
            Self::Off => (Self::Off, None, false),
            Self::After(seconds) => {
                let due = now + f64::from(seconds);
                (Self::At(due), Some(due), false)
            }
            Self::At(due) if due <= now => (Self::Off, None, true),
            Self::At(due) => (Self::At(due), None, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Deadline, Resource};
    use crate::daemon::DaemonError;

    #[test]
    fn reads_never_overlap_and_a_burst_earns_one_follow_up() {
        let mut resource = Resource::<u8>::default();
        assert!(resource.begin());
        assert!(!resource.begin());
        assert!(!resource.begin());
        assert!(resource.is_owed());
        assert!(resource.finish(Ok(1)), "one follow-up for the burst");
        assert!(!resource.is_owed());
        assert!(resource.begin());
        assert!(!resource.finish(Ok(2)));
        assert_eq!(resource.value(), Some(&2));
    }

    #[test]
    fn a_failed_read_keeps_the_last_good_value() {
        let mut resource = Resource::<u8>::default();
        assert!(!resource.has_answered());
        assert!(resource.begin());
        let _ = resource.finish(Ok(7));
        assert!(resource.begin());
        let _ = resource.finish(Err(DaemonError::TimedOut));
        assert_eq!(resource.value(), Some(&7));
        assert_eq!(resource.error(), Some(&DaemonError::TimedOut));
        assert!(resource.has_answered());
        assert!(resource.begin());
        let _ = resource.finish(Ok(8));
        assert_eq!(resource.error(), None);
    }

    #[test]
    fn an_answer_from_the_daemon_the_app_left_changes_nothing() {
        let mut resource = Resource::<u8>::default();
        assert!(resource.begin());
        assert!(!resource.finish(Err(DaemonError::Superseded)));
        assert!(resource.is_reading(), "the new daemon's read is still out");
        assert!(!resource.has_answered());
        assert_eq!(resource.error(), None);
    }

    #[test]
    fn a_deadline_is_dated_on_the_next_frame_and_fires_once() {
        let mut deadline = Deadline::Off;
        deadline.set(2.0);
        let (dated, wake, over) = deadline.step(10.0);
        assert_eq!((dated, wake, over), (Deadline::At(12.0), Some(12.0), false));
        assert_eq!(dated.step(11.9), (Deadline::At(12.0), None, false));
        assert_eq!(dated.step(12.0), (Deadline::Off, None, true));
        assert_eq!(Deadline::Off.step(99.0), (Deadline::Off, None, false));
    }

    #[test]
    fn asking_again_inside_the_window_does_not_move_it() {
        let mut deadline = Deadline::Off;
        deadline.set_once(2.0);
        let (mut dated, ..) = deadline.step(10.0);
        dated.set_once(2.0);
        assert_eq!(dated, Deadline::At(12.0));
        dated.set(2.0);
        assert_eq!(dated, Deadline::After(2.0));
        dated.clear();
        assert!(!dated.is_set());
    }
}
