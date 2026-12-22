//! The `archcar` binary, started with launchd's soft open-file limit of 256,
//! raises it the same way `archductor --archcar-serve` does (pinned in the
//! CLI's `daemon_fd_limit` test).

#[cfg(target_os = "linux")]
#[test]
fn archcar_binary_raises_the_open_file_soft_limit() {
    use std::fs;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let root = std::env::temp_dir().join(format!("archcar-fd-limit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg("ulimit -Sn 256 && exec \"$0\"")
        .arg(env!("CARGO_BIN_EXE_archcar"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Never reach (or hand over from) the developer's own daemon.
    use archductor_core::archcar::{handoff, remote};
    for name in [
        remote::LISTEN_ENV,
        remote::REMOTE_ENV,
        remote::TOKEN_ENV,
        handoff::LOCAL_FD_ENV,
        handoff::REMOTE_FD_ENV,
    ] {
        command.env_remove(name);
    }
    for (name, dir) in [
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_RUNTIME_DIR", "runtime"),
        ("TMPDIR", "tmp"),
    ] {
        let dir = root.join(dir);
        fs::create_dir_all(&dir).unwrap();
        command.env(name, dir);
    }
    let mut child = command.spawn().unwrap();
    let pid = child.id();

    let hard = nofile_limits(pid).map(|(_, hard)| hard);
    let expected = archductor_core::fd_limit::planned_soft_limit(Some(256), hard.flatten())
        .expect("a hard limit above 256 leaves room to raise");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut soft = None;
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        soft = nofile_limits(pid).map(|(soft, _)| soft);
        if soft == Some(Some(expected)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = Command::new("kill").arg(pid.to_string()).status();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&root);
    assert_eq!(
        soft,
        Some(Some(expected)),
        "`archcar` kept soft RLIMIT_NOFILE {soft:?}, expected {expected}"
    );
}

/// `(soft, hard)` from `/proc/<pid>/limits`, `None` meaning unlimited.
#[cfg(target_os = "linux")]
fn nofile_limits(pid: u32) -> Option<(Option<u64>, Option<u64>)> {
    let limits = std::fs::read_to_string(format!("/proc/{pid}/limits")).ok()?;
    let line = limits
        .lines()
        .find(|line| line.starts_with("Max open files"))?;
    let mut values = line["Max open files".len()..]
        .split_whitespace()
        .map(|value| value.parse::<u64>().ok());
    Some((values.next()?, values.next()?))
}
