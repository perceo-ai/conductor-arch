//! `archductor-rune`: the Archductor desktop app.

use archductor_rune::daemon::sidecar;

fn main() -> std::process::ExitCode {
    // Core starts a missing daemon by re-running this executable with a
    // flag. That must become the daemon, never a second window.
    if sidecar::requested(std::env::args()) {
        return sidecar::run();
    }
    archductor_rune::app::run()
}
