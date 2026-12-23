//! How an update request ended, as a type.
//!
//! The daemon refuses to update while agents are working, and says so only
//! in the text of its refusal. Electron branched on that text in the view.
//! [`classify`] is the one place it is read; everything after it matches on
//! [`ApplyOutcome`].

use archductor_core::archcar::protocol::ArchcarResponse;
use archductor_core::self_update::AppliedUpdate;

use crate::daemon::DaemonError;
use crate::expect_response;

/// What the daemon's refusal says when agents are working. Core has no
/// typed form of it yet (see `docs/rune/CLEANUP.md`).
const AGENTS_BUSY_MARKER: &str = "mid-turn";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// The new version is installed; the daemon is restarting into it.
    Applied(AppliedUpdate),
    /// Refused because agents are working. Forcing it would stop them.
    AgentsBusy,
    /// The app moved to another machine meanwhile. Nothing to show.
    Dropped,
    /// Failed, with the reason written for people.
    Failed(String),
}

#[must_use]
pub fn classify(outcome: Result<ArchcarResponse, DaemonError>) -> ApplyOutcome {
    let applied = outcome.and_then(|response| {
        expect_response!(response, ArchcarResponse::UpdateApplied { update } => update)
    });
    match applied {
        Ok(update) => ApplyOutcome::Applied(update),
        Err(DaemonError::Refused(reason)) if reason.contains(AGENTS_BUSY_MARKER) => {
            ApplyOutcome::AgentsBusy
        }
        Err(DaemonError::Superseded) => ApplyOutcome::Dropped,
        Err(error) => ApplyOutcome::Failed(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::archcar::protocol::ArchcarResponse;
    use archductor_core::self_update::AppliedUpdate;

    use super::{ApplyOutcome, classify};
    use crate::daemon::DaemonError;

    #[test]
    fn a_refusal_about_working_agents_is_its_own_outcome() {
        // The daemon's own sentence, from `core/src/archcar/server.rs`.
        let refusal = "agents are mid-turn in payments-retry; updating restarts the daemon and \
                       would stop them. Retry when they finish, or force it";
        assert_eq!(
            classify(Err(DaemonError::Refused(refusal.to_owned()))),
            ApplyOutcome::AgentsBusy
        );
        // The same refusal still inside its response, as a transport that
        // does not unwrap errors would hand it over.
        assert_eq!(
            classify(Ok(ArchcarResponse::Error {
                message: refusal.to_owned()
            })),
            ApplyOutcome::AgentsBusy
        );
    }

    #[test]
    fn every_other_ending_keeps_its_meaning() {
        let update = AppliedUpdate {
            from_version: "1.0.0".to_owned(),
            to_version: "1.1.0".to_owned(),
            downloaded: true,
        };
        assert_eq!(
            classify(Ok(ArchcarResponse::UpdateApplied {
                update: update.clone()
            })),
            ApplyOutcome::Applied(update)
        );
        assert_eq!(classify(Err(DaemonError::Superseded)), ApplyOutcome::Dropped);
        assert_eq!(
            classify(Err(DaemonError::Refused("disk full".to_owned()))),
            ApplyOutcome::Failed("disk full".to_owned())
        );
        assert!(matches!(
            classify(Err(DaemonError::TimedOut)),
            ApplyOutcome::Failed(_)
        ));
    }
}
