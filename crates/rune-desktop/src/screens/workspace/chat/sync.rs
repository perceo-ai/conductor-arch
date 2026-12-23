//! When to read a chat again. The one mechanism that does it.
//!
//! A streaming turn announces a change per token, and one read costs four
//! requests whose size grows with the chat. So:
//!
//! - at most one read of a chat is in flight;
//! - reads of one chat start at least [`PULL_INTERVAL`] apart;
//! - however many changes arrive meanwhile, one more read follows;
//! - a turn boundary, or the reader opening the chat, reads at once.
//!
//! [`Sync`] only decides. `chat::on_tick` asks it once per frame and does
//! what it says, so a burst that lands within one frame is one read.

use crate::domain::chat::tunables::PULL_INTERVAL;

/// How soon a read is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Want {
    /// When the interval allows.
    Soon,
    /// At once: the reader is waiting, or a turn just ended.
    Now,
}

/// What to do this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Nothing is wanted, or a read is already in flight.
    Wait,
    /// Start a read now.
    Read,
    /// A read is wanted, but not before this time on the window's clock.
    WakeAt(f64),
}

/// Read bookkeeping for one chat.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sync {
    in_flight: bool,
    want: Option<Want>,
    /// The earliest the next unhurried read may start.
    not_before: f64,
}

impl Sync {
    /// Something changed. Read when the interval allows.
    pub fn request(&mut self) {
        self.want = self.want.max(Some(Want::Soon));
    }

    /// Read at once, and measure the next interval from that read.
    pub const fn flush(&mut self) {
        self.want = Some(Want::Now);
    }

    /// Decide, at `clock` seconds. On [`Step::Read`] the read counts as
    /// started: call [`Sync::finished`] when its answer lands.
    pub fn poll(&mut self, clock: f64) -> Step {
        if self.in_flight {
            return Step::Wait;
        }
        match self.want {
            None => Step::Wait,
            Some(Want::Soon) if clock < self.not_before => Step::WakeAt(self.not_before),
            Some(_) => {
                self.in_flight = true;
                self.want = None;
                self.not_before = clock + PULL_INTERVAL;
                Step::Read
            }
        }
    }

    /// The read's answer, or its failure, has landed.
    pub const fn finished(&mut self) {
        self.in_flight = false;
    }

    #[must_use]
    pub const fn in_flight(&self) -> bool {
        self.in_flight
    }

    /// Nothing is being read and nothing is waiting to be: what the chat
    /// holds is as current as the app knows how to make it.
    #[must_use]
    pub const fn settled(&self) -> bool {
        !self.in_flight && self.want.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::{Step, Sync};
    use crate::domain::chat::tunables::PULL_INTERVAL;

    #[test]
    fn nothing_is_read_until_something_is_wanted() {
        assert_eq!(Sync::default().poll(10.0), Step::Wait);
    }

    #[test]
    fn a_burst_is_one_read() {
        let mut sync = Sync::default();
        for _ in 0..50 {
            sync.request();
        }
        assert_eq!(sync.poll(1.0), Step::Read);
        assert_eq!(sync.poll(1.0), Step::Wait);
        sync.finished();
        assert_eq!(sync.poll(1.0), Step::Wait);
    }

    #[test]
    fn changes_during_a_read_cause_exactly_one_more() {
        let mut sync = Sync::default();
        sync.request();
        assert_eq!(sync.poll(1.0), Step::Read);
        for _ in 0..20 {
            sync.request();
        }
        assert_eq!(sync.poll(5.0), Step::Wait, "one read at a time");
        sync.finished();
        assert_eq!(sync.poll(5.0), Step::Read);
        sync.finished();
        assert_eq!(sync.poll(9.0), Step::Wait);
    }

    #[test]
    fn unhurried_reads_keep_their_distance() {
        let mut sync = Sync::default();
        sync.request();
        assert_eq!(sync.poll(1.0), Step::Read);
        sync.finished();
        sync.request();
        let due = 1.0 + PULL_INTERVAL;
        assert_eq!(sync.poll(1.1), Step::WakeAt(due));
        assert_eq!(sync.poll(due), Step::Read);
    }

    #[test]
    fn a_flush_does_not_wait_out_the_interval() {
        let mut sync = Sync::default();
        sync.request();
        assert_eq!(sync.poll(1.0), Step::Read);
        sync.finished();
        sync.flush();
        sync.request();
        assert_eq!(sync.poll(1.01), Step::Read, "a request cannot demote a flush");
        sync.finished();
        sync.request();
        assert_eq!(sync.poll(1.02), Step::WakeAt(1.01 + PULL_INTERVAL));
    }

    #[test]
    fn a_flush_during_a_read_runs_when_it_lands() {
        let mut sync = Sync::default();
        sync.flush();
        assert_eq!(sync.poll(1.0), Step::Read);
        sync.flush();
        assert_eq!(sync.poll(1.0), Step::Wait);
        sync.finished();
        assert_eq!(sync.poll(1.0), Step::Read);
    }
}
