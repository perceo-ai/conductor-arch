//! The app updating itself: looking for a newer release, downloading and
//! checking it, and swapping it in when the person says so.
//!
//! - [`identity`]: who the app is to the updater, where the feed is, whose
//!   signature counts, and every timing.
//! - [`platform`]: the backend for the system this build runs on.
//! - [`verdict`]: telling one failure from another without reading text.
//! - [`helper`]: what the executable does when the updater starts it.
//! - [`prompt`]: when to tell the person, and what happens when they answer.
//!
//! [`Updater`] is the app's hold on all of it, at `app.os.updater`. It is
//! one of three things: off (a build from source), live (Rune's update
//! service), or scripted (tests and headless renders, which must never
//! reach the network or replace a file).
//!
//! Rules for *when* to offer an update are `domain::updates`.

pub mod helper;
pub mod identity;
mod live;
pub mod platform;
pub mod prompt;
pub mod verdict;

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rune::{AppHandle, Tx};

use self::live::{Leave, Live};
use super::log::{Category, Log};
use crate::domain::updates::{Off, Status, Version};
use crate::state::AppState;

/// One thing a scripted updater was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Call {
    Check,
    Install,
}

/// What a scripted updater answers and what it was asked.
#[derive(Default)]
pub struct Script {
    status: Status,
    calls: Vec<Call>,
}

enum Backend {
    Off,
    /// Waiting for the window, which the service needs to wake.
    Pending,
    Live(Box<Live>),
    Scripted(Arc<Mutex<Script>>),
}

/// See the module documentation.
pub struct Updater {
    backend: Backend,
    status: Status,
    /// The version the prompt was raised for this run.
    offered: Option<Version>,
    /// The refusal already told, so it is told once.
    told: Option<Status>,
}

impl Updater {
    const fn new(backend: Backend, status: Status) -> Self {
        Self {
            backend,
            status,
            offered: None,
            told: None,
        }
    }

    /// The real updater, for a build that came from a release. A build
    /// from source has nothing to replace itself with and stays off.
    #[must_use]
    pub fn system() -> Self {
        if identity::updates_itself() {
            Self::new(Backend::Pending, Status::Idle)
        } else {
            Self::off()
        }
    }

    /// An updater that never looks.
    #[must_use]
    pub const fn off() -> Self {
        Self::new(Backend::Off, Status::Off(Off::DevelopmentBuild))
    }

    /// An updater that does what a test tells it. Starts off, as a build
    /// from source is, until [`Updater::script`] says otherwise.
    #[must_use]
    pub fn scripted() -> Self {
        let script = Script {
            status: Status::Off(Off::DevelopmentBuild),
            calls: Vec::new(),
        };
        Self::new(
            Backend::Scripted(Arc::new(Mutex::new(script))),
            Status::Off(Off::DevelopmentBuild),
        )
    }

    /// Start the service, now that there is a window to wake. Does nothing
    /// for an updater that is off or scripted.
    pub fn attach(&mut self, ui: &AppHandle<AppState>, log: &Log) {
        if !matches!(self.backend, Backend::Pending) {
            return;
        }
        if let Some(live) = Live::start(ui, log) {
            log.write(
                Category::App,
                &format!("looking for updates at {}", identity::feed_url()),
            );
            self.backend = Backend::Live(Box::new(live));
        } else {
            log.write(
                Category::Error,
                "updates are off: this build has no usable feed key",
            );
            self.backend = Backend::Off;
            self.status = Status::Off(Off::DevelopmentBuild);
        }
    }

    /// Where the updater stands, as of the last frame.
    #[must_use]
    pub const fn status(&self) -> &Status {
        &self.status
    }

    /// Whether this copy of the app looks for updates at all.
    #[must_use]
    pub const fn is_on(&self) -> bool {
        !matches!(self.status, Status::Off(_))
    }

    /// Tell a scripted updater where it stands. The app sees it on the
    /// next frame, as it would the real one.
    pub fn script(&self, status: Status) {
        if let Some(mut script) = self.scripted_lock() {
            script.status = status;
        }
    }

    /// What a scripted updater was asked to do, oldest first.
    #[must_use]
    pub fn calls(&self) -> Vec<Call> {
        self.scripted_lock()
            .map(|script| script.calls.clone())
            .unwrap_or_default()
    }

    fn scripted_lock(&self) -> Option<MutexGuard<'_, Script>> {
        match &self.backend {
            Backend::Scripted(script) => {
                Some(script.lock().unwrap_or_else(PoisonError::into_inner))
            }
            _ => None,
        }
    }

    fn check(&mut self) {
        match &mut self.backend {
            Backend::Live(live) => live.check(),
            Backend::Scripted(script) => {
                let mut script = script.lock().unwrap_or_else(PoisonError::into_inner);
                script.calls.push(Call::Check);
            }
            Backend::Off | Backend::Pending => {}
        }
    }

    fn install(&mut self) {
        match &mut self.backend {
            Backend::Live(live) => live.install(),
            Backend::Scripted(script) => {
                let mut script = script.lock().unwrap_or_else(PoisonError::into_inner);
                script.calls.push(Call::Install);
            }
            Backend::Off | Backend::Pending => {}
        }
    }

    /// Read the backend. Returns whether the app should close.
    fn read(&mut self, window_focused: bool, tx: &mut Tx) -> Option<Leave> {
        let (status, leave) = match &mut self.backend {
            Backend::Live(live) => live.read(window_focused, tx),
            Backend::Scripted(script) => {
                let script = script.lock().unwrap_or_else(PoisonError::into_inner);
                (script.status.clone(), None)
            }
            Backend::Off | Backend::Pending => return None,
        };
        self.status = status;
        leave
    }
}

/// The app's frame hook for updates: read the updater, close the app when
/// an install is under way, and tell the person what is new. Returns
/// whether anything a person can see changed.
pub fn poll(app: &mut AppState, tx: &mut Tx) -> bool {
    let before = app.os.updater.status.clone();
    let focused = app.os.window_focused;
    match app.os.updater.read(focused, tx) {
        Some(Leave::Relaunch) => {
            app.os
                .log
                .write(Category::App, "closing for the update helper to restart");
            tx.relaunch();
        }
        Some(Leave::Quit) => {
            app.os
                .log
                .write(Category::App, "closing for the update helper");
            tx.quit();
        }
        None => {}
    }
    let status = &app.os.updater.status;
    let changed = *status != before;
    // A download changes with every chunk; the log wants the turns only.
    if std::mem::discriminant(status) != std::mem::discriminant(&before) {
        app.os
            .log
            .write(Category::App, &format!("updates: {status:?}"));
    }
    let told = prompt::tell(app);
    changed || told
}
