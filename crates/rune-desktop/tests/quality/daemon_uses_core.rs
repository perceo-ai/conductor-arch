//! Finding and reaching the daemon is `archductor-core`'s job, shared with
//! the CLI. The Electron app re-implemented it in TypeScript (socket paths,
//! the endpoint file, service-unit parsing, the saved-machines files) and
//! had to be kept in step by hand. This crate must not grow a third copy.
//! See `docs/rune/CLEANUP.md`, section 7.

use crate::support::{report, sources};

/// Things only a local copy of core's logic would need to spell out.
const CORES_ALONE: &[(&str, &str)] = &[
    ("archcar.sock", "the socket path"),
    ("archcar.endpoint", "the Windows endpoint file"),
    ("archcar.token", "the token file"),
    ("clients.json", "the saved-machines file"),
    ("remote.json", "the selection mirror"),
    ("XDG_RUNTIME_DIR", "the socket directory"),
    ("XDG_STATE_HOME", "the state directory"),
    ("LaunchAgents", "the launchd unit"),
    (".plist", "the launchd unit"),
    ("systemd", "the systemd unit"),
    ("ARCHDUCTOR_ARCHCAR", "an environment variable core names"),
    ("stdio-proxy", "the SSH proxy command"),
    ("ServerAliveInterval", "the SSH options"),
    ("7420", "the default port"),
    ("UnixStream", "a socket connection"),
    ("TcpStream", "a network connection"),
];

#[test]
fn nothing_about_finding_the_daemon_is_spelled_out_here() {
    let mut found = Vec::new();
    // Copy may name a port or a service manager to the person reading it;
    // that is wording, not a way of reaching the daemon.
    let is_copy = |path: &str| path == "src/strings.rs" || path.starts_with("src/strings/");
    for source in sources().iter().filter(|source| !is_copy(&source.path)) {
        for (number, line) in &source.code {
            for (needle, what) in CORES_ALONE {
                if line.contains(needle) {
                    found.push(format!(
                        "  {}:{number}: {what} ({needle:?}): {}",
                        source.path,
                        line.trim()
                    ));
                }
            }
        }
    }
    report(
        "A local copy of core's connection logic. Call archductor-core instead.",
        &found,
    );
}

#[test]
fn the_live_transport_reaches_the_daemon_through_core() {
    let live = sources()
        .into_iter()
        .find(|source| source.path == "src/daemon/live.rs")
        .expect("src/daemon/live.rs exists");
    for needed in [
        "ArchcarClient::from_paths",
        "ArchcarClient::local",
        "installed_service_for_endpoint",
    ] {
        assert!(
            live.code.iter().any(|(_, line)| line.contains(needed)),
            "src/daemon/live.rs no longer uses core's {needed}"
        );
    }
}
