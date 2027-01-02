//! Everything the app asks of the computer it runs on, split by concern:
//!
//! - [`platform`]: which operating system this is, known at compile time.
//! - [`window`]: minimize, maximize, close, focus, and the folder picker.
//! - [`links`]: the policy for links in agent output.
//! - [`open`]: opening links, files and folders, and the guard that turns
//!   local-only actions off while a remote machine is connected.
//! - [`editors`]: the table of editors.
//! - [`github`]: the `gh` and `git` calls the app makes itself.
//! - [`host`]: running programs, real or scripted for tests (`system` is
//!   the real half).
//! - [`log`]: the app's log file.
//! - [`alerts`]: system notifications, the finished-chat sound, and
//!   do-not-disturb.
//! - [`crash`]: what happens when the app panics.
//! - [`trace`]: warnings and errors from `tracing`, written to the log.
//! - [`updater`]: the app updating itself.
//!
//! Electron had all of this in one 1,032-line `main.ts` around module-level
//! variables. Here the only state is [`Os`], one field of `AppState`.

pub mod alerts;
pub mod crash;
pub mod editors;
pub mod flavor;
pub mod github;
pub mod host;
pub mod links;
pub mod log;
pub mod open;
pub mod platform;
mod system;
pub mod trace;
pub mod updater;
pub mod window;

use archductor_core::paths::AppPaths;

use crate::state::AppState;

pub use alerts::Alerts;
pub use host::Host;
pub use log::{Category, Log};
pub use platform::{Platform, WindowControls};
pub use updater::Updater;

/// The app's hold on the operating system. Lives at `app.os`.
pub struct Os {
    pub host: Host,
    pub log: Log,
    /// Notifications and sounds, real or recorded.
    pub alerts: Alerts,
    /// The platform to behave as. Always [`Platform::CURRENT`] in the running
    /// app; a test sets another to draw that platform's window frame.
    pub platform: Platform,
    /// Whether the window has keyboard focus. Starts `true`: a window opens
    /// focused, and the first event comes only when that changes.
    pub window_focused: bool,
    /// An open/link failure that a later success may clear, if the notice on
    /// screen is still the same failure.
    pub open_notice: Option<(String, String)>,
    /// The app updating itself: live, scripted, or off.
    pub updater: Updater,
}

impl Os {
    /// The real computer, logging to Archductor's log directory.
    #[must_use]
    pub fn system(paths: &AppPaths) -> Self {
        Self::new(
            Host::system(),
            Log::for_paths(paths),
            Alerts::System,
            Updater::system(),
        )
    }

    /// Nothing real: a scripted host and a log kept in memory. For tests and
    /// headless renders, which must not start programs or write files.
    #[must_use]
    pub fn scripted() -> Self {
        Self::new(
            Host::scripted(),
            Log::memory(),
            Alerts::scripted(),
            Updater::scripted(),
        )
    }

    fn new(host: Host, log: Log, alerts: Alerts, updater: Updater) -> Self {
        Self {
            host,
            log,
            alerts,
            platform: Platform::CURRENT,
            window_focused: true,
            open_notice: None,
            updater,
        }
    }
}

/// Do blocking work on the host off the UI thread, then apply what it
/// returned as a state change.
///
/// `apply` always runs, exactly once. On a scripted host both halves run
/// before this returns, so tests see the result immediately.
pub fn run<T: Send + 'static>(
    app: &mut AppState,
    work: impl FnOnce(&Host) -> T + Send + 'static,
    apply: impl FnOnce(&mut AppState, T) + Send + 'static,
) {
    let host = app.os.host.clone();
    if host.is_threaded() {
        let ui = app.daemon.clone();
        crate::daemon::spawn_or_run(move || {
            let outcome = work(&host);
            ui.apply(move |app| apply(app, outcome));
        });
    } else {
        let outcome = work(&host);
        apply(app, outcome);
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod window_tests;
