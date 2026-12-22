//! Raise the open-file soft limit for long-lived processes that spawn agents.
//!
//! launchd starts user agents with a soft `RLIMIT_NOFILE` of 256. archcar
//! holds a SQLite connection, log files, its listeners, every client
//! connection, and three pipes (or a PTY pair) per agent it runs, so a busy
//! daemon reaches 256 and every later `spawn` fails with "Too many open files
//! (os error 24)". The hard limit is almost always far higher, and a process
//! may raise its own soft limit up to it without privileges.
//!
//! Children inherit the raised soft limit, which agents (and the tools they
//! run) benefit from too.

/// The soft limit we aim for. Enough headroom for hundreds of concurrent
/// sessions, without handing every spawned agent an unbounded table.
pub const TARGET_SOFT_LIMIT: u64 = 65_536;

/// macOS rejects a soft `RLIMIT_NOFILE` above `kern.maxfilesperproc` with
/// `EINVAL`, even when the hard limit reads as unlimited. `OPEN_MAX` (10240)
/// is the documented value that always fits, so it is the fallback.
pub const DARWIN_OPEN_MAX: u64 = 10_240;

/// What [`raise_nofile_limit`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FdLimitOutcome {
    /// The soft limit was already at or above the target (or unlimited).
    Unchanged { soft: Option<u64> },
    /// The soft limit was raised from `from` to `to`.
    Raised { from: Option<u64>, to: u64 },
    /// Raising failed; the process keeps `soft`.
    Failed { soft: Option<u64> },
}

/// The soft limit to request given the current `soft` and `hard` limits
/// (`None` meaning unlimited), or `None` when no change is needed.
pub fn planned_soft_limit(soft: Option<u64>, hard: Option<u64>) -> Option<u64> {
    let target = hard.map_or(TARGET_SOFT_LIMIT, |hard| hard.min(TARGET_SOFT_LIMIT));
    match soft {
        None => None,
        Some(soft) if soft >= target => None,
        Some(_) => Some(target),
    }
}

/// The smaller limit to retry with after `attempted` was refused, if one would
/// still be an improvement over `soft`.
pub fn fallback_soft_limit(soft: Option<u64>, attempted: u64) -> Option<u64> {
    let soft = soft?;
    (attempted > DARWIN_OPEN_MAX && soft < DARWIN_OPEN_MAX).then_some(DARWIN_OPEN_MAX)
}

/// Raise this process's soft `RLIMIT_NOFILE` toward its hard limit, capped at
/// [`TARGET_SOFT_LIMIT`]. The hard limit is never touched. Best effort: a
/// failure leaves the limit as it was.
#[cfg(unix)]
pub fn raise_nofile_limit() -> FdLimitOutcome {
    use rustix::process::{getrlimit, setrlimit, Resource, Rlimit};

    let current = getrlimit(Resource::Nofile);
    let Some(target) = planned_soft_limit(current.current, current.maximum) else {
        return FdLimitOutcome::Unchanged {
            soft: current.current,
        };
    };
    let set = |soft: u64| {
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(soft),
                maximum: current.maximum,
            },
        )
    };
    if set(target).is_ok() {
        return FdLimitOutcome::Raised {
            from: current.current,
            to: target,
        };
    }
    if let Some(fallback) = fallback_soft_limit(current.current, target) {
        if set(fallback).is_ok() {
            return FdLimitOutcome::Raised {
                from: current.current,
                to: fallback,
            };
        }
    }
    // Refused, but the soft limit already clears OPEN_MAX (say, a second call
    // after the fallback won): that is as high as it portably goes.
    if current.current.is_some_and(|soft| soft >= DARWIN_OPEN_MAX) {
        return FdLimitOutcome::Unchanged {
            soft: current.current,
        };
    }
    FdLimitOutcome::Failed {
        soft: current.current,
    }
}

/// Windows has no `RLIMIT_NOFILE`; its handle table grows on demand.
#[cfg(not(unix))]
pub fn raise_nofile_limit() -> FdLimitOutcome {
    FdLimitOutcome::Unchanged { soft: None }
}

/// The first thing every archcar daemon entrypoint does (the `archcar` binary
/// and `archductor --archcar-serve`, which clients launch by default), before
/// it opens anything. A refusal goes to stderr, the service log, since no
/// logger exists yet; the outcome is returned for an entrypoint that logs it
/// once its logger is up.
pub fn raise_for_daemon() -> FdLimitOutcome {
    let outcome = raise_nofile_limit();
    if let FdLimitOutcome::Failed { soft } = outcome {
        eprintln!("{}", failed_message(soft));
    }
    outcome
}

/// What a daemon says when it could not raise its limit.
pub fn failed_message(soft: Option<u64>) -> String {
    format!(
        "archcar could not raise its open-file soft limit (still {soft:?}); \
         agent spawns may fail with \"Too many open files\""
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchd_default_is_raised_to_the_hard_limit() {
        assert_eq!(planned_soft_limit(Some(256), Some(10_240)), Some(10_240));
    }

    #[test]
    fn an_unlimited_or_huge_hard_limit_is_capped() {
        assert_eq!(planned_soft_limit(Some(256), None), Some(TARGET_SOFT_LIMIT));
        assert_eq!(
            planned_soft_limit(Some(1024), Some(1 << 40)),
            Some(TARGET_SOFT_LIMIT)
        );
    }

    #[test]
    fn a_limit_already_high_enough_is_left_alone() {
        assert_eq!(planned_soft_limit(Some(65_536), Some(65_536)), None);
        assert_eq!(planned_soft_limit(Some(100_000), None), None);
        assert_eq!(planned_soft_limit(None, None), None);
        // Soft already equals a low hard limit: nothing to gain.
        assert_eq!(planned_soft_limit(Some(512), Some(512)), None);
    }

    #[test]
    fn a_refused_target_falls_back_to_open_max_on_macos_shapes() {
        assert_eq!(
            fallback_soft_limit(Some(256), TARGET_SOFT_LIMIT),
            Some(DARWIN_OPEN_MAX)
        );
        // Already at or past OPEN_MAX, or the refused target was not above
        // it: retrying cannot help.
        assert_eq!(fallback_soft_limit(Some(10_240), TARGET_SOFT_LIMIT), None);
        assert_eq!(fallback_soft_limit(Some(256), 4096), None);
        assert_eq!(fallback_soft_limit(None, TARGET_SOFT_LIMIT), None);
    }

    #[cfg(unix)]
    #[test]
    fn raising_leaves_the_soft_limit_at_least_the_planned_floor() {
        use rustix::process::{getrlimit, Resource};

        let before = getrlimit(Resource::Nofile);
        let outcome = raise_nofile_limit();
        let after = getrlimit(Resource::Nofile);
        // The hard limit is never changed.
        assert_eq!(before.maximum, after.maximum);
        match outcome {
            FdLimitOutcome::Raised { to, .. } => {
                assert_eq!(after.current, Some(to));
                assert!(before.current.is_some_and(|soft| soft < to));
            }
            FdLimitOutcome::Unchanged { soft } => assert_eq!(after.current, soft),
            FdLimitOutcome::Failed { soft } => {
                panic!("raising RLIMIT_NOFILE failed in the test process (soft {soft:?})")
            }
        }
        // A second call has nothing left to do, even where the first one
        // only got as far as the OPEN_MAX fallback.
        assert_eq!(
            raise_nofile_limit(),
            FdLimitOutcome::Unchanged {
                soft: getrlimit(Resource::Nofile).current
            }
        );
    }
}
