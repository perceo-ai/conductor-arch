//! The running updater: Rune's update service on its own thread, read from
//! the UI thread once a frame.

use std::sync::{Arc, Mutex, PoisonError};

use rune::{AppHandle, QuitReason, Tx, Waker};
use rune_update::hooks::UpdateHooks;
use rune_update::machine::View;
use rune_update::platform::StageStep;
use rune_update::service::{Answer, QuitDecision, QuitRequester, Ticket, UpdaterService};

use super::platform;
use super::verdict::{Evidence, Phase, classify};
use crate::domain::updates::{
    Delivery, Failure, FailureKind, Off, Progress, Ready, Status, Version,
};
use crate::os::{Category, Log};
use crate::state::AppState;

/// The updater writes to the app's log instead of standard error.
struct LogHooks(Log);

impl UpdateHooks for LogHooks {
    fn on_log(&self, is_error: bool, message: &str) {
        let category = if is_error {
            Category::Error
        } else {
            Category::App
        };
        self.0.write(category, message);
    }
}

/// What the app must do with its window after a read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    /// Close, and let the helper start the new version.
    Relaunch,
    /// Close; the helper does not start anything.
    Quit,
}

pub struct Live {
    service: UpdaterService,
    evidence: Arc<Evidence>,
    /// What the service was last seen doing, to know what a failure was a
    /// failure of.
    phase: Phase,
    step: Option<StageStep>,
    /// A failure is classified once, when it appears, and kept.
    failure: Option<(String, FailureKind)>,
    install: Option<Ticket>,
    log: Log,
    /// The stale feed of this check has been written to the log.
    stale_noted: bool,
}

impl Live {
    /// Start the service. `None` when the build has no usable key.
    pub fn start(ui: &AppHandle<AppState>, log: &Log) -> Option<Self> {
        let config = platform::config()?;
        let evidence = Arc::new(Evidence::default());
        let hooks: Arc<dyn UpdateHooks> = Arc::new(LogHooks(log.clone()));

        // Any news from the service's thread asks for a frame, and the
        // frame hook reads it.
        let wake = ui.clone();
        let waker: Waker = Arc::new(move || {
            wake.update(|_: &mut AppState, tx: &mut Tx| tx.request_poll());
        });

        let make_config = config.clone();
        let make_evidence = Arc::clone(&evidence);
        let make_hooks = Arc::clone(&hooks);
        let service = UpdaterService::start(
            &config,
            Box::new(move || platform::make(&make_config, &make_evidence, make_hooks)),
            None,
            Some(hooks),
            Some(quit_requester(ui)),
            Some(waker),
        );
        Some(Self {
            service,
            evidence,
            phase: Phase::default(),
            step: None,
            failure: None,
            install: None,
            log: log.clone(),
            stale_noted: false,
        })
    }

    pub fn check(&mut self) {
        // The answer is read from the service's state, not from a ticket.
        let ticket = self.service.check();
        self.service.forget(ticket);
    }

    pub fn install(&mut self) {
        if self.install.is_none() {
            self.install = Some(self.service.install());
        }
    }

    /// Read the service. Returns where it stands and whether the app
    /// should now close for the update.
    pub fn read(&mut self, window_focused: bool, tx: &mut Tx) -> (Status, Option<Leave>) {
        self.service.set_app_focused(window_focused);
        let _ = self.service.poll();

        let mut failed_install = None;
        if let Some(ticket) = self.install
            && let Some(answer) = self.service.take_answer(ticket)
        {
            self.install = None;
            if let Answer::Installed(Err(reason)) = answer {
                // The app was asked to close for an update that then did
                // not start. Stay open.
                tx.cancel_quit();
                failed_install = Some(reason);
            }
        }
        // An update that was put in place and put back, reported by the
        // old version on its next start.
        let failed_install = failed_install.or_else(|| self.service.take_apply_error());

        let snapshot = self.service.snapshot();
        let view = snapshot.state.clone();
        let progress = snapshot.progress;
        match &view {
            View::Checking => self.phase = Phase::Check,
            View::Downloading(_) => self.phase = Phase::Stage,
            View::Installing(_) => self.phase = Phase::Install,
            _ => {}
        }
        if let Some(progress) = progress {
            self.step = Some(progress.step);
        }
        if !matches!(view, View::Error(_)) {
            self.failure = None;
        }
        self.note_stale_feed(&view);

        let leave = self.service.take_handoff_quit().then(|| {
            if self.service.relaunches() {
                Leave::Relaunch
            } else {
                Leave::Quit
            }
        });
        let status = match failed_install {
            Some(detail) => Status::Failed(Failure {
                kind: FailureKind::InstallFailed,
                detail,
            }),
            None => self.status(
                view,
                progress.map(|progress| Progress {
                    received: progress.downloaded,
                    total: progress.total,
                }),
            ),
        };
        (status, leave)
    }

    /// The updater answers a feed numbered below one it has accepted by
    /// offering nothing, which is right: a server may hand out an old copy
    /// of the feed for a while, and that is not worth a person's attention.
    /// It is worth a line in the log, since it is also what replaying an old
    /// release looks like.
    fn note_stale_feed(&mut self, view: &View) {
        match view {
            View::Checking => self.stale_noted = false,
            View::UpToDate if !self.stale_noted => {
                if self.evidence.observed(Phase::Check, None).sequence_behind {
                    self.stale_noted = true;
                    self.log.write(
                        Category::App,
                        "updates: ignored a feed numbered below one already accepted",
                    );
                }
            }
            _ => {}
        }
    }

    fn status(&mut self, view: View, progress: Option<Progress>) -> Status {
        let ready = |version: String, delivery| {
            Version::parse(&version).map_or(Status::Idle, |version| {
                Status::Ready(Ready { version, delivery })
            })
        };
        match view {
            View::Starting | View::Idle => Status::Idle,
            View::Disabled => Status::Off(Off::UnknownInstall),
            View::Checking => Status::Checking,
            View::UpToDate => Status::UpToDate,
            View::Downloading(version) => {
                Version::parse(&version).map_or(Status::Checking, |version| Status::Downloading {
                    version,
                    progress,
                })
            }
            // Installed on disk by another copy of the app: restarting
            // this one is all that is left.
            View::Installed(version) | View::Ready(version) => ready(version, Delivery::Restart),
            View::DownloadRequired(version) => ready(version, Delivery::Download),
            View::Installing(version) => {
                Version::parse(&version).map_or(Status::Idle, Status::Installing)
            }
            View::Error(detail) => {
                let kind = match &self.failure {
                    Some((seen, kind)) if *seen == detail => *kind,
                    _ => {
                        let kind = classify(self.evidence.observed(self.phase, self.step));
                        self.failure = Some((detail.clone(), kind));
                        kind
                    }
                };
                Status::Failed(Failure { kind, detail })
            }
        }
    }
}

/// How the service asks the app to close: through Rune's own quit, so the
/// app's quit hook (which saves preferences) runs first.
fn quit_requester(ui: &AppHandle<AppState>) -> QuitRequester {
    let ui = ui.clone();
    Arc::new(move |_attempt, reply| {
        let reply = Mutex::new(Some(reply));
        let after = ui.clone();
        ui.request_quit_then(QuitReason::Update, move |approved| {
            let decision = if approved {
                QuitDecision::Approved
            } else {
                QuitDecision::Cancelled
            };
            let reply = reply.lock().unwrap_or_else(PoisonError::into_inner).take();
            if let Some(reply) = reply {
                reply(decision);
            }
            after.update(|_: &mut AppState, tx: &mut Tx| tx.request_poll());
        });
    })
}
