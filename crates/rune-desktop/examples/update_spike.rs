//! WP-29 spike: does `rune-update` really install an update and relaunch?
//!
//! A small Rune app that opens a real window, checks a signed feed, downloads
//! and verifies the next version, swaps its own `.app` bundle and is relaunched
//! by the updater. It is driven by `scripts/rune-update-spike.sh`, which
//! builds it at two versions, signs both bundles and serves the feed.
//!
//! Everything it does is written to `spike.log` beside the bundle, because a
//! bundled app has no terminal.
//!
//! Environment (read once at launch):
//! - `UPDATE_SPIKE_FEED`: URL of the signed `latest.json`. Unset: no updater.
//! - `UPDATE_SPIKE_PUBKEY`: hex Ed25519 public key the feed must be signed by.
//! - `UPDATE_SPIKE_TEAM`: Apple Team ID the staged bundle must be signed by.
//!   Unset: the code-signing team is not checked.
//! - `UPDATE_SPIKE_UPDATES_DIR`: where the updater keeps its state and logs.
//!   Unset: `~/Library/Caches/<bundle id>/Updates`.
//!
//! The version is compiled in from `UPDATE_SPIKE_VERSION`.
//!
//! `update_spike --fetch <https url>` opens no window: it fetches the URL
//! through the updater's own HTTP transport and reports the status on stderr.
//! The loopback feed is plain HTTP, so this is how the spike covers the TLS
//! and redirect path a published feed uses.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::{App, AppHandle, AppSpec, Cx, El, QuitReason, Tx, Waker, WindowHandle, col, text};
use rune_update::config::UpdaterConfig;
use rune_update::machine::View;
use rune_update::platform::Platform;
use rune_update::service::{Answer, QuitDecision, QuitRequester, Ticket, UpdaterService};
use rune_update::transport::{HttpRequest, Transport, UreqTransport};
use rune_update::trust::{MacTeamPolicy, SignatureMode, TrustPolicy};

const VERSION: &str = match option_env!("UPDATE_SPIKE_VERSION") {
    Some(version) => version,
    None => "0.0.1",
};
const APP_NAME: &str = "Archductor Update Spike";
const APP_SLUG: &str = "archductor-update-spike";
const BUNDLE_ID: &str = "ai.perceo.archductor.update-spike";
const FEED_ARTIFACT: &str = "desktop";
const FEED_CHANNEL: &str = "stable";
const WINDOW: (f32, f32) = (420.0, 180.0);
/// The app never stays open: it quits by itself once it has nothing left to do.
const LINGER: Duration = Duration::from_secs(3);
/// A run that has not finished by now is stuck; close the window and say so.
const WATCHDOG: Duration = Duration::from_secs(120);

struct State {
    ui: AppHandle<State>,
    status: String,
    log: Log,
    service: Option<UpdaterService>,
    check: Option<Ticket>,
    install: Option<Ticket>,
}

/// Appends lines to `spike.log` beside the bundle (or the binary, unbundled).
#[derive(Clone)]
struct Log(Arc<Mutex<Option<std::fs::File>>>);

impl Log {
    fn open() -> Self {
        let file = std::env::current_exe().ok().and_then(|exe| {
            let home = bundle_root(&exe).unwrap_or(exe);
            let path = home.parent()?.join("spike.log");
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .ok()
        });
        Self(Arc::new(Mutex::new(file)))
    }

    fn line(&self, message: &str) {
        let Ok(mut guard) = self.0.lock() else { return };
        if let Some(file) = guard.as_mut() {
            let pid = std::process::id();
            let _ = writeln!(file, "[v{VERSION} pid {pid}] {message}");
        }
    }
}

/// `…/Name.app` when `exe` is `…/Name.app/Contents/MacOS/<binary>`.
fn bundle_root(exe: &Path) -> Option<PathBuf> {
    let root = exe.parent()?.parent()?.parent()?;
    (root.extension()? == "app").then(|| root.to_path_buf())
}

fn hex_key(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut key = [0_u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(index * 2..index * 2 + 2)?, 16).ok()?;
    }
    Some(key)
}

/// What the environment asked for, or why there is no updater this run.
fn updater_config() -> Result<(UpdaterConfig, String), String> {
    let feed = std::env::var("UPDATE_SPIKE_FEED").map_err(|_| "no feed set".to_owned())?;
    let key = std::env::var("UPDATE_SPIKE_PUBKEY")
        .ok()
        .and_then(|hex| hex_key(&hex))
        .ok_or("UPDATE_SPIKE_PUBKEY is not a hex Ed25519 key")?;
    let mac_team = std::env::var("UPDATE_SPIKE_TEAM")
        .ok()
        .filter(|team| !team.is_empty())
        .map_or(MacTeamPolicy::Disabled, MacTeamPolicy::TeamId);
    let mut config = UpdaterConfig::new(APP_NAME, VERSION).with_trust(TrustPolicy {
        ed25519_public_keys: vec![key],
        signature_mode: SignatureMode::Required,
        enforce_monotonic_sequence: true,
        mac_team,
        ..TrustPolicy::default()
    });
    APP_SLUG.clone_into(&mut config.app_slug);
    BUNDLE_ID.clone_into(&mut config.bundle_id);
    config.updates_dir = std::env::var_os("UPDATE_SPIKE_UPDATES_DIR").map(PathBuf::from);
    // The spike drives the one check itself.
    config.auto_check = false;
    Ok((config, feed))
}

#[cfg(target_os = "macos")]
fn make_platform(config: UpdaterConfig, feed: &str, log: &Log) -> Option<Arc<dyn Platform>> {
    use rune_update::engine::UpdateEngine;
    use rune_update::feed::StaticJsonFeed;
    use rune_update::hooks::DefaultHooks;
    use rune_update::macos::{MacPlatform, MacUpdateConfig, receipt};
    use rune_update::store::FileUpdateStore;

    let exe = std::env::current_exe().ok()?;
    let updates = config
        .updates_dir
        .clone()
        .unwrap_or_else(|| receipt::default_updates_dir(BUNDLE_ID));
    let store = Arc::new(FileUpdateStore::new(updates.join("updater-store.json")));
    let feed =
        StaticJsonFeed::new(feed).with_expected_identity(APP_SLUG, FEED_ARTIFACT, FEED_CHANNEL);
    let engine = Arc::new(UpdateEngine::new(
        config.clone(),
        Arc::new(feed),
        Arc::new(UreqTransport::new()),
        store,
    ));
    // The spike bundles are signed with the Developer ID but not notarized,
    // so the Gatekeeper assessment is off. Signature and team are still checked.
    let mac = MacUpdateConfig {
        require_gatekeeper: Some(false),
        ..MacUpdateConfig::default()
    };
    let platform = MacPlatform::with_engine(&exe, config, mac, engine, Arc::new(DefaultHooks));
    if platform.is_none() {
        log.line("no updater: not running from a matching .app bundle");
    }
    platform.map(|platform| Arc::new(platform) as Arc<dyn Platform>)
}

#[cfg(not(target_os = "macos"))]
fn make_platform(config: UpdaterConfig, feed: &str, log: &Log) -> Option<Arc<dyn Platform>> {
    log.line("no updater: the spike wires only the macOS platform");
    let _ = (config, feed);
    None
}

fn start_service(handle: &AppHandle<State>, log: &Log) -> Option<UpdaterService> {
    let (config, feed) = match updater_config() {
        Ok(found) => found,
        Err(why) => {
            log.line(&format!("no updater: {why}"));
            return None;
        }
    };

    let quit_handle = handle.clone();
    let quit: QuitRequester = Arc::new(move |_attempt, reply| {
        let reply = Mutex::new(Some(reply));
        let after = quit_handle.clone();
        quit_handle.request_quit_then(QuitReason::Update, move |approved| {
            let decision = if approved {
                QuitDecision::Approved
            } else {
                QuitDecision::Cancelled
            };
            if let Ok(mut slot) = reply.lock()
                && let Some(reply) = slot.take()
            {
                reply(decision);
            }
            after.update(poll);
        });
    });
    let wake_handle = handle.clone();
    let waker: Waker = Arc::new(move || wake_handle.update(poll));

    let platform_config = config.clone();
    let platform_log = log.clone();
    Some(UpdaterService::start(
        &config,
        Box::new(move || make_platform(platform_config, &feed, &platform_log)),
        None,
        None,
        Some(quit),
        Some(waker),
    ))
}

/// Move the updater forward: called whenever its worker has news.
fn poll(state: &mut State, tx: &mut Tx) {
    let Some(service) = state.service.as_mut() else {
        return;
    };
    let _ = service.poll();

    if let Some(ticket) = state.check
        && let Some(answer) = service.take_answer(ticket)
    {
        state.check = None;
        state.log.line(&format!("check answered: {answer:?}"));
    }
    if let Some(ticket) = state.install
        && let Some(answer) = service.take_answer(ticket)
    {
        state.install = None;
        state.log.line(&format!("install answered: {answer:?}"));
        if let Answer::Installed(Err(why)) = answer {
            tx.cancel_quit();
            finish(state, tx, &format!("install failed: {why}"));
            return;
        }
    }

    let view = service.snapshot().state.clone();
    let mut status = String::new();
    let _ = write!(status, "{view:?}");
    if status != state.status {
        state.log.line(&format!("updater: {status}"));
        state.status = status;
    }

    if service.take_handoff_quit() {
        state
            .log
            .line("handing off to the update helper and quitting");
        if service.relaunches() {
            tx.relaunch();
        } else {
            tx.quit();
        }
        return;
    }
    match view {
        View::Ready(version) if state.install.is_none() => {
            state.log.line(&format!("v{version} is staged; installing"));
            state.install = Some(service.install());
        }
        View::Error(why) => finish(state, tx, &format!("updater error: {why}")),
        View::UpToDate if state.check.is_none() => finish(state, tx, "up to date"),
        _ => {}
    }
}

/// Nothing left to do: say why, leave the window up for a moment, then quit.
fn finish(state: &mut State, tx: &mut Tx, outcome: &str) {
    state.log.line(&format!("done: {outcome}"));
    outcome.clone_into(&mut state.status);
    state.service = None;
    let _ = tx;
    later(&state.ui, LINGER, |_: &mut State, tx: &mut Tx| tx.quit());
}

/// Run `then` on the UI thread once `delay` has passed.
fn later(ui: &AppHandle<State>, delay: Duration, then: fn(&mut State, &mut Tx)) {
    let ui = ui.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        ui.update(then);
    });
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let theme = rune::tok::theme(true);
    col()
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .fill(theme.bg)
        .child(
            text(format!("{APP_NAME} {VERSION}"))
                .font(rune::tok::type_::TITLE)
                .color(theme.text),
        )
        .child(text(state.status.clone()).color(theme.text))
}

/// `--fetch <url>`: one GET through the updater's transport.
fn fetch(url: &str) -> std::process::ExitCode {
    let request = HttpRequest {
        url: url.to_owned(),
        headers: Vec::new(),
        timeout: Some(Duration::from_secs(30)),
    };
    let mut stderr = std::io::stderr();
    match UreqTransport::new().get(&request) {
        Ok(mut response) => {
            let bytes = std::io::copy(&mut response.body, &mut std::io::sink());
            let _ = writeln!(stderr, "{url}: status {}, body {bytes:?}", response.status);
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = writeln!(stderr, "{url}: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn main() -> std::process::ExitCode {
    // The updater relaunches this same binary as its install helper.
    rune_update::apply::run_if_asked(|| None);
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--fetch") {
        return fetch(&args.next().unwrap_or_default());
    }
    rune::handoff::Handoff::new().init();
    rune::set_app_id(BUNDLE_ID);

    let log = Log::open();
    log.line("launched");

    let app = App::new(AppSpec::<State>::without_init(APP_NAME, WINDOW, view));
    let handle = app.handle();
    let init_log = log.clone();
    let ready_log = log.clone();
    let ready_handle = handle.clone();
    app.init(move || {
        let service = start_service(&handle, &init_log);
        State {
            ui: handle,
            status: String::new(),
            log: init_log,
            service,
            check: None,
            install: None,
        }
    })
    .on_ready(move |_: &WindowHandle| {
        ready_log.line("first frame drawn");
        ready_handle.update(|state: &mut State, tx: &mut Tx| {
            if let Some(service) = state.service.as_mut() {
                state.check = Some(service.check());
                poll(state, tx);
            } else {
                finish(state, tx, "no updater");
            }
            later(&state.ui, WATCHDOG, |state: &mut State, tx: &mut Tx| {
                state.log.line("watchdog: still open, quitting");
                tx.quit();
            });
        });
    })
    .run();
    log.line("exited");
    std::process::ExitCode::SUCCESS
}
