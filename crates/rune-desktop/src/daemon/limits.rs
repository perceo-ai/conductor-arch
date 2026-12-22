//! Every timing and size limit of the daemon connection, in one place.
//!
//! Limits that belong to the wire itself (the health check, the startup wait
//! for a sidecar, the wait for a service-managed daemon, the default port)
//! are core's and stay there, shared with the CLI.

use std::time::Duration;

/// The default port of a machine's network listener: core's, not a copy.
pub use archductor_core::archcar::remote::DEFAULT_REMOTE_PORT as DEFAULT_PORT;

/// How the connection paces itself. A value rather than loose constants so a
/// test can run the same code in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The longest one request may take, connect included, on any transport.
    pub request_timeout: Duration,
    /// The wait before the first attempt to reopen a dropped event stream.
    pub retry_first: Duration,
    /// The longest wait between attempts, however many have failed.
    pub retry_longest: Duration,
    /// How often an idle event stream checks that the selected machine is
    /// still the one it is listening to (the CLI can change it).
    pub watch_interval: Duration,
    /// The most events applied to the app in one state change.
    pub event_batch: usize,
}

impl Limits {
    /// What the running app uses.
    pub const LIVE: Self = Self {
        request_timeout: Duration::from_secs(30),
        retry_first: Duration::from_millis(500),
        retry_longest: Duration::from_secs(15),
        watch_interval: Duration::from_secs(1),
        event_batch: 256,
    };

    /// The wait before attempt number `attempt` (counted from zero): doubles
    /// from [`Self::retry_first`] and stops growing at [`Self::retry_longest`].
    #[must_use]
    pub fn retry_delay(&self, attempt: u32) -> Duration {
        let factor = 1_u32.checked_shl(attempt).unwrap_or(u32::MAX);
        self.retry_first
            .saturating_mul(factor)
            .min(self.retry_longest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retries_back_off_and_stay_bounded() {
        let limits = Limits::LIVE;
        assert_eq!(limits.retry_delay(0), Duration::from_millis(500));
        assert_eq!(limits.retry_delay(1), Duration::from_secs(1));
        assert_eq!(limits.retry_delay(4), Duration::from_secs(8));
        assert_eq!(limits.retry_delay(5), limits.retry_longest);
        assert_eq!(limits.retry_delay(4_000), limits.retry_longest);
    }

    #[test]
    fn the_request_bound_is_thirty_seconds() {
        assert_eq!(Limits::LIVE.request_timeout, Duration::from_secs(30));
    }
}
