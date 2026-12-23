//! What the app's executable does when it is not started to be the app.
//!
//! The updater installs an update by starting this same executable again
//! with its own flags: once as the helper that swaps the old version for
//! the new and starts it, and once, before that, with `--version`, to check
//! that a downloaded copy is the version the feed promised. `main` calls
//! [`run_if_asked`] before anything else, so neither ever opens a window.

use std::io::Write;

use rune_update::apply::{ApplyHostConfig, run_if_asked_with};

use super::identity;

/// The flag a downloaded copy is run with to ask what it is.
const VERSION_FLAG: &str = "--version";

/// Answer the updater if this process was started by it. Returns only when
/// the process is an ordinary launch of the app.
pub fn run_if_asked() {
    if std::env::args().nth(1).as_deref() == Some(VERSION_FLAG) {
        // Nothing else is written, before or after: the helper compares
        // the whole of standard output.
        let _ = writeln!(std::io::stdout(), "{}", identity::version_banner());
        std::process::exit(0);
    }
    run_if_asked_with(host());
    // An ordinary launch. Tell a waiting helper that `main` was reached;
    // the first frame is reported by the window when it is drawn.
    rune::handoff::Handoff::new().init();
}

/// How the helper behaves on this system. `|| None`: the helper keeps its
/// record in the updater's own folder, which it finds itself.
#[cfg(target_os = "macos")]
fn host() -> ApplyHostConfig<fn() -> Option<std::path::PathBuf>> {
    use rune_update::macos::SupervisorOptions;

    ApplyHostConfig::new((|| None) as fn() -> _).with_macos(|| SupervisorOptions {
        excluded_sibling_binaries: identity::KEEP_RUNNING.map(str::to_owned).to_vec(),
        main_timeout: identity::FIRST_FRAME_TIMEOUT,
        first_frame_timeout: identity::FIRST_FRAME_TIMEOUT,
        ..SupervisorOptions::default()
    })
}

/// Linux has no setting for how long a new version gets to draw: the
/// updater's five seconds are fixed at the pinned Rune revision. The names
/// to keep running reach it through the configuration.
#[cfg(target_os = "linux")]
fn host() -> ApplyHostConfig<fn() -> Option<std::path::PathBuf>> {
    let host = ApplyHostConfig::new((|| None) as fn() -> _);
    match super::platform::config() {
        Some(config) => host.with_linux(move || super::platform::linux_config(&config)),
        None => host,
    }
}

#[cfg(windows)]
fn host() -> ApplyHostConfig<fn() -> Option<std::path::PathBuf>> {
    use rune_update::windows::supervisor::SupervisorConfig;

    ApplyHostConfig::new((|| None) as fn() -> _).with_windows(|| SupervisorConfig {
        ready_timeout: Some(identity::FIRST_FRAME_TIMEOUT),
        product: Some(product()),
        ..SupervisorConfig::default()
    })
}

/// What the Windows installer, the Start menu and "Apps & features" are
/// told about the app. The installer is this same executable with the
/// files appended (`rune bundle --format win-setup`), so it reads this.
#[cfg(windows)]
fn product() -> rune_update::win_install::ProductSpec {
    use rune_update::win_install::ProductSpec;

    let mut product = ProductSpec::new(
        identity::app_name(),
        identity::BUNDLE_ID,
        identity::WINDOWS_EXECUTABLE,
        identity::current_version(),
    );
    identity::APP_SLUG.clone_into(&mut product.app);
    identity::ARTIFACT.clone_into(&mut product.artifact);
    identity::CHANNEL.clone_into(&mut product.feed_channel);
    identity::CHANNEL.clone_into(&mut product.build_channel);
    identity::PUBLISHER.clone_into(&mut product.publisher);
    identity::releases_page().clone_into(&mut product.homepage);
    // The background service and the command line tool sit in the same
    // folder and may be running when an installer or an update arrives.
    product.allowed_existing_exes = identity::KEEP_RUNNING.map(str::to_owned).to_vec();
    product
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn host() -> ApplyHostConfig<fn() -> Option<std::path::PathBuf>> {
    ApplyHostConfig::new((|| None) as fn() -> _)
}
