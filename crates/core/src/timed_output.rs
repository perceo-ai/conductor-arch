//! A command's output, for callers that cannot wait on it for ever.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::platform;

/// How often a wait looks at the clock and at `stop`.
const LOOK: Duration = Duration::from_millis(10);

/// How waiting for a command ended.
#[derive(Debug)]
pub(crate) enum Ended {
    Exited {
        status: ExitStatus,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
    /// Still running at the deadline, and killed.
    TimedOut,
    /// `stop` was set, and it was killed.
    Stopped,
}

/// Run `command` in `cwd` until it exits, `deadline` passes or `stop` is set.
/// It and what it started are killed in the last two cases.
pub(crate) fn output_until(
    command: &mut Command,
    cwd: &Path,
    deadline: Instant,
    stop: &AtomicBool,
) -> Result<Ended> {
    platform::configure_new_process_group(command);
    let mut child = command
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("run {:?} in {}", command.get_program(), cwd.display()))?;
    // Both are read while waiting: a full pipe would hold the command up.
    let stdout = read_aside(child.stdout.take());
    let stderr = read_aside(child.stderr.take());

    let over = || {
        if stop.load(Ordering::Relaxed) {
            Some(Ended::Stopped)
        } else if Instant::now() >= deadline {
            Some(Ended::TimedOut)
        } else {
            None
        }
    };
    let collect = |from: &Receiver<Vec<u8>>| loop {
        match from.recv_timeout(LOOK) {
            Ok(bytes) => return Ok(bytes),
            Err(RecvTimeoutError::Disconnected) => return Ok(Vec::new()),
            Err(RecvTimeoutError::Timeout) => {
                if let Some(ended) = over() {
                    return Err(ended);
                }
            }
        }
    };
    let (stdout, stderr) = match collect(&stdout).and_then(|out| Ok((out, collect(&stderr)?))) {
        Ok(read) => read,
        Err(ended) => {
            abandon(child);
            return Ok(ended);
        }
    };
    // It closed its output, so it is about to exit, but nothing says it must.
    loop {
        if let Some(status) = child.try_wait().context("wait for a command")? {
            return Ok(Ended::Exited {
                status,
                stdout,
                stderr,
            });
        }
        if let Some(ended) = over() {
            abandon(child);
            return Ok(ended);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn read_aside(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            // What came before a failed read is still worth having.
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = send.send(bytes);
    });
    receive
}

/// Kill the command without waiting to see it go: one stuck on a disk that
/// does not answer cannot be killed until the disk does.
fn abandon(mut child: Child) {
    std::thread::spawn(move || {
        let _ = platform::terminate_process_group(child.id(), true);
        let _ = child.kill();
        let _ = child.wait();
    });
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn run(script: &str, time: Duration, stop: &AtomicBool) -> (Ended, Duration) {
        let started = Instant::now();
        let ended = output_until(
            Command::new("/bin/sh").args(["-c", script]),
            Path::new("/"),
            started + time,
            stop,
        )
        .unwrap();
        (ended, started.elapsed())
    }

    #[test]
    fn output_larger_than_a_pipe_arrives_whole_with_how_it_ended() {
        let script = "head -c 3000000 /dev/zero; echo no >&2; exit 3";
        let (ended, _) = run(script, Duration::from_secs(30), &AtomicBool::new(false));
        let Ended::Exited {
            status,
            stdout,
            stderr,
        } = ended
        else {
            panic!("{ended:?}");
        };
        assert_eq!(status.code(), Some(3));
        assert_eq!(stdout.len(), 3_000_000);
        assert_eq!(stderr, b"no\n");
    }

    #[test]
    fn a_command_that_hangs_is_killed_with_what_it_started() {
        let temp = tempfile::tempdir().unwrap();
        let pid_file = temp.path().join("pid");
        // The second one closes its output first, so only its exit is missing.
        for script in [
            "sleep 60 & echo $! > PID; wait",
            "echo $$ > PID; exec sleep 60 >&- 2>&-",
        ] {
            let script = script.replace("PID", &pid_file.display().to_string());
            let (ended, took) = run(&script, Duration::from_secs(1), &AtomicBool::new(false));
            assert!(matches!(ended, Ended::TimedOut), "{ended:?}");
            assert!(took < Duration::from_secs(10), "{took:?}");
            let pid: u32 = std::fs::read_to_string(&pid_file)
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            let waiting = Instant::now();
            while platform::process_alive(pid) {
                assert!(waiting.elapsed() < Duration::from_secs(20), "{script}");
                std::thread::sleep(LOOK);
            }
        }
    }

    #[test]
    fn a_command_told_to_stop_ends_long_before_its_deadline() {
        let (ended, took) = run("sleep 60", Duration::from_secs(60), &AtomicBool::new(true));
        assert!(matches!(ended, Ended::Stopped), "{ended:?}");
        assert!(took < Duration::from_secs(20), "{took:?}");
    }
}
