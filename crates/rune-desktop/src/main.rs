//! `archductor-rune`: the Archductor desktop app.

// A release build on Windows is a window, not a console program: without
// this, starting it from the Start menu opens a terminal behind it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use archductor_core::paths::AppPaths;
use archductor_rune::daemon::sidecar;
use archductor_rune::os::{Log, trace, updater};

fn main() -> std::process::ExitCode {
    // First, before anything can open a window: the updater starts this
    // executable again to install an update, and to ask a downloaded copy
    // which version it is.
    updater::helper::run_if_asked();
    // Core starts a missing daemon by re-running this executable with a
    // flag. That must become the daemon, never a second window.
    if sidecar::requested(std::env::args()) {
        // No window here and no state: the log is the only place a daemon
        // that would not start can say why.
        trace::install(Log::for_paths(&AppPaths::from_env()));
        return sidecar::run();
    }
    archductor_rune::app::run()
}
