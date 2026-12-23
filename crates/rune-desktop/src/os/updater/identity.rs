//! Who this app is to the updater, where it looks for releases and whose
//! signature it accepts. Every such fact is written here once.
//!
//! Electron repeated the repository's coordinates in three files and wrote
//! its timings as bare numbers in the middle of `main.ts`.

use std::time::Duration;

use archductor_core::update_check;

use crate::os::flavor::Flavor;

/// The name the feed, the installed files and the Linux package use. Not
/// `archductor`: that is the command line tool, and both land in `/usr/bin`.
pub const APP_SLUG: &str = "archductor-desktop";

/// The bundle identifier on macOS and the application id on Windows and
/// Linux. The released app's is the Electron app's, so an install is
/// recognised as the same app; the dev build has its own.
pub const BUNDLE_ID: &str = Flavor::CURRENT.id;

/// The installed program's file name on Windows, where the installer and
/// the Start menu need it. Packaging gives it the same name everywhere.
pub const WINDOWS_EXECUTABLE: &str = "archductor-desktop.exe";

/// Who Windows says the app is from.
pub const PUBLISHER: &str = "Perceo";

/// What the feed calls this download, as opposed to the daemon's tarball.
pub const ARTIFACT: &str = "desktop";

/// The one release channel.
pub const CHANNEL: &str = "stable";

/// The feed's file name on a release.
pub const FEED_ASSET: &str = "archductor-desktop-update.json";

/// The Ed25519 key release feeds are signed with. The matching seed is the
/// `RUNE_UPDATE_SIGNING_KEY` repository secret and is never in this tree.
const RELEASE_KEY: [u8; 32] = [
    0x4f, 0xf2, 0x82, 0x3c, 0x8b, 0x68, 0xdb, 0x62, 0x38, 0xbf, 0xea, 0x74, 0x4f, 0x40, 0x77, 0x96,
    0x6d, 0x9a, 0x99, 0x7c, 0xd2, 0x56, 0xac, 0x75, 0x13, 0x72, 0x7b, 0x07, 0xb2, 0x07, 0xee, 0x4b,
];

/// The Apple developer team an update's app bundle must be signed by.
pub const MAC_TEAM_ID: &str = "UM8FW24DFH";

/// How long after launch the first look happens, so starting up does not
/// compete with a download.
pub const FIRST_CHECK: Duration = Duration::from_secs(10);

/// How often to look after that.
pub const CHECK_EVERY: Duration = update_check::REFRESH_INTERVAL;

/// How long a freshly installed version has to draw its first frame before
/// the old one is put back. The updater's own five seconds is too tight: the
/// spike measured 4.8 on a busy machine, and a first launch after an update
/// also pays for the system checking the new signature.
pub const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(45);

/// Programs shipped inside the app that must outlive an update: the
/// background service owns every running agent, and the command line tool
/// may be mid-command in a terminal. The update helper stops other copies
/// of the app; it must never stop these.
pub const KEEP_RUNNING: [&str; 2] = if cfg!(windows) {
    ["archcar.exe", "archductor.exe"]
} else {
    ["archcar", "archductor"]
};

/// A feed that stands in for the published one, compiled into a test build.
///
/// The end-to-end update test builds the app against a feed it serves
/// itself, signed with a key it made up. Both are fixed when the app is
/// compiled; nothing at run time can point a built app at another feed or
/// make it trust another key.
#[derive(Debug, Clone, Copy)]
struct TestFeed {
    url: &'static str,
    key: &'static str,
}

const TEST_FEED: Option<TestFeed> = match (
    option_env!("ARCHDUCTOR_UPDATE_TEST_FEED"),
    option_env!("ARCHDUCTOR_UPDATE_TEST_KEY"),
) {
    (Some(url), Some(key)) => Some(TestFeed { url, key }),
    _ => None,
};

/// Whether this build was compiled against a test feed.
#[must_use]
pub const fn is_test_build() -> bool {
    TEST_FEED.is_some()
}

/// Set in the environment of a test build to have it accept an update as
/// soon as it would have offered it, since the test cannot press a button.
/// Compiled out of every other build.
const TEST_ACCEPT: &str = "ARCHDUCTOR_UPDATE_TEST_ACCEPT";

/// Whether an update is accepted without asking. Never in a release.
#[must_use]
pub fn accepts_unasked() -> bool {
    is_test_build() && std::env::var_os(TEST_ACCEPT).is_some()
}

/// Whether this build looks for updates at all: releases do, and so does a
/// build made for the update test. Anything built from source does not, and
/// neither does the dev build, whatever it was built with: it is not in the
/// feed, and the released app must never be installed over it.
#[must_use]
pub fn updates_itself() -> bool {
    looks_for_updates(
        Flavor::CURRENT,
        update_check::is_release_build() || is_test_build(),
    )
}

/// `stamped` is whether the build was made by the release workflow or for
/// the update test. A flavor that does not update is not swayed by it.
const fn looks_for_updates(flavor: Flavor, stamped: bool) -> bool {
    flavor.updates && stamped
}

/// This build's version, the one the release workflow stamped.
#[must_use]
pub fn current_version() -> &'static str {
    update_check::current_version()
}

/// Where the signed list of releases is.
#[must_use]
pub fn feed_url() -> String {
    match TEST_FEED {
        Some(test) => test.url.to_owned(),
        None => format!(
            "https://github.com/{}/releases/latest/download/{FEED_ASSET}",
            update_check::RELEASES_REPO
        ),
    }
}

/// The key a feed must be signed with. `None` only for a test build whose
/// key is not 64 hex digits, which then refuses every update.
#[must_use]
pub fn feed_key() -> Option<[u8; 32]> {
    match TEST_FEED {
        Some(test) => parse_key(test.key),
        None => Some(RELEASE_KEY),
    }
}

/// The page a person downloads a release from by hand.
#[must_use]
pub const fn releases_page() -> &'static str {
    update_check::RELEASES_URL
}

/// What the app answers to `--version`. The update helper runs a downloaded
/// copy with that flag and installs it only if it says exactly this.
#[must_use]
pub fn version_banner() -> String {
    format!("{APP_SLUG} {} ({CHANNEL})", current_version())
}

/// The name people know the app by.
#[must_use]
pub const fn app_name() -> &'static str {
    Flavor::CURRENT.name
}

fn parse_key(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut key = [0_u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        let digits = hex.get(index * 2..index * 2 + 2)?;
        *byte = u8::from_str_radix(digits, 16).ok()?;
    }
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::{BUNDLE_ID, looks_for_updates};
    use super::{
        CHECK_EVERY, FEED_ASSET, FIRST_CHECK, FIRST_FRAME_TIMEOUT, KEEP_RUNNING, RELEASE_KEY,
        feed_url, parse_key, version_banner,
    };
    use crate::os::flavor::Flavor;

    /// The public half of the release key, as the release workflow and the
    /// brief name it.
    const RELEASE_KEY_HEX: &str =
        "4ff2823c8b68db6238bfea744f4077966d9a997cd256ac7513727b07b207ee4b";

    #[test]
    fn the_updater_knows_the_app_by_this_builds_identifier() {
        assert_eq!(BUNDLE_ID, Flavor::CURRENT.id);
    }

    #[test]
    fn a_build_that_must_not_update_never_looks() {
        for stamped in [false, true] {
            assert!(!looks_for_updates(Flavor::DEV, stamped));
            assert_eq!(looks_for_updates(Flavor::RELEASE, stamped), stamped);
        }
    }

    #[test]
    fn the_compiled_key_is_the_release_key() {
        assert_eq!(parse_key(RELEASE_KEY_HEX), Some(RELEASE_KEY));
    }

    #[test]
    fn a_key_that_is_not_64_hex_digits_is_no_key() {
        assert_eq!(parse_key("4ff2"), None);
        assert_eq!(parse_key(&"zz".repeat(32)), None);
        assert_eq!(parse_key(&"é".repeat(32)), None);
    }

    #[test]
    fn the_feed_is_the_latest_release_over_https() {
        let url = feed_url();
        assert!(url.starts_with("https://github.com/perceo-ai/conductor-arch/releases/latest/"));
        assert!(url.ends_with(FEED_ASSET));
    }

    #[test]
    fn the_first_look_waits_and_the_rest_are_hours_apart() {
        assert_eq!(FIRST_CHECK.as_secs(), 10);
        assert_eq!(CHECK_EVERY.as_secs(), 6 * 60 * 60);
    }

    #[test]
    fn a_new_version_gets_longer_than_the_updaters_five_seconds() {
        assert!(FIRST_FRAME_TIMEOUT.as_secs() > 5);
    }

    #[test]
    fn the_background_service_and_the_command_line_tool_are_kept_running() {
        assert!(KEEP_RUNNING.iter().any(|name| name.starts_with("archcar")));
        assert!(
            KEEP_RUNNING
                .iter()
                .any(|name| name.starts_with("archductor"))
        );
    }

    #[test]
    fn the_banner_names_the_package_the_version_and_the_channel() {
        let banner = version_banner();
        assert!(banner.starts_with("archductor-desktop "));
        assert!(banner.ends_with(" (stable)"));
    }
}
