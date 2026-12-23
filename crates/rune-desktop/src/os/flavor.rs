//! Which build this is: the released app, or the build the owner runs
//! beside the Electron app before the switch-over.
//!
//! The second one ("dev", the `dev-flavor` feature) must not be mistaken
//! for the first by the system or by itself: it has its own name and
//! identifier, and keeps what it writes in its own folder. It talks to the
//! same background service, which is the point of running both.

use std::path::PathBuf;

use archductor_core::paths::AppPaths;

use crate::strings;

/// What one build is called and where it keeps its own files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flavor {
    /// The name in the title bar, the menu bar and notifications.
    pub name: &'static str,
    /// What the system knows the app as: the bundle identifier on macOS,
    /// the application user model id on Windows, the desktop entry on
    /// Linux.
    pub id: &'static str,
    /// A folder of its own inside Archductor's state and log directories,
    /// or none to write straight into them.
    folder: Option<&'static str>,
    /// Whether this build looks for newer versions and installs them. The
    /// dev build never does: it is not in the release feed, and must not
    /// replace itself with the released app.
    pub updates: bool,
}

impl Flavor {
    /// The released app. Its identifier is the Electron app's, so
    /// notification settings carry over.
    pub const RELEASE: Self = Self {
        name: strings::APP_NAME,
        id: "ai.perceo.archductor",
        folder: None,
        updates: true,
    };

    /// The build that runs beside the released app.
    pub const DEV: Self = Self {
        name: "Archductor Rune Dev",
        id: "ai.perceo.archductor.rune-dev",
        folder: Some("rune-dev"),
        updates: false,
    };

    /// The build this is.
    pub const CURRENT: Self = if cfg!(feature = "dev-flavor") {
        Self::DEV
    } else {
        Self::RELEASE
    };

    /// Where this build keeps what the device remembers.
    #[must_use]
    pub fn state_dir(self, paths: &AppPaths) -> PathBuf {
        self.within(paths.state_dir.clone())
    }

    /// Where this build writes its log.
    #[must_use]
    pub fn logs_dir(self, paths: &AppPaths) -> PathBuf {
        self.within(paths.logs_dir.clone())
    }

    fn within(self, directory: PathBuf) -> PathBuf {
        match self.folder {
            Some(folder) => directory.join(folder),
            None => directory,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Flavor;
    use crate::testing::scratch::Scratch;

    #[test]
    fn the_released_app_writes_where_it_always_has() {
        let scratch = Scratch::new("flavor-release");
        let paths = scratch.paths();
        assert_eq!(Flavor::RELEASE.state_dir(&paths), paths.state_dir);
        assert_eq!(Flavor::RELEASE.logs_dir(&paths), paths.logs_dir);
    }

    #[test]
    fn the_dev_build_shares_nothing_but_the_service() {
        let scratch = Scratch::new("flavor-dev");
        let paths = scratch.paths();
        let (release, dev) = (Flavor::RELEASE, Flavor::DEV);
        assert_ne!(dev.name, release.name);
        assert_ne!(dev.id, release.id);
        assert!(release.updates);
        assert!(!dev.updates);

        let state = dev.state_dir(&paths);
        let logs = dev.logs_dir(&paths);
        assert_ne!(state, release.state_dir(&paths));
        assert_ne!(logs, release.logs_dir(&paths));
        // Inside Archductor's own directories, so an uninstall that removes
        // them removes these too, and beside nothing the service reads.
        assert!(state.starts_with(&paths.state_dir));
        assert!(logs.starts_with(&paths.logs_dir));
    }

    #[test]
    fn a_build_without_the_feature_is_the_released_app() {
        let expected = if cfg!(feature = "dev-flavor") {
            Flavor::DEV
        } else {
            Flavor::RELEASE
        };
        assert_eq!(Flavor::CURRENT, expected);
    }
}
