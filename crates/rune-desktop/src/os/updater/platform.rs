//! The updater's backend for the system this build runs on: how the app
//! was installed, and so how an update reaches it.
//!
//! | Install | Update |
//! | --- | --- |
//! | macOS `.app` | Downloads the zip, checks it, swaps the bundle, relaunches. |
//! | Linux `AppImage` | Downloads the `AppImage`, checks it, replaces the file, relaunches. |
//! | Linux `.deb` | The package manager owns the files: the person is sent to the download. |
//! | Windows folder | Downloads the zip, checks it, swaps the folder, relaunches. |
//!
//! Anything else (a build run from `target/`, a Snap, a Nix store path)
//! gets no backend, and the app says it does not update itself.

use std::path::PathBuf;
use std::sync::Arc;

use rune_update::Ed25519Verifier;
use rune_update::config::UpdaterConfig;
use rune_update::engine::UpdateEngine;
use rune_update::feed::{Feed, StaticJsonFeed};
use rune_update::hooks::UpdateHooks;
use rune_update::platform::Platform;
use rune_update::store::{FileUpdateStore, UpdateStore};
use rune_update::transport::UreqTransport;
use rune_update::trust::{MacTeamPolicy, SignatureMode, TrustPolicy};

use super::identity;
use super::verdict::{Evidence, WatchedFeed, WatchedPlatform, WatchedVerifier};

/// The file the updater keeps what it has seen in, inside its folder.
const STORE_FILE: &str = "updater-store.json";

/// Everything the updater is told about this app.
///
/// `None` when the build carries no usable key, which only a test build
/// with a malformed one can.
#[must_use]
pub fn config() -> Option<UpdaterConfig> {
    let key = identity::feed_key()?;
    let trust = TrustPolicy {
        ed25519_public_keys: vec![key],
        // An unsigned feed is refused, not waved through.
        signature_mode: SignatureMode::Required,
        // The release workflow numbers every feed; a lower number than one
        // already seen is an old feed being replayed.
        enforce_monotonic_sequence: true,
        mac_team: MacTeamPolicy::TeamId(identity::MAC_TEAM_ID.to_owned()),
        ..TrustPolicy::default()
    };
    let mut config =
        UpdaterConfig::new(identity::app_name(), identity::current_version()).with_trust(trust);
    identity::APP_SLUG.clone_into(&mut config.app_slug);
    identity::BUNDLE_ID.clone_into(&mut config.bundle_id);
    identity::CHANNEL.clone_into(&mut config.feed_channel);
    config.initial_delay = identity::FIRST_CHECK;
    config.check_interval = identity::CHECK_EVERY;
    config.excluded_sibling_binaries = identity::KEEP_RUNNING.map(str::to_owned).to_vec();
    // The person decides when to restart; see `domain::updates`.
    config.auto_install_on_ready = false;
    config.install_on_quit = false;
    config.updates_dir = updates_dir(&config);
    Some(config)
}

/// Where the updater keeps downloads and its own record. Each system's
/// default, named here so the store can be opened before the backend is.
// The same signature on every system; only this one cannot fail.
#[cfg(target_os = "macos")]
#[allow(clippy::unnecessary_wraps)]
fn updates_dir(config: &UpdaterConfig) -> Option<PathBuf> {
    Some(rune_update::macos::receipt::default_updates_dir(
        &config.bundle_id,
    ))
}

#[cfg(target_os = "linux")]
fn updates_dir(config: &UpdaterConfig) -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".cache"))
        })?;
    Some(cache.join(&config.app_slug).join("updates"))
}

#[cfg(windows)]
fn updates_dir(_: &UpdaterConfig) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    Some(rune_update::windows::default_updates_dir(
        exe.parent()?,
        None,
    ))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn updates_dir(_: &UpdaterConfig) -> Option<PathBuf> {
    None
}

/// The engine every backend shares: the signed feed, the downloads, the
/// record of what has been seen, with the app's watchers in front of the
/// feed and the signature check.
fn engine(config: &UpdaterConfig, evidence: &Arc<Evidence>) -> Option<Arc<UpdateEngine>> {
    let store: Arc<dyn UpdateStore> = Arc::new(FileUpdateStore::new(
        config.updates_dir.as_ref()?.join(STORE_FILE),
    ));
    let published: Arc<dyn Feed> = Arc::new(
        StaticJsonFeed::new(identity::feed_url()).with_expected_identity(
            identity::APP_SLUG,
            identity::ARTIFACT,
            identity::CHANNEL,
        ),
    );
    let feed = WatchedFeed {
        inner: published,
        store: Arc::clone(&store),
        evidence: Arc::clone(evidence),
        channel: config.feed_channel.clone(),
    };
    let engine = UpdateEngine::new(
        config.clone(),
        Arc::new(feed),
        Arc::new(UreqTransport::new()),
        store,
    )
    .with_signature_verifier(Arc::new(WatchedVerifier {
        inner: Ed25519Verifier,
        evidence: Arc::clone(evidence),
    }));
    Some(Arc::new(engine))
}

/// Build the backend. Runs on the updater's thread. `None` means this copy
/// of the app cannot be updated in place or pointed at a download.
#[must_use]
pub fn make(
    config: &UpdaterConfig,
    evidence: &Arc<Evidence>,
    hooks: Arc<dyn UpdateHooks>,
) -> Option<Arc<dyn Platform>> {
    let exe = std::env::current_exe().ok()?;
    let engine = engine(config, evidence)?;
    let platform = backend(&exe, config, engine, hooks)?;
    evidence.attach(Arc::clone(&platform));
    Some(Arc::new(WatchedPlatform {
        inner: platform,
        evidence: Arc::clone(evidence),
    }))
}

#[cfg(target_os = "macos")]
fn backend(
    exe: &std::path::Path,
    config: &UpdaterConfig,
    engine: Arc<UpdateEngine>,
    hooks: Arc<dyn UpdateHooks>,
) -> Option<Arc<dyn Platform>> {
    use rune_update::macos::{MacPlatform, MacUpdateConfig};

    // The defaults: with a developer team named, the downloaded bundle must
    // pass `codesign` for that team and the system's own assessment.
    let platform = MacPlatform::with_engine(
        exe,
        config.clone(),
        MacUpdateConfig::default(),
        engine,
        hooks,
    )?;
    Some(Arc::new(platform))
}

#[cfg(target_os = "linux")]
fn backend(
    exe: &std::path::Path,
    config: &UpdaterConfig,
    engine: Arc<UpdateEngine>,
    hooks: Arc<dyn UpdateHooks>,
) -> Option<Arc<dyn Platform>> {
    let platform =
        rune_update::linux::Linux::with_engine(exe, linux_config(config), engine, hooks)?;
    Some(Arc::new(platform))
}

/// How the app is laid out on Linux, shared by the backend and the helper.
#[cfg(target_os = "linux")]
#[must_use]
pub fn linux_config(config: &UpdaterConfig) -> rune_update::linux::LinuxUpdateConfig {
    // The defaults follow the slug: the package, the binary inside an
    // AppImage and the `--version` banner are all `archductor-desktop`.
    rune_update::linux::LinuxUpdateConfig::from_updater(config)
}

#[cfg(windows)]
fn backend(
    exe: &std::path::Path,
    _: &UpdaterConfig,
    engine: Arc<UpdateEngine>,
    hooks: Arc<dyn UpdateHooks>,
) -> Option<Arc<dyn Platform>> {
    use rune_update::windows::{WindowsOptions, WindowsPlatform};

    let platform =
        WindowsPlatform::with_engine(exe, engine, Some(hooks), WindowsOptions::default())?;
    Some(platform)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn backend(
    _: &std::path::Path,
    _: &UpdaterConfig,
    _: Arc<UpdateEngine>,
    _: Arc<dyn UpdateHooks>,
) -> Option<Arc<dyn Platform>> {
    None
}

#[cfg(test)]
mod tests {
    use rune_update::trust::{MacTeamPolicy, SignatureMode};

    use super::{config, identity};

    #[test]
    fn the_updater_is_told_who_the_app_is_and_whom_to_trust() {
        let config = config().unwrap();
        assert_eq!(config.app_slug, "archductor-desktop");
        assert_eq!(config.bundle_id, "ai.perceo.archductor");
        assert_eq!(config.feed_channel, "stable");
        assert_eq!(config.trust.ed25519_public_keys.len(), 1);
        assert_eq!(config.trust.signature_mode, SignatureMode::Required);
        assert!(config.trust.enforce_monotonic_sequence);
        assert_eq!(
            config.trust.mac_team,
            MacTeamPolicy::TeamId(identity::MAC_TEAM_ID.to_owned())
        );
        config.validate().unwrap();
    }

    #[test]
    fn the_first_look_and_the_interval_are_the_named_ones() {
        let config = config().unwrap();
        assert_eq!(config.initial_delay, identity::FIRST_CHECK);
        assert_eq!(config.check_interval, identity::CHECK_EVERY);
    }

    #[test]
    fn the_update_helper_is_told_to_leave_the_service_and_the_tool_alone() {
        let config = config().unwrap();
        assert_eq!(
            config.excluded_sibling_binaries,
            identity::KEEP_RUNNING.map(str::to_owned).to_vec()
        );
    }

    #[test]
    fn nothing_installs_without_the_person() {
        let config = config().unwrap();
        assert!(!config.auto_install_on_ready);
        assert!(!config.install_on_quit);
    }
}
