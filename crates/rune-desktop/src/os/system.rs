//! The real computer: finding programs on the person's search path, running
//! them, and stopping the ones that hang. [`super::host::Host::System`] is the
//! only caller.

use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::host::{DOWNLOADER, Invocation, RunError};
use super::platform::Platform;

/// How long the login shell gets to print its `PATH`.
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a program whose output we read may run.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a download may take, in seconds, as `curl` is told.
const DOWNLOAD_SECONDS: &str = "20";
/// Tells the files of downloads under way apart.
static DOWNLOADS: AtomicU64 = AtomicU64::new(0);
/// How often a running program is checked on.
const POLL: Duration = Duration::from_millis(20);

/// Directories that hold developer tools but are often missing from the
/// `PATH` a desktop app starts with.
const USUAL_TOOL_DIRECTORIES: [&str; 5] = [
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/opt/homebrew/bin",
    "/home/linuxbrew/.linuxbrew/bin",
];
/// The same, under the person's home directory.
const USUAL_HOME_TOOL_DIRECTORIES: [&str; 2] = [".local/bin", "bin"];

/// State of the real host: the search path, worked out once.
#[derive(Default)]
pub struct SystemHost {
    search_path: OnceLock<OsString>,
}

impl SystemHost {
    /// The `PATH` to look programs up in and to give them.
    ///
    /// An app started from the dock or a desktop entry gets a short `PATH`
    /// that often lacks `git`, `gh` and editor launchers. On macOS and Linux
    /// the person's login shell is asked for the real one, once; the usual
    /// tool directories are added after it either way.
    fn search_path(&self) -> &OsString {
        self.search_path.get_or_init(|| {
            let platform = Platform::CURRENT;
            let inherited = std::env::var_os("PATH").unwrap_or_default();
            if platform == Platform::Windows {
                return inherited;
            }
            let base = login_shell_path().unwrap_or(inherited);
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let extra = USUAL_TOOL_DIRECTORIES.iter().map(PathBuf::from).chain(
                USUAL_HOME_TOOL_DIRECTORIES
                    .iter()
                    .filter_map(|directory| home.as_ref().map(|home| home.join(directory))),
            );
            let directories = std::env::split_paths(&base).chain(extra);
            std::env::join_paths(directories).unwrap_or(base)
        })
    }

    /// The full path of `program`, when it is on the search path.
    pub(super) fn find(&self, program: &str) -> Option<PathBuf> {
        let extensions: &[&str] = if Platform::CURRENT == Platform::Windows {
            &["exe", "cmd", "bat"]
        } else {
            &[]
        };
        std::env::split_paths(self.search_path()).find_map(|directory| {
            let plain = directory.join(program);
            std::iter::once(plain.clone())
                .chain(
                    extensions
                        .iter()
                        .map(|extension| plain.with_extension(extension)),
                )
                .find(|candidate| candidate.is_file())
        })
    }

    fn command(&self, invocation: &Invocation) -> Result<Command, RunError> {
        let program = self
            .find(&invocation.program)
            .ok_or_else(|| RunError::not_found(invocation))?;
        let mut command = Command::new(program);
        command
            .args(&invocation.arguments)
            .env("PATH", self.search_path())
            .stdin(Stdio::null());
        if let Some(directory) = &invocation.directory {
            command.current_dir(directory);
        }
        Ok(command)
    }

    pub(super) fn run(&self, invocation: &Invocation) -> Result<String, RunError> {
        let mut command = self.command(invocation)?;
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let program = invocation.program.clone();
        let output = run_with_timeout(command, COMMAND_TIMEOUT).map_err(|stop| match stop {
            Stop::NotStarted(reason) => RunError::NotStarted {
                program: program.clone(),
                reason,
            },
            Stop::TimedOut => RunError::TimedOut {
                program: program.clone(),
            },
        })?;
        if output.succeeded {
            Ok(output.stdout)
        } else {
            Err(RunError::Failed {
                program,
                detail: output.stderr.trim().to_owned(),
            })
        }
    }

    /// Fetch what is at `url` over `https`, giving up on anything larger
    /// than `limit` bytes. It is written to a file of its own and read
    /// back, because what a program prints is kept as text.
    pub(super) fn download(&self, url: &str, limit: u64) -> Result<Vec<u8>, RunError> {
        let file = std::env::temp_dir().join(format!(
            "archductor-download-{}-{}",
            std::process::id(),
            DOWNLOADS.fetch_add(1, Ordering::Relaxed)
        ));
        let target = file.to_string_lossy().into_owned();
        let limit = limit.to_string();
        let fetched = self
            .run(&Invocation::new(
                DOWNLOADER,
                &[
                    "--fail",
                    "--silent",
                    "--show-error",
                    "--location",
                    "--proto",
                    "=https",
                    "--proto-redir",
                    "=https",
                    "--max-time",
                    DOWNLOAD_SECONDS,
                    "--max-filesize",
                    &limit,
                    "--output",
                    &target,
                    "--",
                    url,
                ],
            ))
            .and_then(|_| {
                std::fs::read(&file).map_err(|error| RunError::Failed {
                    program: DOWNLOADER.to_owned(),
                    detail: error.to_string(),
                })
            });
        let _ = std::fs::remove_file(&file);
        fetched
    }

    pub(super) fn launch(&self, invocation: &Invocation) -> Result<(), RunError> {
        let mut command = self.command(invocation)?;
        command.stdout(Stdio::null()).stderr(Stdio::null());
        // The child is not waited for: it outlives this call, and the app.
        command
            .spawn()
            .map(drop)
            .map_err(|error| RunError::NotStarted {
                program: invocation.program.clone(),
                reason: error.to_string(),
            })
    }
}

/// What a finished program left behind.
struct Finished {
    succeeded: bool,
    stdout: String,
    stderr: String,
}

enum Stop {
    NotStarted(String),
    TimedOut,
}

/// Run `command` (stdout and stderr piped) and collect its output, killing
/// it if it runs past `limit`. The pipes are drained on their own threads so
/// a program that prints a lot cannot block on a full pipe.
fn run_with_timeout(mut command: Command, limit: Duration) -> Result<Finished, Stop> {
    let mut child = command
        .spawn()
        .map_err(|error| Stop::NotStarted(error.to_string()))?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                // Output that is not UTF-8 is not something we can parse;
                // an empty string says so.
                let _ = pipe.read_to_string(&mut text);
            }
            text
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(POLL),
            Ok(None) => {
                // Best effort: a child that will not die is abandoned.
                let _ = child.kill();
                let _ = child.wait();
                return Err(Stop::TimedOut);
            }
            Err(error) => return Err(Stop::NotStarted(error.to_string())),
        }
    };
    Ok(Finished {
        succeeded: status.success(),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

/// The `PATH` the person's login shell sets up, or `None` when the shell
/// does not answer in time.
fn login_shell_path() -> Option<OsString> {
    let shell = std::env::var_os("SHELL")
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| OsString::from("/bin/sh"));
    let mut command = Command::new(shell);
    command
        .args(["-lc", r#"printf %s "$PATH""#])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let output = run_with_timeout(command, LOGIN_SHELL_TIMEOUT).ok()?;
    let path = output.stdout.trim();
    (output.succeeded && !path.is_empty()).then(|| OsString::from(path))
}

#[cfg(all(test, unix))]
mod tests {
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use super::{Stop, run_with_timeout};

    #[test]
    fn a_program_that_hangs_is_stopped() {
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 30"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let stopped = run_with_timeout(command, Duration::from_millis(100));
        assert!(matches!(stopped, Err(Stop::TimedOut)));
    }
}
