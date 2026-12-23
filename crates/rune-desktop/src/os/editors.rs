//! The editors the app can open a folder or file in: one table.
//!
//! Electron kept the names in the renderer and the commands in the main
//! process, and the two had to agree. Here an [`Editor`] is one enum and
//! everything about it is a field of its [`EditorSpec`]. To add an editor,
//! add a variant, a row, and its name in `strings::os::editor`.

use std::path::{Path, PathBuf};

use super::host::{Host, Invocation, RunError};
use super::platform::Platform;

/// An editor Archductor knows how to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Editor {
    Cursor,
    VsCode,
}

/// How to start one editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorSpec {
    /// The command-line launcher the editor installs.
    pub command: &'static str,
    /// The app bundle's name on macOS, where the editor is often installed
    /// without its launcher.
    pub mac_bundle: &'static str,
}

impl Editor {
    /// Every editor, in the order menus list them.
    pub const ALL: [Self; 2] = [Self::Cursor, Self::VsCode];

    #[must_use]
    pub const fn spec(self) -> EditorSpec {
        match self {
            Self::Cursor => EditorSpec {
                command: "cursor",
                mac_bundle: "Cursor.app",
            },
            Self::VsCode => EditorSpec {
                command: "code",
                mac_bundle: "Visual Studio Code.app",
            },
        }
    }

    /// Start the editor on `path`.
    ///
    /// The launcher command is tried first. On macOS an editor installed
    /// without its launcher is started through its app bundle instead, which
    /// Electron could not do: there the menu item failed with
    /// "spawn code ENOENT".
    ///
    /// # Errors
    /// [`RunError::NotFound`] when the editor is not installed, or
    /// [`RunError::NotStarted`] when it would not start.
    pub fn open(self, host: &Host, platform: Platform, path: &Path) -> Result<(), RunError> {
        let spec = self.spec();
        let target = path.to_string_lossy();
        let launcher = Invocation::new(spec.command, &[&target]);
        match host.launch(&launcher) {
            Err(RunError::NotFound { .. }) if platform == Platform::MacOs => {
                let bundle = mac_bundle(host, spec.mac_bundle).ok_or(RunError::NotFound {
                    program: spec.command.to_owned(),
                })?;
                let bundle = bundle.to_string_lossy();
                host.launch(&Invocation::new("open", &["-a", &bundle, &target]))
            }
            outcome => outcome,
        }
    }
}

/// Where a macOS app bundle of this name is installed, if it is.
fn mac_bundle(host: &Host, name: &str) -> Option<PathBuf> {
    let system = PathBuf::from("/Applications").join(name);
    let personal =
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications").join(name));
    std::iter::once(system)
        .chain(personal)
        .find(|bundle| host.exists(bundle))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Editor;
    use crate::os::host::{Host, HostCall, Invocation, RunError};
    use crate::os::platform::Platform;

    #[test]
    fn every_editor_has_a_launcher_and_a_bundle() {
        for editor in Editor::ALL {
            let spec = editor.spec();
            assert!(!spec.command.is_empty() && !spec.command.contains(' '));
            let extension = Path::new(spec.mac_bundle).extension();
            assert_eq!(
                extension.and_then(|e| e.to_str()),
                Some("app"),
                "{editor:?}"
            );
        }
    }

    #[test]
    fn the_launcher_gets_the_path() {
        let host = Host::scripted();
        host.install("code");
        let path = Path::new("/work/tokyo");
        assert_eq!(Editor::VsCode.open(&host, Platform::Linux, path), Ok(()));
        let Some(HostCall::Launch(invocation)) = host.calls().pop() else {
            panic!("nothing was launched");
        };
        assert_eq!(invocation.program, "code");
        assert_eq!(invocation.arguments, ["/work/tokyo"]);
    }

    #[test]
    fn macos_falls_back_to_the_app_bundle() {
        let host = Host::scripted();
        host.install("open");
        host.create(Path::new("/Applications/Cursor.app"));
        let path = Path::new("/work/tokyo");
        assert_eq!(Editor::Cursor.open(&host, Platform::MacOs, path), Ok(()));
        assert_eq!(
            host.calls().pop(),
            Some(HostCall::Launch(Invocation::new(
                "open",
                &["-a", "/Applications/Cursor.app", "/work/tokyo"]
            )))
        );
    }

    #[test]
    fn an_editor_that_is_not_installed_is_reported_by_its_launcher() {
        let missing = Err(RunError::NotFound {
            program: "cursor".to_owned(),
        });
        let path = Path::new("/work/tokyo");
        for platform in [Platform::MacOs, Platform::Windows, Platform::Linux] {
            assert_eq!(
                Editor::Cursor.open(&Host::scripted(), platform, path),
                missing
            );
        }
    }
}
