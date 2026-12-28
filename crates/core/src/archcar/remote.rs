//! Remote archcar access: a TCP listener guarded by a shared token.
//!
//! The local endpoint (Unix socket / loopback named pipe) stays the default and
//! is protected by filesystem permissions. The TCP listener is what lets a
//! client reach the daemon from another machine without depending on a mesh VPN
//! — it is opt-in, defaults to loopback, and every connection must present the
//! token as its first line before any RPC is read.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use uuid::Uuid;

use crate::paths::AppPaths;

/// Default port for the archcar TCP listener.
pub const DEFAULT_REMOTE_PORT: u16 = 7420;

/// How long a connecting client has to present its token.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// How long a refused connection is kept open so the client can read why.
/// The accept loop waits this long at most for each wrong token.
const REFUSAL_LINGER: Duration = Duration::from_millis(250);

/// How much of a refused client's request is read and thrown away.
const REFUSAL_DRAIN_BYTES: usize = 64 * 1024;

/// Refuse absurd handshake lines rather than buffering them.
const MAX_TOKEN_BYTES: usize = 512;

/// Rejection payload, shaped like `RpcEnvelope<ArchcarResponse>` so existing
/// clients surface the reason instead of a JSON decode failure. Deliberately
/// says nothing about how wrong the token was.
const AUTH_FAILURE_LINE: &str =
    "{\"id\":\"auth\",\"payload\":{\"type\":\"error\",\"message\":\"archcar authentication failed\"}}\n";

/// Environment overrides, so a service unit can configure the listener without
/// a config file.
pub const LISTEN_ENV: &str = "ARCHDUCTOR_ARCHCAR_LISTEN";
/// Client-side: `host:port` of a remote archcar to talk to instead of the local
/// endpoint.
pub const REMOTE_ENV: &str = "ARCHDUCTOR_ARCHCAR_REMOTE";
/// Client-side: the token to present. Falls back to the local token file.
pub const TOKEN_ENV: &str = "ARCHDUCTOR_ARCHCAR_TOKEN";

pub fn token_path(paths: &AppPaths) -> PathBuf {
    paths.state_dir.join("archcar.token")
}

// --- SSH transport -------------------------------------------------------
//
// The TCP listener sends a shared bearer token in cleartext and gives every
// client the same identity, so it is only safe on loopback or a network you
// already trust. SSH is the alternative that needs no new credential: the
// client runs `ssh <host> archductor archcar stdio-proxy`, the server end
// connects to its own local socket, and the two pump bytes at each other. The
// connection is encrypted by sshd, the identity is the SSH key, revocation is
// `authorized_keys`, and no port is open on the daemon at all.
//
// This is the same shape as `git` over ssh and `docker -H ssh://`.

pub const SSH_SCHEME: &str = "ssh://";
/// What the client runs on the far side. Kept here so the client and the docs
/// cannot drift from the subcommand that implements it.
pub const SSH_PROXY_ARGS: [&str; 3] = ["archcar", "stdio-proxy", "--quiet"];

/// A daemon reached by running the stdio proxy over SSH.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshTarget {
    /// `[user@]host` — handed to `ssh` verbatim, so `~/.ssh/config` aliases,
    /// jump hosts, and per-host identities all keep working.
    pub destination: String,
    pub port: Option<u16>,
    /// The `archductor` executable on the far side. `ssh host <command>` runs a
    /// non-interactive shell, which on many systems skips the profile that adds
    /// `~/.local/bin` to PATH — so an explicit path is worth allowing.
    pub program: String,
}

impl SshTarget {
    /// The full argument list for `ssh`.
    pub fn ssh_args(&self) -> Vec<String> {
        let mut args = vec![
            // No pty: this is a byte pipe, and a pty would mangle it with echo
            // and CR translation.
            "-T".to_owned(),
            // Notice a dead peer instead of blocking forever on a read; the
            // pipe cannot carry a socket read timeout.
            "-o".to_owned(),
            "ServerAliveInterval=15".to_owned(),
            "-o".to_owned(),
            "ServerAliveCountMax=3".to_owned(),
            // A prompt would hang a background client with no terminal.
            "-o".to_owned(),
            "BatchMode=yes".to_owned(),
        ];
        if let Some(port) = self.port {
            args.push("-p".to_owned());
            args.push(port.to_string());
        }
        args.push(self.destination.clone());
        args.push(self.program.clone());
        args.extend(SSH_PROXY_ARGS.iter().map(|arg| (*arg).to_owned()));
        args
    }

    pub fn to_address(&self) -> String {
        let mut address = format!("{SSH_SCHEME}{}", self.destination);
        if let Some(port) = self.port {
            address.push_str(&format!(":{port}"));
        }
        if self.program != DEFAULT_SSH_PROGRAM {
            address.push('/');
            address.push_str(self.program.trim_start_matches('/'));
        }
        address
    }
}

const DEFAULT_SSH_PROGRAM: &str = "archductor";

/// Parse `ssh://[user@]host[:port][/path/to/archductor]`.
///
/// Returns `None` for anything that is not an `ssh://` address, so callers can
/// use it to tell the two transports apart.
pub fn parse_ssh_address(value: &str) -> Option<Result<SshTarget>> {
    let rest = value.trim().strip_prefix(SSH_SCHEME)?;
    Some(parse_ssh_rest(rest))
}

fn parse_ssh_rest(rest: &str) -> Result<SshTarget> {
    anyhow::ensure!(!rest.is_empty(), "ssh address needs a host");
    // The first `/` after the authority starts the program path. An IPv6
    // literal is bracketed, so it cannot contain a bare `/`.
    let (authority, program) = match rest.find('/') {
        Some(index) => (&rest[..index], Some(&rest[index..])),
        None => (rest, None),
    };
    anyhow::ensure!(!authority.is_empty(), "ssh address needs a host");

    let (destination, port) = split_ssh_port(authority)?;
    anyhow::ensure!(
        !destination.is_empty(),
        "ssh address `{rest}` has no host part"
    );
    let program = program
        .map(str::trim)
        .filter(|program| !program.is_empty() && *program != "/")
        .unwrap_or(DEFAULT_SSH_PROGRAM)
        .to_owned();
    Ok(SshTarget {
        destination: destination.to_owned(),
        port,
        program,
    })
}

/// Split a trailing `:port`, leaving bracketed IPv6 literals alone.
fn split_ssh_port(authority: &str) -> Result<(&str, Option<u16>)> {
    if authority.ends_with(']') {
        return Ok((authority, None));
    }
    let Some(index) = authority.rfind(':') else {
        return Ok((authority, None));
    };
    let port = authority[index + 1..].parse::<u16>().with_context(|| {
        format!(
            "ssh address port `{}` is not a port",
            &authority[index + 1..]
        )
    })?;
    Ok((&authority[..index], Some(port)))
}

/// True when a saved address names the SSH transport rather than the TCP one.
pub fn is_ssh_address(value: &str) -> bool {
    value.trim().starts_with(SSH_SCHEME)
}

/// A byte pipe to a remote archcar, carried by an `ssh` child process.
pub struct SshStream {
    child: std::process::Child,
    /// `None` once the request is sent; see [`SshStream::finish_sending`].
    stdin: Option<std::process::ChildStdin>,
    stdout: std::process::ChildStdout,
    /// ssh writes its own failures here — "Could not resolve hostname",
    /// "Permission denied (publickey)", "command not found". Drained on a
    /// thread so a full pipe cannot deadlock the transfer, and reported when
    /// the stream ends early so the caller sees the reason instead of EOF.
    stderr: Arc<Mutex<String>>,
    /// The destination and port, kept only so a failure can name the exact
    /// command that fixes it rather than quoting ssh at the operator.
    destination: String,
    port: Option<u16>,
}

impl SshStream {
    /// Close the sending side: no more requests are coming on this connection.
    ///
    /// The far side's proxy outlives a daemon that hangs up for as long as its
    /// own input stays open. An older daemon hangs up on a request it does not
    /// know, so without this the caller would wait for an answer forever.
    pub fn finish_sending(&mut self) {
        self.stdin = None;
    }

    /// Why ssh ended without an answer, or `None` when it did nothing wrong:
    /// the proxy ran and ended normally, so it was the daemon that hung up.
    fn failure(&mut self) -> Option<io::Error> {
        // Wait for ssh before reading its stderr. The drain thread is still
        // running at the moment stdout hits EOF, so reading immediately races
        // it and tends to catch only the "Permanently added ... to the list of
        // known hosts" warning — hiding the "Permission denied (publickey)"
        // that is the actual reason.
        let status = wait_briefly(&mut self.child);
        // Whatever is in stderr then is a notice, such as that an update is
        // available for the program over there.
        if status.is_some_and(|status| status.success()) {
            return None;
        }
        let detail = self
            .stderr
            .lock()
            .map(|text| ssh_failure_reason(&text))
            .unwrap_or_default();
        let mut message = match (detail.is_empty(), status) {
            (false, _) => format!("ssh transport failed: {detail}"),
            (true, Some(status)) => format!("ssh exited with {status} before the daemon answered"),
            (true, None) => "ssh transport closed unexpectedly".to_owned(),
        };
        if let Some(hint) = ssh_failure_hint(&detail, &self.destination, self.port) {
            message.push_str("\n\n");
            message.push_str(&hint);
        }
        Some(io::Error::new(io::ErrorKind::BrokenPipe, message))
    }
}

/// Reap the child, but never block the error path forever. `wait()` would hang
/// if ssh somehow closed stdout while still running, and this only exists to
/// let the stderr drain finish.
fn wait_briefly(child: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                // The drain thread may still be flushing the last of stderr.
                std::thread::sleep(Duration::from_millis(20));
                return Some(status);
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => return None,
        }
    }
}

/// Pick the line worth showing out of ssh's stderr.
///
/// ssh prefixes routine noise — host-key warnings, banners — ahead of the real
/// failure, and showing the first line reliably shows the wrong one.
fn ssh_failure_reason(stderr: &str) -> String {
    let interesting: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| !line.starts_with("Warning: Permanently added"))
        .collect();
    if interesting.is_empty() {
        return stderr.trim().to_owned();
    }
    interesting.join("; ")
}

/// Turn ssh's own diagnostics into the command that fixes them.
///
/// These three account for essentially every first connection to a new box.
/// The host-key one in particular is unavoidable and self-inflicted: the
/// transport passes `BatchMode=yes` (a password or accept-this-key prompt would
/// hang a GUI with no terminal), so ssh refuses an unknown host outright
/// instead of asking. Quoting "Host key verification failed." at someone
/// setting up their first machine tells them nothing about what to do.
fn ssh_failure_hint(detail: &str, destination: &str, port: Option<u16>) -> Option<String> {
    let host = destination.rsplit('@').next().unwrap_or(destination);
    let port_flag = port.map(|port| format!(" -p {port}")).unwrap_or_default();
    let keyscan_port = port.map(|port| format!("-p {port} ")).unwrap_or_default();

    if detail.contains("Host key verification failed") {
        return Some(format!(
            "This host is not in your known_hosts, and the connection runs with BatchMode=yes so \
             ssh cannot ask you to accept it. Connect once by hand to accept the key:\n    ssh{} \
             {destination}\nor add it without a prompt:\n    ssh-keyscan {}{} >> \
             ~/.ssh/known_hosts",
            port_flag, keyscan_port, host
        ));
    }
    if detail.contains("Permission denied") {
        return Some(format!(
            "ssh could not authenticate, and BatchMode=yes disables password prompts, so the \
             daemon needs key auth. Check that your key is on the server:\n    ssh-copy-id{} \
             {destination}",
            port_flag
        ));
    }
    if detail.contains("command not found") || detail.contains("No such file or directory") {
        return Some(format!(
            "ssh connected but could not run `archductor` on the far side — a non-interactive \
             shell often skips the profile that adds ~/.local/bin to PATH. Give the path \
             explicitly, e.g. ssh://{destination}/usr/bin/archductor"
        ));
    }
    None
}

impl Drop for SshStream {
    fn drop(&mut self) {
        // The proxy exits when its stdin closes; kill only if it does not.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Read for SshStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.stdout.read(buf) {
            // The end of the output is ssh going away mid-conversation, unless
            // it ended normally. That is the daemon hanging up, which reads
            // here as it does on every other transport.
            Ok(0) => self.failure().map_or(Ok(0), Err),
            other => other,
        }
    }
}

impl Write for SshStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stdin
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stdin.as_mut().map_or(Ok(()), Write::flush)
    }
}

/// Start `ssh <host> archductor archcar stdio-proxy` and hand back its pipes.
pub fn connect_ssh(target: &SshTarget) -> Result<SshStream> {
    let mut command = std::process::Command::new("ssh");
    command.args(target.ssh_args());
    ssh_stream(command, target)
}

fn ssh_stream(mut command: std::process::Command, target: &SshTarget) -> Result<SshStream> {
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().with_context(|| {
        format!(
            "run ssh for {} (is the OpenSSH client installed?)",
            target.destination
        )
    })?;
    let stdin = child.stdin.take().context("ssh stdin was not captured")?;
    let stdout = child.stdout.take().context("ssh stdout was not captured")?;
    let mut child_stderr = child.stderr.take().context("ssh stderr was not captured")?;

    let stderr = Arc::new(Mutex::new(String::new()));
    let sink = Arc::clone(&stderr);
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let _ = child_stderr.read_to_end(&mut buffer);
        if let Ok(mut text) = sink.lock() {
            text.push_str(&String::from_utf8_lossy(&buffer));
        }
    });

    Ok(SshStream {
        child,
        stdin: Some(stdin),
        stdout,
        stderr,
        destination: target.destination.clone(),
        port: target.port,
    })
}

/// An `ssh` whose far side runs `script`.
#[cfg(all(test, unix))]
pub(crate) fn ssh_running(script: &str) -> SshStream {
    let mut command = std::process::Command::new("sh");
    command.args(["-c", script]);
    let target = parse_ssh_address("ssh://box").unwrap().unwrap();
    ssh_stream(command, &target).unwrap()
}

/// Client-side connection profile for a server-hosted daemon, persisted so the
/// CLI and the desktop app can stay pointed at a remote archcar across
/// restarts without environment variables. Environment overrides still win.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RemoteProfile {
    /// `host:port` of the remote archcar TCP listener.
    pub address: String,
    /// Access token the daemon expects as the first line of every connection.
    pub token: String,
}

pub fn profile_path(paths: &AppPaths) -> PathBuf {
    paths.state_dir.join("remote.json")
}

/// Persist the remote profile (owner-only: it contains the token).
pub fn save_profile(paths: &AppPaths, profile: &RemoteProfile) -> Result<()> {
    anyhow::ensure!(
        !profile.address.trim().is_empty(),
        "remote address is required"
    );
    // An ssh:// address has no token by design; sshd is the authentication.
    anyhow::ensure!(
        is_ssh_address(&profile.address) || !profile.token.trim().is_empty(),
        "remote token is required"
    );
    std::fs::create_dir_all(&paths.state_dir)
        .with_context(|| format!("create archcar state dir {}", paths.state_dir.display()))?;
    let path = profile_path(paths);
    let body = serde_json::to_string_pretty(profile)?;
    std::fs::write(&path, format!("{body}\n"))
        .with_context(|| format!("write remote profile {}", path.display()))?;
    restrict_to_owner(&path)?;
    Ok(())
}

/// A saved connection is usable when it names a host, and — for the TCP
/// transport only — carries the token that transport needs. An `ssh://` entry
/// with a blank token is complete, not half-written.
fn profile_is_usable(address: &str, token: &str) -> bool {
    !address.trim().is_empty() && (is_ssh_address(address) || !token.trim().is_empty())
}

pub fn load_profile(paths: &AppPaths) -> Result<Option<RemoteProfile>> {
    let path = profile_path(paths);
    match std::fs::read_to_string(&path) {
        Ok(contents) => {
            let profile: RemoteProfile = serde_json::from_str(&contents)
                .with_context(|| format!("parse remote profile {}", path.display()))?;
            if !profile_is_usable(&profile.address, &profile.token) {
                return Ok(None);
            }
            Ok(Some(profile))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("read remote profile {}", path.display())),
    }
}

/// Remove the remote profile. Returns whether one existed.
pub fn clear_profile(paths: &AppPaths) -> Result<bool> {
    let path = profile_path(paths);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).with_context(|| format!("remove remote profile {}", path.display())),
    }
}

// --- Saved clients -------------------------------------------------------
//
// A machine can hold any number of daemons it knows how to reach, with one of
// them active. The active one is mirrored into `remote.json` on every change,
// so `configured_remote_endpoint` — and therefore every CLI command, the
// desktop bridge, and MCP — keeps reading a single file and needs no knowledge
// of the list. `clients.json` is the list; `remote.json` is the selection.

/// One saved daemon this machine can point at.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClientProfile {
    /// Stable key used by `remote use` and the desktop switcher.
    pub id: String,
    /// Human name shown in the UI; defaults to the address.
    pub label: String,
    pub address: String,
    pub token: String,
}

/// The saved-client list plus which one is selected. No active id means this
/// machine's local daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClientsFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_id: Option<String>,
    #[serde(default)]
    pub clients: Vec<ClientProfile>,
}

impl ClientsFile {
    pub fn active(&self) -> Option<&ClientProfile> {
        let id = self.active_id.as_deref()?;
        self.clients.iter().find(|client| client.id == id)
    }

    /// Find by id first, then by exact label, then case-insensitively — so
    /// `remote use devbox` works for a client labelled "Devbox".
    pub fn find(&self, key: &str) -> Option<&ClientProfile> {
        let key = key.trim();
        self.clients
            .iter()
            .find(|c| c.id == key)
            .or_else(|| self.clients.iter().find(|c| c.label == key))
            .or_else(|| {
                self.clients
                    .iter()
                    .find(|c| c.label.eq_ignore_ascii_case(key) || c.id.eq_ignore_ascii_case(key))
            })
    }

    /// Add or update by address — reconnecting to a known daemon should refresh
    /// its token rather than accumulate duplicates. Returns the client's id.
    pub fn upsert(&mut self, label: Option<&str>, address: &str, token: &str) -> String {
        let address = address.trim().to_owned();
        let token = token.trim().to_owned();
        if let Some(existing) = self.clients.iter_mut().find(|c| c.address == address) {
            existing.token = token;
            if let Some(label) = label.map(str::trim).filter(|l| !l.is_empty()) {
                existing.label = label.to_owned();
            }
            return existing.id.clone();
        }
        let label = label
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .unwrap_or(&address)
            .to_owned();
        let id = self.unique_id(&client_id_from(&label));
        self.clients.push(ClientProfile {
            id: id.clone(),
            label,
            address,
            token,
        });
        id
    }

    /// Remove by id or label. Clears the selection when the active one goes.
    pub fn remove(&mut self, key: &str) -> bool {
        let Some(id) = self.find(key).map(|c| c.id.clone()) else {
            return false;
        };
        self.clients.retain(|c| c.id != id);
        if self.active_id.as_deref() == Some(id.as_str()) {
            self.active_id = None;
        }
        true
    }

    fn unique_id(&self, base: &str) -> String {
        if !self.clients.iter().any(|c| c.id == base) {
            return base.to_owned();
        }
        (2..)
            .map(|n| format!("{base}-{n}"))
            .find(|candidate| !self.clients.iter().any(|c| &c.id == candidate))
            .expect("an unused suffix always exists")
    }
}

/// Slug for a label: lowercase, non-alphanumerics collapsed to single dashes.
fn client_id_from(label: &str) -> String {
    let mut id = String::new();
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            id.push(ch.to_ascii_lowercase());
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    let id = id.trim_matches('-').to_owned();
    if id.is_empty() {
        "client".to_owned()
    } else {
        id
    }
}

pub fn clients_path(paths: &AppPaths) -> PathBuf {
    paths.state_dir.join("clients.json")
}

/// Load the saved clients. A machine that only ever used `remote connect`
/// before this file existed still has a `remote.json`; adopt it as the first
/// client so upgrading does not silently drop the connection.
pub fn load_clients(paths: &AppPaths) -> Result<ClientsFile> {
    let path = clients_path(paths);
    let mut file = match std::fs::read_to_string(&path) {
        Ok(contents) => serde_json::from_str::<ClientsFile>(&contents)
            .with_context(|| format!("parse saved clients {}", path.display()))?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => ClientsFile::default(),
        Err(err) => {
            return Err(err).with_context(|| format!("read saved clients {}", path.display()))
        }
    };
    file.clients
        .retain(|c| profile_is_usable(&c.address, &c.token));
    if file.active().is_none() {
        file.active_id = None;
    }
    if file.clients.is_empty() {
        if let Some(profile) = load_profile(paths)? {
            let id = file.upsert(None, &profile.address, &profile.token);
            file.active_id = Some(id);
        }
    }
    Ok(file)
}

/// Persist the list (owner-only: it holds every token) and mirror the active
/// client into `remote.json` so every existing reader follows the selection.
pub fn save_clients(paths: &AppPaths, file: &ClientsFile) -> Result<()> {
    std::fs::create_dir_all(&paths.state_dir)
        .with_context(|| format!("create archcar state dir {}", paths.state_dir.display()))?;
    let path = clients_path(paths);
    let body = serde_json::to_string_pretty(file)?;
    std::fs::write(&path, format!("{body}\n"))
        .with_context(|| format!("write saved clients {}", path.display()))?;
    restrict_to_owner(&path)?;
    match file.active() {
        Some(client) => save_profile(
            paths,
            &RemoteProfile {
                address: client.address.clone(),
                token: client.token.clone(),
            },
        ),
        None => clear_profile(paths).map(|_| ()),
    }
}

/// Read the access token, creating one on first use. The file is owner-only:
/// anyone who can read it can drive every workspace on this machine.
pub fn ensure_token(paths: &AppPaths) -> Result<String> {
    let path = token_path(paths);
    if let Some(existing) = read_token(&path)? {
        return Ok(existing);
    }
    std::fs::create_dir_all(&paths.state_dir)
        .with_context(|| format!("create archcar state dir {}", paths.state_dir.display()))?;
    let token = generate_token();
    write_token(&path, &token)?;
    Ok(token)
}

pub fn read_token(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(contents) => {
            let token = contents.trim().to_owned();
            Ok((!token.is_empty()).then_some(token))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("read archcar token {}", path.display())),
    }
}

/// Replace the token, invalidating every client that still holds the old one.
///
/// Also forgets every registered notification device: rotation is the
/// documented way to revoke a phone, and a revoked phone must stop receiving
/// APNs pushes too, not just lose its socket. Devices are cleared before the
/// token is written so a failure here leaves the old token (and the operator
/// retries) instead of rotating while stale devices keep getting pushes.
pub fn rotate_token(paths: &AppPaths) -> Result<String> {
    crate::notifications::NotificationDeviceStore::new(&paths.database_path)
        .clear()
        .context("clear notification device registrations")?;
    std::fs::create_dir_all(&paths.state_dir)?;
    let token = generate_token();
    write_token(&token_path(paths), &token)?;
    // Grants the old value approved die with it, their minted access tokens
    // revoked: rotating the shared token means every client it let in is out.
    super::oauth::forget_grants_of_rotated_shared_token(paths)
        .context("end the oauth grants the rotated token approved")?;
    Ok(token)
}

// --- Named access tokens --------------------------------------------------
//
// The legacy token above is one shared `full` credential: rotating it revokes
// every client at once. Named tokens are what the owner hands to someone (or
// something) else: each has its own name, access level, optional expiry, and
// individual revocation. They authenticate the same TCP handshake; nothing
// changes on the wire.

/// Where the named tokens live: next to the legacy token, owner-only. Bodies
/// are plaintext for the same reason the legacy token's is — whoever reads
/// this file owns the machine already.
pub fn tokens_path(paths: &AppPaths) -> PathBuf {
    paths.state_dir.join("archcar.tokens.json")
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NamedToken {
    pub id: String,
    pub name: String,
    pub token: String,
    #[serde(default)]
    pub level: super::access::AccessLevel,
    pub created_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_ms: Option<u64>,
}

impl NamedToken {
    pub fn expired(&self, now_ms: u64) -> bool {
        self.expires_ms.is_some_and(|expires| now_ms >= expires)
    }

    pub fn summary(&self) -> crate::archcar::protocol::AccessTokenSummary {
        crate::archcar::protocol::AccessTokenSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            level: self.level,
            created_ms: self.created_ms,
            expires_ms: self.expires_ms,
            token_suffix: self
                .token
                .chars()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect(),
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// Every named token, expired ones included (the listing shows them; the
/// handshake refuses them).
pub fn load_named_tokens(paths: &AppPaths) -> Result<Vec<NamedToken>> {
    let path = tokens_path(paths);
    let contents = match std::fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(err).with_context(|| format!("read archcar tokens {}", path.display()))
        }
    };
    serde_json::from_str(&contents)
        .with_context(|| format!("parse archcar tokens {}", path.display()))
}

/// Silence the phones of every named token that has expired: the expiry
/// counterpart of the revoke handler's `remove_registered_by`. Pushes carry
/// chat text, so a phone must not outlive the credential that enrolled it
/// just because nobody revoked it.
///
/// `swept` holds the ids already handled by this caller, so a token that
/// stays expired (they are listed until revoked) costs no database write
/// after its first sweep. Returns how many devices were removed.
pub(crate) fn sweep_expired_token_devices(
    paths: &AppPaths,
    db_path: &Path,
    swept: &mut std::collections::HashSet<String>,
) -> Result<usize> {
    let now = now_ms();
    let tokens = load_named_tokens(paths)?;
    // `swept` keeps only ids that are still expired: a token revoked (gone
    // from the list) needs no entry, and one that stops reading as expired —
    // a clock that jumped forward and was corrected — must be swept again
    // when it really expires, or a phone it re-enrolled would outlive it.
    let expired_now: std::collections::HashSet<&str> = tokens
        .iter()
        .filter(|token| token.expired(now))
        .map(|token| token.id.as_str())
        .collect();
    swept.retain(|id| expired_now.contains(id.as_str()));
    let expired: Vec<NamedToken> = tokens
        .into_iter()
        .filter(|token| token.expired(now) && !swept.contains(&token.id))
        .collect();
    if expired.is_empty() {
        return Ok(0);
    }
    let store = crate::notifications::NotificationDeviceStore::new(db_path);
    let mut removed = 0;
    for token in expired {
        removed += store.remove_registered_by(&token.id)?;
        swept.insert(token.id);
    }
    Ok(removed)
}

/// Serializes every read-modify-write of the named-token store within this
/// process, so simultaneous creates, revokes and OAuth refreshes cannot
/// lose each other's writes. The daemon is the only writer; the CLI goes
/// through its RPCs.
static TOKEN_STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn lock_token_store() -> std::sync::MutexGuard<'static, ()> {
    TOKEN_STORE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Write a credential file atomically and born 0600: the bytes go to an
/// owner-only temp file in the same directory, which then renames over the
/// destination, so no reader ever sees a half-written or world-readable
/// store.
pub(crate) fn write_owner_only_atomic(path: &Path, body: &str) -> Result<()> {
    use std::io::Write as _;
    let directory = path
        .parent()
        .with_context(|| format!("credential path {} has no parent", path.display()))?;
    let temp = directory.join(format!(
        ".{}.tmp-{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("credential"),
        Uuid::new_v4().simple()
    ));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = (|| -> Result<()> {
        let mut file = options
            .open(&temp)
            .with_context(|| format!("create credential temp {}", temp.display()))?;
        file.write_all(body.as_bytes())?;
        file.sync_all().ok();
        drop(file);
        #[cfg(windows)]
        let _ = std::fs::remove_file(path);
        std::fs::rename(&temp, path)
            .with_context(|| format!("move credential into place at {}", path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

fn save_named_tokens(paths: &AppPaths, tokens: &[NamedToken]) -> Result<()> {
    std::fs::create_dir_all(&paths.state_dir)
        .with_context(|| format!("create archcar state dir {}", paths.state_dir.display()))?;
    let path = tokens_path(paths);
    let body = serde_json::to_string_pretty(tokens)?;
    write_owner_only_atomic(&path, &format!("{body}\n"))
        .with_context(|| format!("write archcar tokens {}", path.display()))?;
    Ok(())
}

/// Mint a named token. The returned entry holds the only copy of the body a
/// caller should show; listings carry summaries.
pub fn create_named_token(
    paths: &AppPaths,
    name: &str,
    level: super::access::AccessLevel,
    expires_in_days: Option<u32>,
) -> Result<NamedToken> {
    let expires_ms =
        expires_in_days.map(|days| now_ms().saturating_add(u64::from(days) * 24 * 60 * 60 * 1000));
    create_named_token_expiring_at(paths, name, level, expires_ms)
}

/// Like [`create_named_token`], but with the expiry given as an absolute
/// millisecond timestamp: OAuth mints must die exactly with the credential
/// that approved them, which day-granular expiry cannot express.
pub fn create_named_token_expiring_at(
    paths: &AppPaths,
    name: &str,
    level: super::access::AccessLevel,
    expires_ms: Option<u64>,
) -> Result<NamedToken> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "a token needs a name");
    let _guard = lock_token_store();
    let mut tokens = load_named_tokens(paths)?;
    anyhow::ensure!(
        !tokens.iter().any(|existing| existing.name == name),
        "a token named `{name}` already exists; revoke it first or pick another name"
    );
    let token = NamedToken {
        id: Uuid::new_v4().simple().to_string(),
        name: name.to_owned(),
        token: generate_token(),
        level,
        created_ms: now_ms(),
        expires_ms,
    };
    tokens.push(token.clone());
    save_named_tokens(paths, &tokens)?;
    Ok(token)
}

/// Remove one token by name or id. Takes effect at the next handshake; a
/// connection it already authenticated keeps its stream, like legacy
/// rotation.
pub fn revoke_named_token(paths: &AppPaths, name_or_id: &str) -> Result<Option<NamedToken>> {
    let needle = name_or_id.trim();
    let _guard = lock_token_store();
    let mut tokens = load_named_tokens(paths)?;
    let position = tokens
        .iter()
        .position(|token| token.name == needle || token.id == needle);
    let Some(position) = position else {
        return Ok(None);
    };
    let removed = tokens.remove(position);
    save_named_tokens(paths, &tokens)?;
    Ok(Some(removed))
}

fn write_token(path: &Path, token: &str) -> Result<()> {
    write_owner_only_atomic(path, &format!("{token}\n"))
        .with_context(|| format!("write archcar token {}", path.display()))
}

fn generate_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

#[cfg(unix)]
fn restrict_to_owner(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .with_context(|| format!("restrict archcar token {}", path.display()))
}

#[cfg(not(unix))]
fn restrict_to_owner(_path: &Path) -> Result<()> {
    // Windows inherits the state directory's ACL; there is no portable chmod.
    Ok(())
}

/// Parse a listen address. A bare port or `:port` means loopback, which is the
/// safe default: opening to the network has to be spelled out.
pub fn parse_listen_addr(value: &str) -> Result<SocketAddr> {
    let value = value.trim();
    anyhow::ensure!(!value.is_empty(), "listen address is required");
    if let Ok(port) = value.trim_start_matches(':').parse::<u16>() {
        return Ok(SocketAddr::from(([127, 0, 0, 1], port)));
    }
    value
        .to_socket_addrs()
        .with_context(|| format!("resolve archcar listen address `{value}`"))?
        .next()
        .with_context(|| format!("archcar listen address `{value}` resolved to nothing"))
}

/// True when the address is reachable from outside this machine. Callers log a
/// warning for these, since the token is then the only thing in the way.
pub fn is_public_addr(addr: &SocketAddr) -> bool {
    !addr.ip().is_loopback()
}

fn listen_addr_from(env_value: Option<&str>) -> Option<Result<SocketAddr>> {
    env_value.map(parse_listen_addr)
}

pub fn listen_path(paths: &AppPaths) -> PathBuf {
    paths.state_dir.join("archcar.listen")
}

/// Remember the listen address for every daemon on this machine, not just the
/// one the service manager starts.
///
/// Remote access used to live only in the service unit's environment, so
/// whichever daemon reached the socket first decided whether a phone could
/// connect at all: the app spawns its own sidecar on demand, that sidecar
/// holds the socket with no TCP listener, and the installed service then
/// cannot bind and restarts forever. Storing the address next to the token
/// takes the race out of it — whoever ends up serving reads the same file.
pub fn save_listen_addr(paths: &AppPaths, addr: Option<&SocketAddr>) -> Result<()> {
    let path = listen_path(paths);
    let Some(addr) = addr else {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => {
                Err(err).with_context(|| format!("clear archcar listen {}", path.display()))
            }
        };
    };
    std::fs::create_dir_all(&paths.state_dir)
        .with_context(|| format!("create archcar state dir {}", paths.state_dir.display()))?;
    std::fs::write(&path, format!("{addr}\n"))
        .with_context(|| format!("write archcar listen {}", path.display()))
}

/// The saved listen address, if remote access was ever enabled here.
///
/// Only a missing file means "not configured". A permission error, a broken
/// link, or any other I/O failure is reported: swallowing it would start the
/// daemon with no TCP access and no reason why the remote access someone
/// configured had disappeared.
pub fn load_listen_addr(paths: &AppPaths) -> Option<Result<SocketAddr>> {
    let path = listen_path(paths);
    let contents = match std::fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Err(err) => {
            return Some(
                Err(err).with_context(|| format!("read archcar listen {}", path.display())),
            );
        }
    };
    let value = contents.trim();
    (!value.is_empty()).then(|| parse_listen_addr(value))
}

/// Where this daemon should listen: the environment first, so a one-off run
/// can still override, then what was saved when remote access was enabled.
pub fn configured_listen_addr(paths: &AppPaths) -> Option<Result<SocketAddr>> {
    resolve_listen_addr(std::env::var(LISTEN_ENV).ok().as_deref(), paths)
}

/// `configured_listen_addr` with the environment value passed in, so tests can
/// drive both inputs without touching the process-wide environment.
fn resolve_listen_addr(env_value: Option<&str>, paths: &AppPaths) -> Option<Result<SocketAddr>> {
    listen_addr_from(env_value).or_else(|| load_listen_addr(paths))
}

pub fn bind(addr: SocketAddr) -> Result<TcpListener> {
    TcpListener::bind(addr).with_context(|| format!("bind archcar tcp listener on {addr}"))
}

/// Accept one connection and check its token line. Returns `Ok(None)` when the
/// client failed the handshake, so the caller keeps serving instead of dying.
/// `Err` always means `accept` itself failed, never that one client did.
pub fn accept_authenticated(
    listener: &TcpListener,
    expected_token: &str,
) -> io::Result<Option<(TcpStream, SocketAddr)>> {
    Ok(accept_with_level(listener, expected_token, &[])?
        .map(|(stream, peer, _level)| (stream, peer)))
}

/// A credential that passed the handshake: its level, and the token itself
/// so a long-lived connection can re-check that it is still valid.
#[derive(Debug, Clone)]
pub struct AuthedClient {
    pub level: super::access::AccessLevel,
    pub token: String,
}

/// [`accept_authenticated`], but matching the legacy token (level `full`)
/// and the named tokens, and saying which credential authenticated.
pub fn accept_with_level(
    listener: &TcpListener,
    legacy_token: &str,
    named: &[NamedToken],
) -> io::Result<Option<(TcpStream, SocketAddr, AuthedClient)>> {
    let (stream, peer) = listener.accept()?;
    // Setting up the accepted socket fails when the client is already gone:
    // macOS answers EINVAL to `setsockopt` after a reset, which is what a phone
    // going to sleep or changing network leaves behind.
    Ok(authenticate(stream, legacy_token, named)
        .unwrap_or(None)
        .map(|(stream, authed)| (stream, peer, authed)))
}

fn authenticate(
    mut stream: TcpStream,
    legacy_token: &str,
    named: &[NamedToken],
) -> io::Result<Option<(TcpStream, AuthedClient)>> {
    // The listener may be non-blocking; the accepted stream must not be, since
    // the handshake relies on a read timeout.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT))?;
    let Some(token) = read_token_line(&mut stream)? else {
        return Ok(None);
    };
    let Some(level) = credential_level(&token, legacy_token, named) else {
        // Reply in the envelope shape every client already parses, so the
        // failure reads as "authentication failed" and not as a decode error.
        let _ = stream.write_all(AUTH_FAILURE_LINE.as_bytes());
        refuse_gently(&mut stream);
        return Ok(None);
    };
    stream.set_read_timeout(None)?;
    Ok(Some((stream, AuthedClient { level, token })))
}

/// The level the presented token earns, or `None` when it matches nothing.
/// Every candidate is compared, match or not, so timing says nothing about
/// which entry (if any) was close.
pub(crate) fn credential_level(
    presented: &str,
    legacy_token: &str,
    named: &[NamedToken],
) -> Option<super::access::AccessLevel> {
    let now = now_ms();
    let mut earned = None;
    if constant_time_eq(presented, legacy_token) {
        earned = Some(super::access::AccessLevel::Full);
    }
    for token in named {
        if constant_time_eq(presented, &token.token) && !token.expired(now) && earned.is_none() {
            earned = Some(token.level);
        }
    }
    earned
}

/// Close a refused connection so the refusal arrives. Dropping the socket
/// with the client's request still unread resets the connection, and a reset
/// can discard what was just written: the client then reports a broken pipe
/// instead of the refusal. So stop sending, and read what the client sends
/// until it hangs up, within [`REFUSAL_LINGER`] and [`REFUSAL_DRAIN_BYTES`].
fn refuse_gently(stream: &mut TcpStream) {
    let _ = stream.shutdown(std::net::Shutdown::Write);
    if stream.set_read_timeout(Some(REFUSAL_LINGER)).is_err() {
        return;
    }
    let deadline = std::time::Instant::now() + REFUSAL_LINGER;
    let mut buffer = [0_u8; 4096];
    let mut drained = 0;
    while drained < REFUSAL_DRAIN_BYTES && std::time::Instant::now() < deadline {
        match stream.read(&mut buffer) {
            Ok(length) if length > 0 => drained += length,
            _ => break,
        }
    }
}

/// Read exactly the token line, one byte at a time. A buffered reader would
/// swallow the RPC line that follows on the same connection.
fn read_token_line(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut token = Vec::new();
    let mut byte = [0_u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => return Ok(None),
            Ok(_) if byte[0] == b'\n' => break,
            Ok(_) => {
                token.push(byte[0]);
                if token.len() > MAX_TOKEN_BYTES {
                    return Ok(None);
                }
            }
            Err(_) => return Ok(None),
        }
    }
    Ok(Some(
        String::from_utf8_lossy(&token)
            .trim_end_matches('\r')
            .to_owned(),
    ))
}

/// Open an authenticated connection to a remote archcar.
pub fn connect(addr: &str, token: &str) -> Result<TcpStream> {
    let mut stream =
        TcpStream::connect(addr).with_context(|| format!("connect to archcar at {addr}"))?;
    stream.write_all(token.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    Ok(stream)
}

/// Compare without an early exit on the first differing byte.
pub(crate) fn constant_time_eq(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.bytes()
        .zip(b.bytes())
        .fold(0_u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn a_missing_listen_file_means_remote_access_was_never_enabled() {
        let temp = tempfile::tempdir().unwrap();
        assert!(load_listen_addr(&paths_in(temp.path())).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_listen_file_is_reported_not_treated_as_off() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        save_listen_addr(&paths, Some(&parse_listen_addr("0.0.0.0:7420").unwrap())).unwrap();
        let path = listen_path(&paths);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read_to_string(&path).is_ok() {
            // Running as root, where the mode does not deny anything.
            return;
        }

        let err = load_listen_addr(&paths)
            .expect("an unreadable file is not \"not configured\"")
            .expect_err("the read failure is surfaced");
        assert!(err.to_string().contains("read archcar listen"), "{err}");
    }

    #[test]
    fn an_unknown_host_key_is_explained_with_the_command_that_fixes_it() {
        // BatchMode=yes means ssh refuses instead of prompting, so this is the
        // first thing every new machine hits. The raw ssh line says nothing
        // about what to do about it.
        let hint = ssh_failure_hint("Host key verification failed.", "arch@buildbox", Some(2222))
            .expect("an unknown host key is explainable");

        assert!(hint.contains("ssh-keyscan -p 2222 buildbox"), "{hint}");
        assert!(hint.contains("ssh -p 2222 arch@buildbox"), "{hint}");
        assert!(hint.contains("BatchMode"), "{hint}");
    }

    #[test]
    fn the_default_port_is_left_out_of_the_suggested_commands() {
        let hint = ssh_failure_hint("Host key verification failed.", "buildbox", None)
            .expect("an unknown host key is explainable");

        assert!(hint.contains("ssh-keyscan buildbox"), "{hint}");
        assert!(
            !hint.contains("-p "),
            "no port flag when none was given: {hint}"
        );
    }

    #[test]
    fn a_missing_archductor_on_the_far_side_suggests_an_explicit_path() {
        let hint = ssh_failure_hint(
            "bash: line 1: archductor: command not found",
            "arch@buildbox",
            None,
        )
        .expect("a missing far-side binary is explainable");

        assert!(hint.contains("ssh://arch@buildbox/"), "{hint}");
    }

    #[test]
    fn an_unrecognized_ssh_failure_gets_no_invented_advice() {
        assert!(ssh_failure_hint("Connection reset by peer", "buildbox", None).is_none());
    }

    fn ssh(address: &str) -> SshTarget {
        parse_ssh_address(address)
            .expect("an ssh:// address")
            .expect("a valid ssh:// address")
    }

    #[test]
    fn an_ssh_address_parses_user_host_port_and_program() {
        assert_eq!(
            ssh("ssh://deploy@build.internal:2222/opt/archductor/bin/archductor"),
            SshTarget {
                destination: "deploy@build.internal".to_owned(),
                port: Some(2222),
                program: "/opt/archductor/bin/archductor".to_owned(),
            }
        );
        // Bare host: the program defaults, and `ssh` resolves the name through
        // ~/.ssh/config like any other destination.
        assert_eq!(
            ssh("ssh://devbox"),
            SshTarget {
                destination: "devbox".to_owned(),
                port: None,
                program: "archductor".to_owned(),
            }
        );
    }

    #[test]
    fn an_ipv6_literal_is_not_mistaken_for_a_port() {
        let target = ssh("ssh://[fe80::1]");

        assert_eq!(target.destination, "[fe80::1]");
        assert_eq!(target.port, None);
    }

    #[test]
    fn a_non_ssh_address_is_left_to_the_tcp_transport() {
        assert!(parse_ssh_address("devbox:7420").is_none());
        assert!(!is_ssh_address("devbox:7420"));
        assert!(is_ssh_address("  ssh://devbox  "));
    }

    #[test]
    fn a_broken_ssh_address_is_an_error_not_a_silent_fallback() {
        // Falling through to the TCP transport here would ask for a token the
        // user never intended to supply.
        assert!(parse_ssh_address("ssh://").unwrap().is_err());
        assert!(parse_ssh_address("ssh://host:notaport").unwrap().is_err());
    }

    #[test]
    fn ssh_args_disable_the_pty_and_prompts_and_end_with_the_proxy() {
        let args = ssh("ssh://deploy@host:2222").ssh_args();

        assert!(args.contains(&"-T".to_owned()), "{args:?}");
        // A password prompt would hang a client with no terminal.
        assert!(args.contains(&"BatchMode=yes".to_owned()), "{args:?}");
        assert!(
            args.contains(&"ServerAliveInterval=15".to_owned()),
            "{args:?}"
        );
        // Destination, then the program, then the proxy subcommand — in that
        // order, or ssh treats the arguments as part of the host expression.
        assert_eq!(
            args[args.len() - 5..],
            [
                "deploy@host".to_owned(),
                "archductor".to_owned(),
                "archcar".to_owned(),
                "stdio-proxy".to_owned(),
                "--quiet".to_owned(),
            ]
        );
        assert!(args.contains(&"2222".to_owned()), "{args:?}");
    }

    #[test]
    fn an_ssh_address_round_trips_through_the_saved_form() {
        for address in [
            "ssh://devbox",
            "ssh://deploy@build.internal:2222",
            "ssh://deploy@host/opt/bin/archductor",
        ] {
            assert_eq!(ssh(address).to_address(), address);
        }
    }

    #[test]
    fn the_ssh_failure_reason_skips_the_host_key_warning() {
        // ssh prints the known-hosts warning first, so reporting the first line
        // hides the reason the connection actually failed.
        let stderr = "Warning: Permanently added 'server' (ED25519) to the list of known hosts.\n\
                      arch@server: Permission denied (publickey).\n";

        assert_eq!(
            ssh_failure_reason(stderr),
            "arch@server: Permission denied (publickey)."
        );
    }

    #[test]
    fn the_ssh_failure_reason_falls_back_to_whatever_there_is() {
        assert_eq!(
            ssh_failure_reason("Warning: Permanently added 'x' (ED25519).\n"),
            "Warning: Permanently added 'x' (ED25519)."
        );
        assert_eq!(ssh_failure_reason("   \n  "), "");
    }

    #[test]
    fn an_ssh_profile_saves_and_loads_without_a_token() {
        // The TCP transport cannot work without a token, so a blank one used to
        // mean "half written". ssh:// has no token by design.
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());

        save_profile(
            &paths,
            &RemoteProfile {
                address: "ssh://deploy@host".to_owned(),
                token: String::new(),
            },
        )
        .unwrap();

        let loaded = load_profile(&paths).unwrap().unwrap();
        assert_eq!(loaded.address, "ssh://deploy@host");
        assert!(loaded.token.is_empty());
    }

    #[test]
    fn a_tcp_profile_still_requires_a_token() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());

        let err = save_profile(
            &paths,
            &RemoteProfile {
                address: "devbox:7420".to_owned(),
                token: String::new(),
            },
        )
        .unwrap_err();

        assert!(err.to_string().contains("token"), "{err}");
    }

    /// Review 2, item 7: unlocked read-modify-write lost tokens under
    /// concurrent creates (9 of 16 survived).
    #[test]
    fn concurrent_token_creates_all_survive() {
        let temp = tempfile::tempdir().unwrap();
        let paths = std::sync::Arc::new(paths_in(temp.path()));
        let handles: Vec<_> = (0..16)
            .map(|index| {
                let paths = std::sync::Arc::clone(&paths);
                std::thread::spawn(move || {
                    create_named_token(
                        &paths,
                        &format!("client-{index}"),
                        super::super::access::AccessLevel::Read,
                        None,
                    )
                    .unwrap()
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let tokens = load_named_tokens(&paths).unwrap();
        assert_eq!(tokens.len(), 16, "lost tokens: {tokens:?}");
    }

    /// Minor from the same review: the file must never exist with open
    /// permissions, so it is created 0600 rather than chmodded after.
    #[cfg(unix)]
    #[test]
    fn token_files_are_born_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        create_named_token(&paths, "a", super::super::access::AccessLevel::Read, None).unwrap();
        let mode = std::fs::metadata(tokens_path(&paths))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "mode {mode:o}");
    }

    fn paths_in(dir: &Path) -> AppPaths {
        AppPaths {
            config_dir: dir.join("config"),
            data_dir: dir.join("data"),
            state_dir: dir.join("state"),
            cache_dir: dir.join("cache"),
            database_path: dir.join("data/archductor.db"),
            logs_dir: dir.join("state/logs"),
        }
    }

    #[test]
    fn saving_clients_mirrors_the_active_one_into_the_remote_profile() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());

        let mut file = ClientsFile::default();
        let devbox = file.upsert(Some("Devbox"), "devbox:7420", "tok-a");
        let builder = file.upsert(Some("Builder"), "builder:7420", "tok-b");
        file.active_id = Some(builder.clone());
        save_clients(&paths, &file).unwrap();

        // Every existing reader goes through the profile, so it must follow.
        let profile = load_profile(&paths).unwrap().unwrap();
        assert_eq!(profile.address, "builder:7420");
        assert_eq!(profile.token, "tok-b");

        // Switching rewrites the mirror rather than accumulating state.
        let mut file = load_clients(&paths).unwrap();
        assert_eq!(file.clients.len(), 2);
        file.active_id = Some(devbox);
        save_clients(&paths, &file).unwrap();
        assert_eq!(
            load_profile(&paths).unwrap().unwrap().address,
            "devbox:7420"
        );

        // Selecting this machine clears the mirror entirely.
        file.active_id = None;
        save_clients(&paths, &file).unwrap();
        assert!(load_profile(&paths).unwrap().is_none());
        assert_eq!(load_clients(&paths).unwrap().clients.len(), 2);
    }

    #[test]
    fn reconnecting_to_a_known_address_refreshes_it_instead_of_duplicating() {
        let mut file = ClientsFile::default();
        let first = file.upsert(Some("Devbox"), "devbox:7420", "old");
        let again = file.upsert(None, "devbox:7420", "new");

        assert_eq!(first, again);
        assert_eq!(file.clients.len(), 1);
        assert_eq!(file.clients[0].token, "new");
        assert_eq!(
            file.clients[0].label, "Devbox",
            "an unnamed reconnect keeps the label"
        );
    }

    #[test]
    fn client_ids_are_slugs_and_stay_unique() {
        let mut file = ClientsFile::default();
        file.upsert(Some("My Devbox!"), "a:1", "t");
        file.upsert(Some("My Devbox!"), "b:2", "t");
        file.upsert(Some("   "), "c:3", "t");

        let ids: Vec<_> = file.clients.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["my-devbox", "my-devbox-2", "c-3"]);
        assert_eq!(
            file.clients[2].label, "c:3",
            "a blank label falls back to the address"
        );
    }

    #[test]
    fn clients_are_found_by_id_or_label_and_removal_clears_the_selection() {
        let mut file = ClientsFile::default();
        let id = file.upsert(Some("Devbox"), "devbox:7420", "tok");
        file.active_id = Some(id.clone());

        assert_eq!(
            file.find("devbox").map(|c| c.id.as_str()),
            Some(id.as_str())
        );
        assert_eq!(
            file.find("Devbox").map(|c| c.id.as_str()),
            Some(id.as_str())
        );
        assert_eq!(
            file.find("DEVBOX").map(|c| c.id.as_str()),
            Some(id.as_str())
        );
        assert!(file.find("nope").is_none());

        assert!(file.remove("Devbox"));
        assert!(file.clients.is_empty());
        assert_eq!(
            file.active_id, None,
            "removing the active client selects this machine"
        );
        assert!(!file.remove("Devbox"));
    }

    #[test]
    fn an_existing_single_profile_is_adopted_as_the_first_client() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        save_profile(
            &paths,
            &RemoteProfile {
                address: "devbox:7420".to_owned(),
                token: "tok".to_owned(),
            },
        )
        .unwrap();

        let file = load_clients(&paths).unwrap();

        assert_eq!(
            file.clients.len(),
            1,
            "upgrading must not drop the connection"
        );
        assert_eq!(
            file.active().map(|c| c.address.as_str()),
            Some("devbox:7420")
        );
        assert_eq!(file.clients[0].label, "devbox:7420");
    }

    #[test]
    fn an_active_id_with_no_matching_client_falls_back_to_this_machine() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        std::fs::write(
            clients_path(&paths),
            r#"{"active_id":"ghost","clients":[{"id":"devbox","label":"Devbox","address":"devbox:7420","token":"tok"}]}"#,
        )
        .unwrap();

        let file = load_clients(&paths).unwrap();

        assert_eq!(file.active_id, None);
        assert_eq!(file.clients.len(), 1);
    }

    #[test]
    fn clients_with_a_blank_address_or_token_are_dropped_on_load() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        std::fs::write(
            clients_path(&paths),
            r#"{"clients":[{"id":"a","label":"A","address":"","token":"t"},{"id":"b","label":"B","address":"b:1","token":"  "}]}"#,
        )
        .unwrap();

        assert!(load_clients(&paths).unwrap().clients.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn clients_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        let mut file = ClientsFile::default();
        file.upsert(Some("Devbox"), "devbox:7420", "tok");
        save_clients(&paths, &file).unwrap();

        let mode = std::fs::metadata(clients_path(&paths))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the file holds every client's token");
    }

    #[test]
    fn token_is_created_once_and_reused() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());

        let first = ensure_token(&paths).unwrap();
        let second = ensure_token(&paths).unwrap();

        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
        assert_eq!(
            read_token(&token_path(&paths)).unwrap().as_deref(),
            Some(first.as_str())
        );

        // Register a phone, then rotate: rotation is "revoke a phone", so the
        // device registration must go with the old token.
        let devices = crate::notifications::NotificationDeviceStore::new(&paths.database_path);
        devices
            .register("ios", "feedbeef", "ai.perceo.archductor.ios")
            .unwrap();
        assert_eq!(devices.list().unwrap().len(), 1);

        let rotated = rotate_token(&paths).unwrap();
        assert_ne!(rotated, first);
        assert_eq!(devices.list().unwrap().len(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn token_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        ensure_token(&paths).unwrap();

        let mode = std::fs::metadata(token_path(&paths))
            .unwrap()
            .permissions()
            .mode();

        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn saved_profile_resolves_to_a_remote_endpoint() {
        use crate::archcar::client::{configured_remote_endpoint, ArchcarEndpoint};
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());

        // No env, no profile: local daemon.
        assert!(configured_remote_endpoint(&paths).unwrap().is_none());

        save_profile(
            &paths,
            &RemoteProfile {
                address: "devbox:7420".to_owned(),
                token: "tok-abc".to_owned(),
            },
        )
        .unwrap();
        let endpoint = configured_remote_endpoint(&paths).unwrap().unwrap();
        match endpoint {
            ArchcarEndpoint::Remote { address, token } => {
                assert_eq!(address, "devbox:7420");
                assert_eq!(token, "tok-abc");
            }
            other => panic!("expected remote endpoint, got {other:?}"),
        }
    }

    #[test]
    fn remote_profile_round_trips_and_clears() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());

        assert!(load_profile(&paths).unwrap().is_none());

        let profile = RemoteProfile {
            address: "devbox:7420".to_owned(),
            token: "tok-123".to_owned(),
        };
        save_profile(&paths, &profile).unwrap();
        assert_eq!(load_profile(&paths).unwrap(), Some(profile));

        // Owner-only: the file holds the access token.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(profile_path(&paths))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        assert!(clear_profile(&paths).unwrap());
        assert!(!clear_profile(&paths).unwrap());
        assert!(load_profile(&paths).unwrap().is_none());

        // Empty fields are rejected on save and treated as absent on load.
        let err = save_profile(
            &paths,
            &RemoteProfile {
                address: " ".to_owned(),
                token: "x".to_owned(),
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("address"), "{err}");
    }

    #[test]
    fn saved_listen_address_outlives_the_process_that_configured_it() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        assert!(load_listen_addr(&paths).is_none());

        let addr = parse_listen_addr("0.0.0.0:7420").unwrap();
        save_listen_addr(&paths, Some(&addr)).unwrap();
        assert_eq!(load_listen_addr(&paths).unwrap().unwrap(), addr);

        // Uninstalling remote access takes the address with it.
        save_listen_addr(&paths, None).unwrap();
        assert!(load_listen_addr(&paths).is_none());
        // Clearing what is already clear is not an error.
        save_listen_addr(&paths, None).unwrap();
    }

    #[test]
    fn configured_listen_prefers_the_environment_over_the_saved_address() {
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        let saved = parse_listen_addr("0.0.0.0:7420").unwrap();
        save_listen_addr(&paths, Some(&saved)).unwrap();

        // The env value is passed in rather than read from the process, so the
        // result does not depend on what the invoking shell exported.
        let from_env = parse_listen_addr("127.0.0.1:9000").unwrap();
        assert_eq!(
            resolve_listen_addr(Some("127.0.0.1:9000"), &paths)
                .unwrap()
                .unwrap(),
            from_env
        );

        // No env var: the saved address is what a daemon binds, which is the
        // whole point — an app-spawned sidecar has no service environment.
        assert_eq!(resolve_listen_addr(None, &paths).unwrap().unwrap(), saved);

        // Neither configured: no TCP listener at all.
        let empty = tempfile::tempdir().unwrap();
        assert!(resolve_listen_addr(None, &paths_in(empty.path())).is_none());
    }

    #[test]
    fn listen_addresses_default_to_loopback() {
        assert_eq!(
            parse_listen_addr("7420").unwrap(),
            SocketAddr::from(([127, 0, 0, 1], 7420))
        );
        assert_eq!(
            parse_listen_addr(":9000").unwrap(),
            SocketAddr::from(([127, 0, 0, 1], 9000))
        );
        assert_eq!(
            parse_listen_addr("0.0.0.0:7420").unwrap(),
            SocketAddr::from(([0, 0, 0, 0], 7420))
        );
        assert!(parse_listen_addr("  ").is_err());

        assert!(!is_public_addr(&parse_listen_addr("7420").unwrap()));
        assert!(is_public_addr(&parse_listen_addr("0.0.0.0:7420").unwrap()));
    }

    #[test]
    fn a_refused_client_that_already_sent_its_request_still_reads_why() {
        let listener = bind(parse_listen_addr("127.0.0.1:0").unwrap()).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            assert!(accept_authenticated(&listener, "correct-horse")
                .unwrap()
                .is_none());
        });

        // A request the daemon never reads. Closing on it unread would reset
        // the connection and could throw the refusal away.
        let mut rejected = connect(&addr.to_string(), "wrong-token").unwrap();
        let request = format!("{}\n", "x".repeat(16 * 1024));
        rejected.write_all(request.as_bytes()).unwrap();
        server.join().unwrap();

        let mut refusal = String::new();
        rejected.read_to_string(&mut refusal).unwrap();
        assert!(refusal.contains("authentication failed"), "{refusal}");
    }

    #[test]
    fn a_correct_token_is_accepted_and_a_wrong_one_is_refused() {
        let listener = bind(parse_listen_addr("127.0.0.1:0").unwrap()).unwrap();
        let addr = listener.local_addr().unwrap();
        let token = "correct-horse".to_owned();

        let server_token = token.clone();
        let server = std::thread::spawn(move || {
            // First connection presents a bad token, second a good one.
            assert!(accept_authenticated(&listener, &server_token)
                .unwrap()
                .is_none());
            let (mut stream, _) = accept_authenticated(&listener, &server_token)
                .unwrap()
                .expect("authenticated connection");
            // The handshake must not swallow bytes the client pipelined behind
            // the token line.
            let mut byte = [0_u8; 4];
            stream.read_exact(&mut byte).unwrap();
            assert_eq!(&byte, b"ping");
            stream.write_all(b"pong").unwrap();
        });

        let mut rejected = connect(&addr.to_string(), "wrong-token").unwrap();
        let mut refusal = String::new();
        rejected.read_to_string(&mut refusal).unwrap();
        assert!(refusal.contains("authentication failed"), "{refusal}");
        // The refusal must decode as a normal RPC error response.
        let value: serde_json::Value = serde_json::from_str(refusal.trim()).unwrap();
        assert_eq!(value["payload"]["type"], "error");
        assert!(value["id"].is_string());

        // Write the token and the payload in one burst, the way a real client
        // pipelines its first RPC.
        let mut accepted = TcpStream::connect(addr).unwrap();
        accepted
            .write_all(format!("{token}\nping").as_bytes())
            .unwrap();
        accepted.flush().unwrap();
        let mut reply = [0_u8; 4];
        accepted.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"pong");

        server.join().unwrap();
    }

    #[test]
    fn named_tokens_round_trip_create_list_revoke() {
        use crate::archcar::access::AccessLevel;
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());

        let created = create_named_token(&paths, "phone", AccessLevel::Manage, Some(30)).unwrap();
        assert_eq!(created.level, AccessLevel::Manage);
        assert!(created.expires_ms.is_some());
        // A second token with the same name is refused, so `revoke <name>` is
        // never ambiguous.
        assert!(create_named_token(&paths, "phone", AccessLevel::Read, None).is_err());
        // A name made of spaces is not a name.
        assert!(create_named_token(&paths, "  ", AccessLevel::Read, None).is_err());

        let listed = load_named_tokens(&paths).unwrap();
        assert_eq!(listed, vec![created.clone()]);
        let summary = created.summary();
        assert_eq!(summary.name, "phone");
        assert_eq!(summary.token_suffix.chars().count(), 4);
        assert!(created.token.ends_with(&summary.token_suffix));

        let revoked = revoke_named_token(&paths, "phone").unwrap().unwrap();
        assert_eq!(revoked.id, created.id);
        assert!(load_named_tokens(&paths).unwrap().is_empty());
        assert!(revoke_named_token(&paths, "phone").unwrap().is_none());
    }

    /// qa F1 on #526: expiry refused the credential but kept its phones.
    /// The sweep drops exactly the expired token's devices: not a live
    /// token's, not the owner's.
    #[test]
    fn the_expiry_sweep_drops_only_an_expired_tokens_devices() {
        use crate::archcar::access::AccessLevel;
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        let expiring = create_named_token(&paths, "expiring", AccessLevel::Full, None).unwrap();
        let live = create_named_token(&paths, "live", AccessLevel::Full, Some(30)).unwrap();
        let devices = crate::notifications::NotificationDeviceStore::new(&paths.database_path);
        let bundle = "ai.perceo.archductor.ios";
        devices
            .register_by("ios", "expiring-phone", bundle, Some(&expiring.id))
            .unwrap();
        devices
            .register_by("ios", "live-phone", bundle, Some(&live.id))
            .unwrap();
        devices.register("ios", "owner-phone", bundle).unwrap();
        let tokens = |devices: &crate::notifications::NotificationDeviceStore| {
            let mut tokens: Vec<String> = devices
                .list()
                .unwrap()
                .into_iter()
                .map(|device| device.token)
                .collect();
            tokens.sort();
            tokens
        };

        // Nothing has expired yet: nothing goes.
        let mut swept = std::collections::HashSet::new();
        assert_eq!(
            sweep_expired_token_devices(&paths, &paths.database_path, &mut swept).unwrap(),
            0
        );
        assert_eq!(tokens(&devices).len(), 3);

        let mut stored = load_named_tokens(&paths).unwrap();
        stored
            .iter_mut()
            .find(|token| token.id == expiring.id)
            .unwrap()
            .expires_ms = Some(1);
        save_named_tokens(&paths, &stored).unwrap();

        assert_eq!(
            sweep_expired_token_devices(&paths, &paths.database_path, &mut swept).unwrap(),
            1
        );
        assert_eq!(tokens(&devices), vec!["live-phone", "owner-phone"]);
        assert!(swept.contains(&expiring.id));
        // Expiry is not revocation: the token is still listed.
        assert_eq!(load_named_tokens(&paths).unwrap().len(), 2);
        // Swept once, then left alone; and a fresh sweep is a harmless no-op.
        assert_eq!(
            sweep_expired_token_devices(&paths, &paths.database_path, &mut swept).unwrap(),
            0
        );
        assert_eq!(
            sweep_expired_token_devices(
                &paths,
                &paths.database_path,
                &mut std::collections::HashSet::new()
            )
            .unwrap(),
            0
        );
        assert_eq!(tokens(&devices), vec!["live-phone", "owner-phone"]);
    }

    #[cfg(unix)]
    #[test]
    fn the_tokens_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let paths = paths_in(temp.path());
        create_named_token(&paths, "a", crate::archcar::access::AccessLevel::Read, None).unwrap();
        let mode = std::fs::metadata(tokens_path(&paths))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "mode was {mode:o}");
    }

    #[test]
    fn a_credential_earns_exactly_its_level() {
        use crate::archcar::access::AccessLevel;
        let named = vec![
            NamedToken {
                id: "1".into(),
                name: "reader".into(),
                token: "reader-token".into(),
                level: AccessLevel::Read,
                created_ms: 0,
                expires_ms: None,
            },
            NamedToken {
                id: "2".into(),
                name: "expired".into(),
                token: "expired-token".into(),
                level: AccessLevel::Full,
                created_ms: 0,
                expires_ms: Some(1),
            },
        ];
        assert_eq!(
            credential_level("legacy", "legacy", &named),
            Some(AccessLevel::Full)
        );
        assert_eq!(
            credential_level("reader-token", "legacy", &named),
            Some(AccessLevel::Read)
        );
        // An expired token authenticates nothing, whatever its level was.
        assert_eq!(credential_level("expired-token", "legacy", &named), None);
        assert_eq!(credential_level("wrong", "legacy", &named), None);
    }

    /// The wire handshake is unchanged: a named token is presented exactly
    /// like the legacy one, and the level comes back out of the accept.
    #[test]
    fn a_named_token_authenticates_the_tcp_handshake_with_its_level() {
        use crate::archcar::access::AccessLevel;
        let listener = bind(parse_listen_addr("127.0.0.1:0").unwrap()).unwrap();
        let addr = listener.local_addr().unwrap();
        let named = vec![NamedToken {
            id: "1".into(),
            name: "reader".into(),
            token: "reader-token".into(),
            level: AccessLevel::Read,
            created_ms: 0,
            expires_ms: None,
        }];

        let mut client = TcpStream::connect(addr).unwrap();
        client.write_all(b"reader-token\n").unwrap();
        client.flush().unwrap();
        let accepted = accept_with_level(&listener, "legacy", &named)
            .unwrap()
            .expect("a live named token authenticates");
        assert_eq!(accepted.2.level, AccessLevel::Read);

        // The legacy token still works and is full access: the owner's
        // already-paired phone keeps its whole surface.
        let mut client = TcpStream::connect(addr).unwrap();
        client.write_all(b"legacy\n").unwrap();
        client.flush().unwrap();
        let accepted = accept_with_level(&listener, "legacy", &named)
            .unwrap()
            .expect("the legacy token still authenticates");
        assert_eq!(accepted.2.level, AccessLevel::Full);
    }

    #[test]
    fn constant_time_comparison_still_compares() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "abcd"));
    }

    /// A phone that sleeps or changes network mid-connect resets its socket.
    /// macOS then answers EINVAL to any `setsockopt` on it, which must read as
    /// one failed client and not as a broken listener.
    #[cfg(unix)]
    #[test]
    fn a_client_that_resets_before_the_handshake_is_not_a_listener_failure() {
        let listener = bind(parse_listen_addr("127.0.0.1:0").unwrap()).unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        // Zero linger makes the close send RST rather than FIN.
        rustix::net::sockopt::set_socket_linger(&client, Some(Duration::ZERO)).unwrap();
        drop(client);
        std::thread::sleep(Duration::from_millis(50));

        let accepted = accept_authenticated(&listener, "token");

        assert!(matches!(accepted, Ok(None)), "{accepted:?}");
    }
}
