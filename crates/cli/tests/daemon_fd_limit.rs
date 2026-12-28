//! Every archcar daemon entrypoint raises its open-file soft limit.
//!
//! Clients launch `archductor --archcar-serve` by default (the `archcar`
//! binary only when `ARCHDUCTOR_ARCHCAR_BIN` names it), so a raise that only
//! the `archcar` binary performs leaves the common daemon at launchd's 256.

use std::fs;
use std::path::{Path, PathBuf};

/// Every `ArchcarServer::start(` or `bind(` under `crates/*/src` sits in a function that
/// called `fd_limit::raise_for_daemon()` first, so a daemon entrypoint added
/// later cannot skip it unnoticed. Files of tests (`*_tests.rs`) are left out;
/// one inside a `#[cfg(test)]` module elsewhere is flagged rather than silently
/// skipped. An entrypoint uses `start`: `bind` alone does not look after what
/// an earlier daemon left, and doing that apart from it once came first.
#[test]
fn every_daemon_entrypoint_raises_the_open_file_limit_before_binding() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut sources = Vec::new();
    for entry in fs::read_dir(&crates).unwrap() {
        collect_rust_files(&entry.unwrap().path().join("src"), &mut sources);
    }
    let mut entrypoints = Vec::new();
    let mut missing = Vec::new();
    let mut only_binding = Vec::new();
    for source in sources {
        if source.to_string_lossy().ends_with("_tests.rs") {
            continue;
        }
        let text = fs::read_to_string(&source).unwrap();
        // Test modules do NOT reliably sit at the end of a file (archcar's own
        // server.rs has one 41% in), so scan the whole text. None starts a
        // server under crates/*/src today; one added later fails here loudly
        // instead of going unchecked.
        let code = text.as_str();
        let starts = code.match_indices("ArchcarServer::start(");
        let binds = code.match_indices("ArchcarServer::bind(");
        for (at, call) in starts.chain(binds) {
            let function = code[..at].rfind("fn ").unwrap_or(0);
            let name = code[function..].split('(').next().unwrap_or_default();
            let entry = format!("{}: {name}", source.display());
            if !code[function..at].contains("raise_for_daemon()") {
                missing.push(entry.clone());
            }
            // The desktop app's test harness binds one with nothing behind it.
            if call.contains("bind")
                && !source
                    .components()
                    .any(|part| part.as_os_str() == "testing")
            {
                only_binding.push(entry.clone());
            }
            entrypoints.push(entry);
        }
    }
    // The `archcar` binary and `archductor --archcar-serve`, at least: an
    // empty scan would pass vacuously.
    assert!(
        entrypoints.len() >= 2,
        "found too few daemon entrypoints to check: {entrypoints:?}"
    );
    assert!(
        missing.is_empty(),
        "daemon entrypoints that bind without fd_limit::raise_for_daemon(): {missing:?}"
    );
    assert!(
        only_binding.is_empty(),
        "daemon entrypoints that bind and do not start: {only_binding:?}"
    );
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// The daemon clients start by default, started with launchd's soft limit of
/// 256, raises it the same way the `archcar` binary does.
#[cfg(target_os = "linux")]
#[test]
fn cli_server_mode_raises_the_open_file_soft_limit() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg("ulimit -Sn 256 && exec \"$0\" --archcar-serve")
        .arg(env!("CARGO_BIN_EXE_archductor"))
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
    assert_eq!(
        soft,
        Some(Some(expected)),
        "`archductor --archcar-serve` kept soft RLIMIT_NOFILE {soft:?}, expected {expected}"
    );
}

/// `(soft, hard)` from `/proc/<pid>/limits`, `None` meaning unlimited.
#[cfg(target_os = "linux")]
fn nofile_limits(pid: u32) -> Option<(Option<u64>, Option<u64>)> {
    let limits = fs::read_to_string(format!("/proc/{pid}/limits")).ok()?;
    let line = limits
        .lines()
        .find(|line| line.starts_with("Max open files"))?;
    let mut values = line["Max open files".len()..]
        .split_whitespace()
        .map(|value| value.parse::<u64>().ok());
    Some((values.next()?, values.next()?))
}
