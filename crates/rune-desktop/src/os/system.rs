//! The real computer: finding programs on the person's search path, running
//! them, and stopping the ones that hang. [`super::host::Host::System`] is the
//! only caller.

use std::collections::hash_map::RandomState;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use super::host::{DOWNLOADER, Invocation, RunError};
use super::platform::Platform;

/// How long the login shell gets to print its `PATH`.
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a program whose output we read may run.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a download may take, in seconds, as `curl` is told.
const DOWNLOAD_SECONDS: &str = "20";
/// How many names a download tries before it gives up on finding a file.
const RESERVE_ATTEMPTS: usize = 8;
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
        let (file, _reserved) =
            reserve_download_file(&std::env::temp_dir()).map_err(|error| RunError::Failed {
                program: DOWNLOADER.to_owned(),
                detail: error.to_string(),
            })?;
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

/// A new, empty file in `directory` for a download to be written to, under
/// a name nothing else on the computer can guess, so it cannot be set up in
/// advance. A name that is taken is passed over for another.
fn reserve_download_file(directory: &Path) -> io::Result<(PathBuf, File)> {
    let mut taken = None;
    for _ in 0..RESERVE_ATTEMPTS {
        let path = directory.join(format!(
            "archductor-download-{:016x}{:016x}",
            unguessable(),
            unguessable()
        ));
        match claim(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => taken = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(taken.unwrap_or_else(|| io::Error::other("no name for the download was free")))
}

/// Create the file at `path`, failing when anything, a link included, is
/// already there: a link is never followed to write over what it points at.
fn claim(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// A number seeded from the operating system's randomness, so not one that
/// can be worked out from the process id or the downloads made so far.
fn unguessable() -> u64 {
    RandomState::new().build_hasher().finish()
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

    use super::{Stop, claim, reserve_download_file, run_with_timeout};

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

    #[test]
    fn a_download_file_is_never_written_through_a_link() {
        let directory = scratch("link").unwrap();
        let victim = directory.join("victim");
        std::fs::write(&victim, b"keep me").unwrap();
        let planted = directory.join("archductor-download-planted");
        std::os::unix::fs::symlink(&victim, &planted).unwrap();

        let claimed = claim(&planted);

        assert!(claimed.is_err(), "the link was opened: {claimed:?}");
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep me");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    #[expect(
        clippy::print_stdout,
        reason = "the names are shown, old beside new, with --nocapture"
    )]
    fn a_download_file_has_a_name_that_cannot_be_guessed() {
        let directory = scratch("names").unwrap();
        // What the name was worked out from before: the process id and a
        // count of downloads from zero, both readable from outside.
        let old =
            std::env::temp_dir().join(format!("archductor-download-{}-{}", std::process::id(), 0));
        let (first, _first) = reserve_download_file(&directory).unwrap();
        let (second, _second) = reserve_download_file(&directory).unwrap();
        println!("old, guessable: {}", old.display());
        println!("reserved:       {}", first.display());
        println!("reserved:       {}", second.display());

        assert_ne!(first, second);
        for path in [&first, &second] {
            assert!(path.is_file(), "{} was not created", path.display());
            let name = path.file_name().unwrap().to_str().unwrap();
            let suffix = name.strip_prefix("archductor-download-").unwrap();
            assert_eq!(suffix.len(), 32, "{name}");
            assert!(suffix.chars().all(|c| c.is_ascii_hexdigit()), "{name}");
            // By name: `old` sits in another directory, so the whole paths
            // would differ even if the name were still the guessable one.
            assert_ne!(Some(name), old.file_name().and_then(|n| n.to_str()));
        }
        let _ = std::fs::remove_dir_all(&directory);
    }

    /// An empty directory of the test's own.
    fn scratch(label: &str) -> std::io::Result<std::path::PathBuf> {
        let directory = std::env::temp_dir().join(format!(
            "archductor-system-test-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory)?;
        Ok(directory)
    }
}
