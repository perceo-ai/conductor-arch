//! Starting this computer's daemon when none is running.
//!
//! Core's client does the starting. When nothing listens on the local
//! endpoint and no service manager owns it, it runs the first of: the
//! binary the environment names, *the running executable* with
//! [`SERVE_FLAG`], an `archcar` beside it, `archcar` on `PATH`. The second
//! candidate is how the CLI serves as its own daemon, and for this app it
//! would open a second window that does the same again.
//!
//! So the app answers the flag: it finds the real `archcar` (bundled beside
//! the app, or on the person's login-shell `PATH`) and becomes it, handing
//! over that `PATH` so agents the daemon starts can find their tools. The
//! daemon is never stopped by the app; it outlives the window by design.

use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};

use archductor_core::service;

/// The argument core's client passes to make an executable serve.
pub const SERVE_FLAG: &str = "--archcar-serve";

/// Whether this process was started to be the daemon, not the app. Only
/// the first argument counts, as in the CLI.
#[must_use]
pub fn requested<S: AsRef<str>>(args: impl IntoIterator<Item = S>) -> bool {
    args.into_iter()
        .nth(1)
        .is_some_and(|arg| arg.as_ref() == SERVE_FLAG)
}

/// Become the daemon. Returns only when that failed.
#[must_use]
pub fn run() -> ExitCode {
    let path = service::service_path_env();
    let Some(binary) = locate(&path) else {
        tracing::error!("no archcar binary beside the app or on the login-shell PATH");
        return ExitCode::FAILURE;
    };
    let mut command = Command::new(&binary);
    command
        .env("PATH", &path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let error = hand_over(&mut command);
    tracing::error!(binary = %binary.display(), %error, "could not start archcar");
    ExitCode::FAILURE
}

/// The copy packaged with the app first, then one beside the executable,
/// then the login-shell `PATH`.
fn locate(login_path: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| packaged(&exe))
        .or_else(|| service::resolve_archcar_binary(None).ok())
        .or_else(|| on_path(login_path))
}

/// Where packaging puts the daemon and the CLI, from the folder the
/// executable is in: `Contents/Resources/bin` in a macOS app, and
/// `share/archductor-desktop/bin` beside `bin` in an `AppImage` or a
/// Debian package. On Windows they sit beside the executable, which core
/// finds on its own. `scripts/rune-package.sh` is the other end of this.
const PACKAGED: &[&str] = &["../Resources/bin", "../share/archductor-desktop/bin"];

fn packaged(exe: &std::path::Path) -> Option<PathBuf> {
    let folder = exe.parent()?;
    PACKAGED
        .iter()
        .map(|relative| folder.join(relative).join(BINARY))
        .find(|candidate| candidate.is_file())
}

fn on_path(path: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|directory| directory.join(BINARY))
        .find(|candidate| candidate.is_file())
}

const BINARY: &str = if cfg!(windows) {
    "archcar.exe"
} else {
    "archcar"
};

/// Replace this process with the daemon, so there is no idle parent.
#[cfg(unix)]
fn hand_over(command: &mut Command) -> std::io::Error {
    std::os::unix::process::CommandExt::exec(command)
}

/// No `exec` here: start the daemon and leave. It keeps running.
#[cfg(not(unix))]
fn hand_over(command: &mut Command) -> std::io::Error {
    match command.spawn() {
        Ok(_) => std::process::exit(0),
        Err(error) => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_leading_serve_flag_asks_for_the_daemon() {
        assert!(requested(["archductor-rune", SERVE_FLAG]));
        assert!(!requested(["archductor-rune"]));
        assert!(!requested(["archductor-rune", "--snap", SERVE_FLAG]));
        assert!(!requested([SERVE_FLAG]));
    }

    #[test]
    fn the_packaged_daemon_is_found_from_the_executable() {
        let scratch = crate::testing::scratch::Scratch::new("sidecar-packaged");
        for (exe, daemon) in [
            ("App.app/Contents/MacOS", "App.app/Contents/Resources/bin"),
            ("usr/bin", "usr/share/archductor-desktop/bin"),
        ] {
            let exe = scratch.root().join(exe);
            let daemon = scratch.root().join(daemon);
            std::fs::create_dir_all(&exe).unwrap();
            std::fs::create_dir_all(&daemon).unwrap();
            let exe = exe.join("archductor-desktop");
            assert_eq!(packaged(&exe), None);
            std::fs::write(daemon.join(BINARY), "").unwrap();
            let found = packaged(&exe).expect("the packaged daemon");
            assert_eq!(
                found.canonicalize().unwrap(),
                daemon.join(BINARY).canonicalize().unwrap()
            );
        }
    }

    #[test]
    fn the_login_path_is_searched_in_order() {
        let scratch = crate::testing::scratch::Scratch::new("sidecar");
        let (first, second) = (scratch.root().join("a"), scratch.root().join("b"));
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let path = std::env::join_paths([&first, &second]).unwrap();
        let path = path.to_string_lossy().into_owned();
        assert_eq!(on_path(&path), None);
        std::fs::write(second.join(BINARY), "").unwrap();
        assert_eq!(on_path(&path), Some(second.join(BINARY)));
        std::fs::write(first.join(BINARY), "").unwrap();
        assert_eq!(on_path(&path), Some(first.join(BINARY)));
    }
}
