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

use rune_update::feed::ChannelSwitch;
use rune_update::feed::{CheckCtx, Feed, FeedOutcome, VersionPolicy};
use rune_update::machine::Target;
use rune_update::model::{UpdateError, UpdateErrorKind};
use rune_update::platform::{LastApplyFailure, Platform, Report, StageStep};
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
    /// The last step of the download the backend said it had reached. The
    /// updater's own progress is only sampled, and a check that fails in a
    /// moment is over before the next sample.
    last_step: Mutex<Option<StageStep>>,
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
        self.note_step(None);
    }

    fn note_step(&self, step: Option<StageStep>) {
        *self
            .last_step
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = step;
    }

    fn last_step(&self) -> Option<StageStep> {
        *self
            .last_step
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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
    /// `sampled` is the last step the updater's progress showed; the step
    /// the backend itself reported wins when there is one.
    #[must_use]
    pub fn observed(&self, phase: Phase, sampled: Option<StageStep>) -> Observed {
        Observed {
            phase,
            step: self.last_step().or(sampled),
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

/// The backend, with a note taken of each step of a download as it is
/// reached. Everything else goes straight through.
pub struct WatchedPlatform {
    pub inner: Arc<dyn Platform>,
    pub evidence: Arc<Evidence>,
}

impl Platform for WatchedPlatform {
    fn version(&self) -> &str {
        self.inner.version()
    }

    fn check(&self) -> Result<Option<Target>, String> {
        self.inner.check()
    }

    fn stage(&self, report: Report<'_>) -> Result<(), String> {
        self.evidence.note_step(None);
        self.inner.stage(&|step, done, total| {
            self.evidence.note_step(Some(step));
            report(step, done, total);
        })
    }

    fn install(&self) -> Result<(), String> {
        self.inner.install()
    }

    fn install_with_click_epoch_us(&self, click_epoch_us: Option<u64>) -> Result<(), String> {
        self.inner.install_with_click_epoch_us(click_epoch_us)
    }

    fn relaunches(&self) -> bool {
        self.inner.relaunches()
    }

    fn supports_install_on_quit(&self) -> bool {
        self.inner.supports_install_on_quit()
    }

    fn installs_on_quit(&self) -> bool {
        self.inner.installs_on_quit()
    }

    fn install_on_quit(&self) {
        self.inner.install_on_quit();
    }

    fn auto_install(&self) -> bool {
        self.inner.auto_install()
    }

    fn external(&self) -> bool {
        self.inner.external()
    }

    fn external_install(&self, url: &str) -> Result<(), String> {
        self.inner.external_install(url)
    }

    fn external_install_system(&self, url: &str) -> Result<(), String> {
        self.inner.external_install_system(url)
    }

    fn fallback_download_url(&self) -> Option<String> {
        self.inner.fallback_download_url()
    }

    fn has_staged(&self) -> bool {
        self.inner.has_staged()
    }

    fn take_last_error(&self) -> Option<String> {
        self.inner.take_last_error()
    }

    fn peek_last_apply_failure(&self) -> Option<LastApplyFailure> {
        self.inner.peek_last_apply_failure()
    }

    fn clear_last_apply_failure(&self) {
        self.inner.clear_last_apply_failure();
    }

    fn take_last_apply_failure(&self) -> Option<LastApplyFailure> {
        self.inner.take_last_apply_failure()
    }

    fn pending_version_digest(&self) -> Option<(String, Option<String>)> {
        self.inner.pending_version_digest()
    }

    fn staged_digest(&self) -> Option<String> {
        self.inner.staged_digest()
    }

    fn is_install_intact(&self) -> bool {
        self.inner.is_install_intact()
    }

    fn stage_allows_external_fallback(&self) -> bool {
        self.inner.stage_allows_external_fallback()
    }

    fn cancel_in_flight(&self) {
        self.inner.cancel_in_flight();
    }

    fn resolve_feed_channel(
        &self,
        channel: &str,
        switch: ChannelSwitch,
        feed: Option<&Arc<dyn Feed>>,
    ) -> Option<Result<Arc<dyn Feed>, String>> {
        self.inner.resolve_feed_channel(channel, switch, feed)
    }

    fn set_feed_channel(
        &self,
        channel: &str,
        switch: ChannelSwitch,
        feed: Option<Arc<dyn Feed>>,
    ) -> Result<(), String> {
        self.inner.set_feed_channel(channel, switch, feed)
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
    use std::sync::Arc;

    use rune_update::machine::Target;
    use rune_update::platform::{Platform, Report, StageStep};

    use super::{Evidence, Observed, Phase, WatchedPlatform, classify};
    use crate::domain::updates::FailureKind;

    /// A backend that downloads, unpacks, then refuses the app inside.
    struct RefusesTheApp;

    impl Platform for RefusesTheApp {
        fn version(&self) -> &'static str {
            "0.0.1"
        }

        fn check(&self) -> Result<Option<Target>, String> {
            Ok(None)
        }

        fn stage(&self, report: Report<'_>) -> Result<(), String> {
            report(StageStep::Downloading { delta: false }, 1, 1);
            report(StageStep::Unpacking, 0, 0);
            report(StageStep::Verifying, 0, 0);
            Err("the app inside is signed by someone else".to_owned())
        }

        fn install(&self) -> Result<(), String> {
            Ok(())
        }

        fn stage_allows_external_fallback(&self) -> bool {
            false
        }
    }

    /// The updater's progress is sampled, so a check that fails at once is
    /// over while the last sample still says "downloading". The step the
    /// backend reported is what counts: found on macOS CI, where an app
    /// from another developer was called damaged.
    #[test]
    fn a_refusal_right_after_unpacking_is_judged_by_the_step_the_backend_reached() {
        let evidence = Arc::new(Evidence::default());
        let inner: Arc<dyn Platform> = Arc::new(RefusesTheApp);
        evidence.attach(Arc::clone(&inner));
        let watched = WatchedPlatform {
            inner,
            evidence: Arc::clone(&evidence),
        };

        assert!(watched.stage(&|_, _, _| {}).is_err());

        let stale = Some(StageStep::Downloading { delta: false });
        let seen = evidence.observed(Phase::Stage, stale);
        assert_eq!(seen.step, Some(StageStep::Verifying));
        assert_eq!(classify(seen), FailureKind::NotTrusted);
    }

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
