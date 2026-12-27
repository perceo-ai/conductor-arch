//! Expiring a named token silences the phones it enrolled, as revoking it
//! does.
//!
//! A real `archductor --archcar-serve` daemon on its own state dirs and a
//! loopback listener, because the thing under test is what the running daemon
//! does on its own: nobody revokes anything, the token simply runs out. One
//! test keeps the same daemon process throughout (the token expires while it
//! runs); the other writes an already-expired token and its device into the
//! stores before the daemon ever starts (it expired while the daemon was down).
//!
//! The device list is what a push is sent to (`send_apns_notification` sends to
//! `NotificationDeviceStore::list()` and nothing else), so a device gone from it
//! is a device no push is attempted for.
//!
//! Nothing here touches this process's environment: the daemon gets its
//! environment per-child, so these tests are safe at cargo's default
//! parallelism.
#![cfg(unix)]

use archductor_core::archcar::access::AccessLevel;
use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, RpcEnvelope};
use archductor_core::archcar::{handoff, remote};
use archductor_core::notifications::NotificationDeviceStore;
use archductor_core::paths::AppPaths;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DAEMON_READY_TIMEOUT: Duration = Duration::from_secs(20);
const DAEMON_STOP_GRACE: Duration = Duration::from_secs(5);
/// Generous next to the daemon's one-second sweep, so a slow CI box does not
/// flake; a sweep that never runs still fails well inside it.
const SWEEP_TIMEOUT: Duration = Duration::from_secs(15);
const BUNDLE: &str = "ai.perceo.archductor.ios";

/// The running-daemon case: the token is valid when the phone enrolls, then
/// expires while the same daemon process keeps running. Its device must go;
/// a device another, still-valid token enrolled must stay.
#[test]
fn a_token_that_expires_while_the_daemon_runs_loses_its_devices() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let paths = test_paths(&root);
    let expiring = remote::create_named_token(&paths, "expiring", AccessLevel::Full, None).unwrap();
    let staying = remote::create_named_token(&paths, "staying", AccessLevel::Full, None).unwrap();

    let mut daemon = Daemon::start(&root);
    let pid = daemon.child.id();

    register_device(&daemon.address, &expiring.token, "device-of-expiring");
    register_device(&daemon.address, &staying.token, "device-of-staying");
    assert_eq!(
        device_tokens(&paths),
        vec!["device-of-expiring", "device-of-staying"]
    );

    // Back-dated rather than slept past, as qa's probe did: expired as of the
    // epoch, with nothing revoked.
    set_expiry(&paths, &expiring.id, 1);
    // A connection the expired token can no longer make; the sweep must not
    // depend on it, but a phone retrying is the realistic next event.
    let refused = send_request(
        &daemon.address,
        &expiring.token,
        &register_request("device-of-expiring-again"),
    );
    assert!(refused.contains("authentication failed"), "{refused}");

    let left = wait_for_devices(&paths, |devices| {
        !devices.iter().any(|d| d == "device-of-expiring")
    });
    assert_eq!(left, vec!["device-of-staying"], "{left:?}");
    assert!(
        daemon.child.try_wait().unwrap().is_none(),
        "the daemon exited; the sweep must run in the same process"
    );
    assert_eq!(daemon.child.id(), pid);

    // The surviving token still works, and the expired one stays expired:
    // it is listed (expiry is not revocation) but cannot enrol a phone.
    register_device(&daemon.address, &staying.token, "device-of-staying-2");
    let ids: Vec<String> = remote::load_named_tokens(&paths)
        .unwrap()
        .into_iter()
        .map(|token| token.id)
        .collect();
    assert!(ids.contains(&expiring.id), "{ids:?}");
    assert_eq!(
        wait_for_devices(&paths, |devices| devices.len() == 2),
        vec!["device-of-staying", "device-of-staying-2"]
    );
    daemon.stop();
}

/// The daemon-was-down case: the token expired, and its device row was left
/// behind, before this daemon started. Starting it must sweep the stale row
/// without any client connecting, and leave a valid token's device alone.
#[test]
fn a_token_that_expired_while_the_daemon_was_down_loses_its_devices_on_start() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let paths = test_paths(&root);
    let expired = remote::create_named_token(&paths, "expired", AccessLevel::Full, None).unwrap();
    let valid = remote::create_named_token(&paths, "valid", AccessLevel::Full, None).unwrap();
    set_expiry(&paths, &expired.id, 1);
    let store = NotificationDeviceStore::new(&paths.database_path);
    store
        .register_by("ios", "stale-device", BUNDLE, Some(&expired.id))
        .unwrap();
    store
        .register_by("ios", "valid-device", BUNDLE, Some(&valid.id))
        .unwrap();
    store.register("ios", "owner-device", BUNDLE).unwrap();
    assert_eq!(device_tokens(&paths).len(), 3);

    let mut daemon = Daemon::start(&root);
    let left = wait_for_devices(&paths, |devices| {
        !devices.iter().any(|d| d == "stale-device")
    });
    assert_eq!(left, vec!["owner-device", "valid-device"], "{left:?}");
    daemon.stop();
}

fn register_request(device: &str) -> ArchcarRequest {
    ArchcarRequest::RegisterNotificationDevice {
        platform: "ios".to_owned(),
        token: device.to_owned(),
        app_bundle: BUNDLE.to_owned(),
    }
}

fn register_device(address: &str, token: &str, device: &str) {
    let reply = send_request(address, token, &register_request(device));
    let envelope: RpcEnvelope<ArchcarResponse> = serde_json::from_str(&reply)
        .unwrap_or_else(|err| panic!("unparseable reply {reply:?}: {err}"));
    assert!(
        matches!(envelope.payload, ArchcarResponse::Ack),
        "{:?}",
        envelope.payload
    );
}

/// One request over the remote listener, answered by one line.
fn send_request(address: &str, token: &str, request: &ArchcarRequest) -> String {
    let mut stream = remote::connect(address, token).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let envelope = RpcEnvelope {
        id: "1".to_owned(),
        payload: request.clone(),
    };
    // The refusal may already have closed the write side.
    let _ = writeln!(stream, "{}", serde_json::to_string(&envelope).unwrap());
    let _ = stream.flush();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    line
}

fn set_expiry(paths: &AppPaths, id: &str, expires_ms: u64) {
    let path = remote::tokens_path(paths);
    let mut tokens: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let token = tokens
        .iter_mut()
        .find(|token| token["id"] == id)
        .expect("token to back-date");
    token["expires_ms"] = expires_ms.into();
    fs::write(&path, serde_json::to_string_pretty(&tokens).unwrap()).unwrap();
}

fn device_tokens(paths: &AppPaths) -> Vec<String> {
    let mut tokens: Vec<String> = NotificationDeviceStore::new(&paths.database_path)
        .list()
        .unwrap()
        .into_iter()
        .map(|device| device.token)
        .collect();
    tokens.sort();
    tokens
}

fn wait_for_devices(paths: &AppPaths, done: impl Fn(&[String]) -> bool) -> Vec<String> {
    let deadline = Instant::now() + SWEEP_TIMEOUT;
    loop {
        let devices = device_tokens(paths);
        if done(&devices) || Instant::now() >= deadline {
            return devices;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The paths the daemon resolves from [`app_env`] under `root`.
fn test_paths(root: &Path) -> AppPaths {
    let data_dir = root.join("xdg/data/archductor");
    let state_dir = root.join("xdg/state/archductor");
    AppPaths {
        config_dir: root.join("xdg/config/archductor"),
        database_path: data_dir.join("archductor.db"),
        logs_dir: state_dir.join("logs"),
        cache_dir: root.join("xdg/cache/archductor"),
        data_dir,
        state_dir,
    }
}

struct Daemon {
    address: String,
    child: Child,
}

impl Daemon {
    fn start(root: &Path) -> Self {
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        // A loopback port is picked, released, then handed to the daemon, so
        // another process can take it in between: retry an unlucky port.
        for attempt in 0..5 {
            let address = format!("127.0.0.1:{}", free_loopback_port());
            let mut command = Command::new(env!("CARGO_BIN_EXE_archductor"));
            for name in developer_archcar_env() {
                command.env_remove(name);
            }
            let child = command
                .arg("--archcar-serve")
                .envs(app_env(root))
                .env("HOME", &home)
                .env("USERPROFILE", &home)
                .env(remote::LISTEN_ENV, &address)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn archcar daemon");
            let mut daemon = Self { address, child };
            if daemon.wait_until_ready() {
                return daemon;
            }
            daemon.stop();
            assert!(attempt < 4, "archcar daemon never came up");
        }
        unreachable!("the loop either returns or asserts");
    }

    fn wait_until_ready(&mut self) -> bool {
        let deadline = Instant::now() + DAEMON_READY_TIMEOUT;
        loop {
            if self.child.try_wait().expect("poll daemon").is_some() {
                return false;
            }
            if std::net::TcpStream::connect(&self.address).is_ok() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn stop(&mut self) {
        match self.child.try_wait() {
            Ok(None) => {}
            Ok(Some(_)) | Err(_) => return,
        }
        let _ = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status();
        let deadline = Instant::now() + DAEMON_STOP_GRACE;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Ok(Some(_)) | Err(_) => return,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.stop();
    }
}

fn free_loopback_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Set inside a developer's own Archductor session; a test must never reach
/// that session's daemon or bind its remote listener.
fn developer_archcar_env() -> Vec<&'static str> {
    vec![
        remote::LISTEN_ENV,
        remote::REMOTE_ENV,
        remote::TOKEN_ENV,
        handoff::LOCAL_FD_ENV,
        handoff::REMOTE_FD_ENV,
    ]
}

fn app_env(root: &Path) -> [(&'static str, PathBuf); 8] {
    [
        ("XDG_CONFIG_HOME", root.join("xdg/config")),
        ("XDG_DATA_HOME", root.join("xdg/data")),
        ("XDG_STATE_HOME", root.join("xdg/state")),
        ("XDG_CACHE_HOME", root.join("xdg/cache")),
        ("XDG_RUNTIME_DIR", root.join("xdg/runtime")),
        ("TMPDIR", root.join("xdg/tmp")),
        ("APPDATA", root.join("xdg/config")),
        ("LOCALAPPDATA", root.join("xdg/data")),
    ]
}
