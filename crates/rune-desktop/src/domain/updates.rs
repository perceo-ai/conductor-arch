//! App updates: where an update stands, and when the person may be asked to
//! restart for one.
//!
//! Rules and types only. Finding, downloading and installing an update is
//! `os::updater`; the words are `strings::updates`.
//!
//! The one rule that matters: an update never asks for a restart while an
//! agent is working. Restarting under a running agent is the thing an update
//! prompt must not cause, so the offer waits for the last one to stop,
//! however long that takes.

use std::cmp::Ordering;

use archductor_core::update_check::compare_versions;

use super::WorkspaceFacts;

/// A released version of the app, as the update feed names it.
///
/// Two spellings of one release (`v1.2.0`, `1.2.0`) are the same version:
/// compare with [`Version::same_as`], never as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version(String);

impl Version {
    /// `None` for text with nothing in it.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches(['v', 'V']);
        (!text.is_empty()).then(|| Self(text.to_owned()))
    }

    /// The version without a leading `v`, for showing and for saving.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The one comparison of versions in the app. It is core's, so the
    /// command line and the app never disagree about which is newer.
    #[must_use]
    pub fn cmp_release(&self, other: &Self) -> Ordering {
        compare_versions(&self.0, &other.0)
    }

    #[must_use]
    pub fn same_as(&self, other: &Self) -> bool {
        self.cmp_release(other) == Ordering::Equal
    }

    #[must_use]
    pub fn newer_than(&self, other: &Self) -> bool {
        self.cmp_release(other) == Ordering::Greater
    }
}

/// How an update that was found reaches the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// It is downloaded and checked. Restarting the app installs it.
    Restart,
    /// This copy of the app cannot replace itself (the system's package
    /// manager owns it, or it sits somewhere it may not write). The person
    /// downloads the new version.
    Download,
}

/// An update the person can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    pub version: Version,
    pub delivery: Delivery,
}

/// Why this copy of the app does not look for updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Off {
    /// Built from source, not from a release: there is nothing to replace
    /// it with.
    DevelopmentBuild,
    /// The app could not tell how it was installed, so it will not replace
    /// itself.
    UnknownInstall,
}

/// How far a download has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub received: u64,
    pub total: u64,
}

impl Progress {
    /// Whole percent, 0 to 100. `None` when the size is not known.
    #[must_use]
    pub fn percent(self) -> Option<u8> {
        if self.total == 0 {
            return None;
        }
        let share = self.received.min(self.total).saturating_mul(100) / self.total;
        u8::try_from(share).ok()
    }
}

/// What went wrong, as the app tells it apart. Decided from what the updater
/// was doing and which of its checks refused, never from the text of an
/// error (Electron matched `/signature|not signed|codesign/i`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// The list of releases could not be read: offline, or the server is
    /// down. Checking again later may work.
    CheckFailed,
    /// The update is not signed by Archductor's release key, or the
    /// downloaded app is not signed by Archductor's developer identity.
    NotTrusted,
    /// The download does not match what the release says it should be.
    Damaged,
    /// The server offered a release older than one this app has already
    /// seen.
    Older,
    /// The download stopped before it finished.
    DownloadFailed,
    /// The update was downloaded and checked but could not be put in place,
    /// or the new version did not start and the old one was put back.
    InstallFailed,
}

impl FailureKind {
    /// The update itself was refused. Trying again will not help, and the
    /// person should hear about it even if they did not ask.
    #[must_use]
    pub const fn is_refusal(self) -> bool {
        matches!(self, Self::NotTrusted | Self::Damaged | Self::Older)
    }
}

/// An update that did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    /// What the updater reported, for the log and the second line of a
    /// message. Never shown alone.
    pub detail: String,
}

/// Where the updater stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    /// Not looking, and why.
    Off(Off),
    /// Nothing has been checked yet this run.
    #[default]
    Idle,
    Checking,
    UpToDate,
    Downloading {
        version: Version,
        progress: Option<Progress>,
    },
    Ready(Ready),
    /// The app is about to close so the update can be put in place.
    Installing(Version),
    Failed(Failure),
}

impl Status {
    /// The update waiting on the person, if there is one.
    #[must_use]
    pub const fn ready(&self) -> Option<&Ready> {
        match self {
            Self::Ready(ready) => Some(ready),
            _ => None,
        }
    }

    /// Whether the updater is in the middle of something, so a second
    /// "check now" would only queue behind it.
    #[must_use]
    pub const fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading { .. } | Self::Installing(_)
        )
    }
}

/// Nothing is running anywhere: no agent session and no run script, in any
/// workspace. Archived workspaces count; a session in one is still a session.
#[must_use]
pub fn agents_idle(workspaces: &[WorkspaceFacts]) -> bool {
    workspaces
        .iter()
        .all(|workspace| workspace.activity.is_none())
}

/// Everything that decides whether to raise the update prompt now.
#[derive(Debug, Clone, Copy)]
pub struct Offer<'a> {
    pub ready: Option<&'a Ready>,
    /// False until the workspaces have been read once. A list that has not
    /// arrived looks exactly like a quiet computer, and offering before the
    /// first read would put the prompt up ahead of a running agent.
    pub inventory_loaded: bool,
    pub agents_idle: bool,
    /// A person is in the middle of a message. It is kept over a restart,
    /// but nobody wants to be asked for one while typing.
    pub writing: bool,
    /// The version the person said no to, on this run or an earlier one.
    pub dismissed: Option<&'a Version>,
    /// The version already offered this run.
    pub offered: Option<&'a Version>,
}

impl Offer<'_> {
    /// At most one prompt per version: a version the person dismissed, or
    /// one already on screen, is not raised again. The next version is.
    #[must_use]
    pub fn due(&self) -> bool {
        let Some(ready) = self.ready else {
            return false;
        };
        let answered =
            |seen: Option<&Version>| seen.is_some_and(|seen| seen.same_as(&ready.version));
        self.inventory_loaded
            && self.agents_idle
            && !self.writing
            && !answered(self.dismissed)
            && !answered(self.offered)
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::archcar::protocol::ArchcarWorkspaceSummary;

    use super::{
        Delivery, FailureKind, Offer, Progress, Ready, Status, Version, WorkspaceFacts, agents_idle,
    };
    use crate::testing::fixtures;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn ready(text: &str) -> Ready {
        Ready {
            version: version(text),
            delivery: Delivery::Restart,
        }
    }

    fn workspace(change: impl FnOnce(&mut ArchcarWorkspaceSummary)) -> WorkspaceFacts {
        let mut summary = fixtures::workspace(1, "quiet", "conductor");
        summary.active_sessions = 0;
        summary.run_running = false;
        change(&mut summary);
        WorkspaceFacts::from_summary(&summary)
    }

    #[test]
    fn a_leading_v_does_not_make_another_version() {
        assert!(version("v1.2.0").same_as(&version("1.2.0")));
        assert_eq!(version(" V1.2.0 ").as_str(), "1.2.0");
        assert!(Version::parse("  ").is_none());
        assert!(Version::parse("v").is_none());
    }

    #[test]
    fn versions_order_by_number_and_a_prerelease_sorts_below_its_release() {
        assert!(version("1.10.0").newer_than(&version("1.9.9")));
        assert!(!version("1.0.0").newer_than(&version("1.0.0")));
        assert!(version("1.0.0").newer_than(&version("1.0.0-rc.1")));
    }

    #[test]
    fn nothing_running_anywhere_is_idle() {
        assert!(agents_idle(&[]));
        assert!(agents_idle(&[workspace(|_| {}), workspace(|_| {})]));
    }

    #[test]
    fn one_agent_session_or_one_run_script_is_not_idle() {
        let agent = workspace(|summary| summary.active_sessions = 1);
        let script = workspace(|summary| summary.run_running = true);
        assert!(!agents_idle(&[workspace(|_| {}), agent]));
        assert!(!agents_idle(&[script]));
    }

    #[test]
    fn a_session_in_an_archived_workspace_still_counts() {
        let archived = workspace(|summary| {
            summary.status = "archived".to_owned();
            summary.active_sessions = 1;
        });
        assert!(!agents_idle(&[archived]));
    }

    fn offer(ready: &Ready) -> Offer<'_> {
        Offer {
            ready: Some(ready),
            inventory_loaded: true,
            agents_idle: true,
            writing: false,
            dismissed: None,
            offered: None,
        }
    }

    #[test]
    fn an_update_waits_for_a_message_being_written() {
        let ready = ready("1.1.0");
        let writing = Offer {
            writing: true,
            ..offer(&ready)
        };
        assert!(!writing.due());
    }

    #[test]
    fn a_ready_update_is_offered_on_a_quiet_computer() {
        assert!(offer(&ready("1.1.0")).due());
    }

    #[test]
    fn nothing_ready_means_nothing_to_offer() {
        let ready = ready("1.1.0");
        assert!(
            !Offer {
                ready: None,
                ..offer(&ready)
            }
            .due()
        );
    }

    #[test]
    fn it_waits_for_the_workspaces_to_be_read() {
        let ready = ready("1.1.0");
        assert!(
            !Offer {
                inventory_loaded: false,
                ..offer(&ready)
            }
            .due()
        );
    }

    #[test]
    fn it_waits_while_an_agent_is_working() {
        let ready = ready("1.1.0");
        assert!(
            !Offer {
                agents_idle: false,
                ..offer(&ready)
            }
            .due()
        );
    }

    #[test]
    fn a_dismissed_version_is_not_offered_again_but_the_next_is() {
        let dismissed = version("v1.1.0");
        let same = ready("1.1.0");
        let next = ready("1.2.0");
        assert!(
            !Offer {
                dismissed: Some(&dismissed),
                ..offer(&same)
            }
            .due()
        );
        assert!(
            Offer {
                dismissed: Some(&dismissed),
                ..offer(&next)
            }
            .due()
        );
    }

    #[test]
    fn a_version_is_offered_once_a_run() {
        let ready = ready("1.1.0");
        let offered = version("1.1.0");
        assert!(
            !Offer {
                offered: Some(&offered),
                ..offer(&ready)
            }
            .due()
        );
    }

    #[test]
    fn progress_is_a_whole_percent_and_unknown_without_a_size() {
        assert_eq!(
            Progress {
                received: 1,
                total: 3
            }
            .percent(),
            Some(33)
        );
        assert_eq!(
            Progress {
                received: 9,
                total: 3
            }
            .percent(),
            Some(100)
        );
        assert_eq!(
            Progress {
                received: 5,
                total: 0
            }
            .percent(),
            None
        );
    }

    #[test]
    fn only_a_refused_update_is_a_refusal() {
        for kind in [
            FailureKind::NotTrusted,
            FailureKind::Damaged,
            FailureKind::Older,
        ] {
            assert!(kind.is_refusal(), "{kind:?}");
        }
        for kind in [
            FailureKind::CheckFailed,
            FailureKind::DownloadFailed,
            FailureKind::InstallFailed,
        ] {
            assert!(!kind.is_refusal(), "{kind:?}");
        }
    }

    #[test]
    fn busy_covers_what_is_under_way() {
        assert!(Status::Checking.is_busy());
        assert!(Status::Installing(version("1.1.0")).is_busy());
        assert!(!Status::UpToDate.is_busy());
        assert!(!Status::Ready(ready("1.1.0")).is_busy());
        assert_eq!(Status::Ready(ready("1.1.0")).ready(), Some(&ready("1.1.0")));
    }
}
