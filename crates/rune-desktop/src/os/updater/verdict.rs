//! Telling one failed update from another without reading error text.
//!
//! The updater reports every failure as a sentence. Electron decided what
//! had happened by matching `/signature|not signed|codesign/i` against one.
//! Here the app watches the updater's own checks instead: it stands in
//! front of the signature check and the feed, notes which of them refused,
//! and knows what the updater was doing when it stopped. [`classify`] turns
//! that into a [`FailureKind`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rune_update::feed::{CheckCtx, Feed, FeedOutcome, VersionPolicy};
use rune_update::model::{UpdateError, UpdateErrorKind};
use rune_update::platform::{Platform, StageStep};
use rune_update::store::UpdateStore;
use rune_update::{SignatureVerifier, VerificationKey};

use crate::domain::updates::FailureKind;

/// What the updater was doing when it failed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    /// Reading the list of releases.
    #[default]
    Check,
    /// Downloading the update and checking it.
    Stage,
    /// Putting it in place.
    Install,
}

/// What was seen during one attempt. Shared with the watchers below, which
/// run on the updater's thread.
#[derive(Default)]
pub struct Evidence {
    /// The signature check on the feed said no.
    signature_refused: AtomicBool,
    /// The feed's release number is behind one already seen.
    sequence_behind: AtomicBool,
    /// The feed's own reading of the release list failed in a way that
    /// means "do not trust this", not "try again".
    feed_refused: AtomicBool,
    /// The updater's backend, once it exists, to ask whether a failed
    /// download was refused outright.
    platform: Mutex<Option<Arc<dyn Platform>>>,
}

impl Evidence {
    /// A new attempt: forget what the last one saw.
    fn reset(&self) {
        self.signature_refused.store(false, Ordering::Release);
        self.sequence_behind.store(false, Ordering::Release);
        self.feed_refused.store(false, Ordering::Release);
    }

    pub fn attach(&self, platform: Arc<dyn Platform>) {
        *self.platform.lock().unwrap_or_else(PoisonError::into_inner) = Some(platform);
    }

    /// Whether the backend refused the download itself (it failed a check)
    /// as opposed to failing to fetch it.
    fn stage_refused(&self) -> bool {
        self.platform
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|platform| !platform.stage_allows_external_fallback())
    }

    /// Everything [`classify`] needs, read at the moment of failure.
    #[must_use]
    pub fn observed(&self, phase: Phase, step: Option<StageStep>) -> Observed {
        Observed {
            phase,
            step,
            signature_refused: self.signature_refused.load(Ordering::Acquire),
            sequence_behind: self.sequence_behind.load(Ordering::Acquire),
            feed_refused: self.feed_refused.load(Ordering::Acquire),
            stage_refused: phase == Phase::Stage && self.stage_refused(),
        }
    }
}

/// A snapshot of [`Evidence`], plain data so the rule can be tested.
// Four separate observations, each true or false on its own.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Observed {
    pub phase: Phase,
    /// The last step of the download the updater reported.
    pub step: Option<StageStep>,
    pub signature_refused: bool,
    pub sequence_behind: bool,
    pub feed_refused: bool,
    pub stage_refused: bool,
}

/// The one rule for what a failure was.
#[must_use]
pub fn classify(seen: Observed) -> FailureKind {
    if seen.signature_refused {
        return FailureKind::NotTrusted;
    }
    if seen.sequence_behind {
        return FailureKind::Older;
    }
    match seen.phase {
        Phase::Check if seen.feed_refused => FailureKind::NotTrusted,
        Phase::Check => FailureKind::CheckFailed,
        // A refusal while the bytes were arriving or being unpacked (some
        // formats are checked as they unpack) is the bytes not matching what
        // the signed feed promised. A refusal after that is the app inside:
        // its code signature, its developer team, the system's verdict.
        Phase::Stage if seen.stage_refused => match seen.step {
            Some(StageStep::Downloading { .. } | StageStep::Patching | StageStep::Unpacking) => {
                FailureKind::Damaged
            }
            Some(StageStep::Verifying) | None => FailureKind::NotTrusted,
        },
        Phase::Stage => FailureKind::DownloadFailed,
        Phase::Install => FailureKind::InstallFailed,
    }
}

/// The signature check, with a note taken when it refuses.
pub struct WatchedVerifier<V> {
    pub inner: V,
    pub evidence: Arc<Evidence>,
}

impl<V: SignatureVerifier> SignatureVerifier for WatchedVerifier<V> {
    fn verify(
        &self,
        allowed_keys: &[VerificationKey],
        message: &[u8],
        signature: &str,
    ) -> Result<(), UpdateError> {
        let outcome = self.inner.verify(allowed_keys, message, signature);
        if outcome.is_err() {
            self.evidence
                .signature_refused
                .store(true, Ordering::Release);
        }
        outcome
    }
}

/// The feed, with a note taken of how a read went. Every attempt starts
/// with a read, so this is also where the notes of the last one are cleared.
pub struct WatchedFeed {
    pub inner: Arc<dyn Feed>,
    pub store: Arc<dyn UpdateStore>,
    pub evidence: Arc<Evidence>,
    /// The channel whose high-water mark an offer is held against.
    pub channel: String,
}

impl WatchedFeed {
    /// Whether `outcome` offers a release numbered below one already seen,
    /// or a different download under the number of the one already seen
    /// (a feed that says two things at once). The updater refuses both
    /// itself, after this read has returned; this only notes why.
    fn is_behind(&self, outcome: &FeedOutcome) -> bool {
        let FeedOutcome::Available(candidate) = outcome else {
            return false;
        };
        let Some(offered) = candidate.offer.sequence else {
            return false;
        };
        let digest = candidate
            .offer
            .payload
            .as_ref()
            .map(|payload| payload.checksum.to_tagged_string());
        self.store.load().is_ok_and(|data| {
            data.sequence_for_channel(&self.channel, &self.channel)
                .is_some_and(|seen| {
                    let renumbered = offered == seen.last_sequence
                        && digest
                            .as_deref()
                            .is_some_and(|digest| !digest.eq_ignore_ascii_case(&seen.last_digest));
                    offered < seen.last_sequence || renumbered
                })
        })
    }
}

impl WatchedFeed {
    /// Whether `outcome` offers a download with no signature at all. The
    /// updater refuses it, since the app requires one, but does so without
    /// asking the signature check, so nothing else would note that the
    /// refusal was about trust and not about reaching the server.
    fn is_unsigned(outcome: &FeedOutcome) -> bool {
        let FeedOutcome::Available(candidate) = outcome else {
            return false;
        };
        candidate.offer.payload.as_ref().is_some_and(|payload| {
            payload
                .signature
                .as_deref()
                .is_none_or(|signature| signature.trim().is_empty())
        })
    }
}

impl Feed for WatchedFeed {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn check(&self, ctx: &CheckCtx<'_>) -> Result<FeedOutcome, UpdateError> {
        self.evidence.reset();
        let outcome = self.inner.check(ctx);
        match &outcome {
            Ok(found) => {
                if self.is_behind(found) {
                    self.evidence.sequence_behind.store(true, Ordering::Release);
                }
                if Self::is_unsigned(found) {
                    self.evidence.feed_refused.store(true, Ordering::Release);
                }
            }
            Err(error) => match error.kind() {
                UpdateErrorKind::Verification(_) => {
                    self.evidence.feed_refused.store(true, Ordering::Release);
                }
                UpdateErrorKind::DowngradeRejected { .. }
                | UpdateErrorKind::EquivocationRejected { .. } => {
                    self.evidence.sequence_behind.store(true, Ordering::Release);
                }
                _ => {}
            },
        }
        outcome
    }

    fn external_artifact_url(&self, ctx: &CheckCtx<'_>, target_slug: &str) -> Option<String> {
        self.inner.external_artifact_url(ctx, target_slug)
    }

    fn with_channel(&self, channel: &str, policy: VersionPolicy) -> Option<Arc<dyn Feed>> {
        self.inner.with_channel(channel, policy)
    }
}

#[cfg(test)]
mod tests {
    use rune_update::platform::StageStep;

    use super::{Observed, Phase, classify};
    use crate::domain::updates::FailureKind;

    fn during(phase: Phase) -> Observed {
        Observed {
            phase,
            ..Observed::default()
        }
    }

    #[test]
    fn a_refused_signature_is_not_trusted_whatever_else_happened() {
        for phase in [Phase::Check, Phase::Stage, Phase::Install] {
            let seen = Observed {
                signature_refused: true,
                ..during(phase)
            };
            assert_eq!(classify(seen), FailureKind::NotTrusted, "{phase:?}");
        }
    }

    #[test]
    fn a_release_numbered_below_one_already_seen_is_older() {
        let seen = Observed {
            sequence_behind: true,
            ..during(Phase::Check)
        };
        assert_eq!(classify(seen), FailureKind::Older);
    }

    #[test]
    fn a_list_that_cannot_be_read_is_a_failed_check() {
        assert_eq!(classify(during(Phase::Check)), FailureKind::CheckFailed);
    }

    #[test]
    fn a_list_the_feed_would_not_trust_is_not_trusted() {
        let seen = Observed {
            feed_refused: true,
            ..during(Phase::Check)
        };
        assert_eq!(classify(seen), FailureKind::NotTrusted);
    }

    #[test]
    fn bytes_that_do_not_match_the_feed_are_damaged() {
        for step in [
            StageStep::Downloading { delta: false },
            StageStep::Unpacking,
        ] {
            let seen = Observed {
                stage_refused: true,
                step: Some(step),
                ..during(Phase::Stage)
            };
            assert_eq!(classify(seen), FailureKind::Damaged, "{step:?}");
        }
    }

    #[test]
    fn an_app_that_fails_its_own_checks_is_not_trusted() {
        for step in [Some(StageStep::Verifying), None] {
            let seen = Observed {
                stage_refused: true,
                step,
                ..during(Phase::Stage)
            };
            assert_eq!(classify(seen), FailureKind::NotTrusted, "{step:?}");
        }
    }

    #[test]
    fn a_download_that_stops_is_a_failed_download() {
        let seen = Observed {
            step: Some(StageStep::Downloading { delta: false }),
            ..during(Phase::Stage)
        };
        assert_eq!(classify(seen), FailureKind::DownloadFailed);
    }

    #[test]
    fn anything_after_the_checks_is_a_failed_install() {
        assert_eq!(classify(during(Phase::Install)), FailureKind::InstallFailed);
    }
}
