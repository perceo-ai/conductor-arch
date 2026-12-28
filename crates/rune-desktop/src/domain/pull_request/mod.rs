//! A workspace's pull request: where it stands, the one thing to do next,
//! and what its checks say.
//!
//! Everything the pull request strip and the Checks panel decide is decided
//! here, as data with tests, so the views only draw. The CLI shows the same
//! facts; this belongs in `archductor-core` (see `docs/rune/CLEANUP.md`).

mod cadence;
mod checks;
mod links;
mod outcome;
mod readiness;
mod ship;
mod standing;
#[cfg(test)]
pub(crate) mod tests;

pub use cadence::{SUMMARY_BUSY_EVERY, SUMMARY_IDLE_EVERY, SYNC_EVERY, summary_due, worth_syncing};
pub use checks::ChecksSummary;
pub use links::PullRequestLinks;
pub use outcome::{Outcome, SHOWN_RUNS, run_outcome};
pub use readiness::{Readiness, ReadinessCheck, ReviewDecision};
#[cfg(test)]
pub(crate) use ship::tests::run as ship_run;
pub use ship::{NextButton, Notice, Offer, Said};
pub use standing::{Action, Standing, Strip};
