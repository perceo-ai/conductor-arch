use std::fs;
#[cfg(unix)]
use std::time::Duration;

use anyhow::{Context, Result};
#[cfg(unix)]
use archductor_core::archcar::handoff;
#[cfg(unix)]
use archductor_core::archcar::server::wait_for_endpoint_release;
use archductor_core::archcar::server::{reconcile_managed_sessions_on_startup, ArchcarServer};
use archductor_core::log_rotation::{self, RotatingLogFile};
use archductor_core::paths::AppPaths;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::Layer;

fn main() -> Result<()> {
    // archcar takes no arguments and pulls in no argument parser, but the one
    // question worth asking a daemon from the outside is which build it is:
    // a client talking to a stale remote daemon otherwise fails in ways that
    // look like bugs. Hand-matched so this stays a zero-dependency check.
    if std::env::args()
        .skip(1)
        .any(|arg| arg == "--version" || arg == "-V")
    {
        // The release version, not CARGO_PKG_VERSION (which is never bumped):
        // self-update compares this against the running daemon.
        println!(
            "archcar {}",
            archductor_core::update_check::current_version()
        );
        return Ok(());
    }
    // First, before anything opens a file: launchd hands user agents a soft
    // limit of 256 open files, which a daemon running many agents exhausts.
    let fd_limit = archductor_core::fd_limit::raise_for_daemon();
    let paths = AppPaths::from_env();
    let _log_guard = init_logger(&paths)?;
    log_fd_limit(fd_limit);
    #[cfg(unix)]
    wait_for_endpoint_if_service_managed(&paths);
    reconcile_managed_sessions_on_startup(&paths)?;
    let server = ArchcarServer::bind(paths)?;
    archductor_core::mcp::spawn_archductor_mcp_repair();
    server.serve()
}

/// Started by launchd or systemd while some other daemon already serves the
/// endpoint (typically one a client spawned while this service was
/// restarting): wait for it to go away instead of exiting into a restart loop.
/// Before session reconciliation, so this daemon does not touch the sessions
/// the live one is running. Unix only: Windows' scheduled task is not a
/// service manager that restarts archcar on its own.
#[cfg(unix)]
fn wait_for_endpoint_if_service_managed(paths: &AppPaths) {
    // An in-place restart hands over its own listener; that is not a rival.
    if std::env::var_os(handoff::LOCAL_FD_ENV).is_some()
        || !archductor_core::service::started_by_service_manager()
    {
        return;
    }
    let endpoint = paths.archcar_endpoint_path();
    wait_for_endpoint_release(&endpoint, Duration::from_secs(5), || {
        let message = format!(
            "archcar endpoint {} is already served by another archcar daemon that this service \
             did not start (likely one a client spawned while the service was restarting). \
             Waiting for it to exit, then this service takes over. To hand over now, stop that \
             daemon (`pgrep -fl archcar` lists it).",
            endpoint.display()
        );
        // stderr is the service log (archcar.service.log); the tracing file
        // is archcar.log. Both, once.
        eprintln!("{message}");
        tracing::warn!(endpoint = %endpoint.display(), "{message}");
    });
}

/// `ARCHDUCTOR_LOG_MAX_BYTES` overrides the rotation size, for a run that
/// needs a longer history (or a test that wants a short one). A value that is
/// not a positive number reads as "use the default".
fn log_max_bytes() -> u64 {
    std::env::var("ARCHDUCTOR_LOG_MAX_BYTES")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|bytes| *bytes > 0)
        .unwrap_or(log_rotation::DEFAULT_MAX_BYTES)
}

fn log_fd_limit(outcome: archductor_core::fd_limit::FdLimitOutcome) {
    use archductor_core::fd_limit::FdLimitOutcome;
    match outcome {
        FdLimitOutcome::Raised { from, to } => {
            tracing::info!(from = ?from, to, "archcar raised the open-file soft limit");
        }
        FdLimitOutcome::Unchanged { soft } => {
            tracing::info!(soft = ?soft, "archcar open-file soft limit already sufficient");
        }
        // `raise_for_daemon` already told stderr; this is the tracing log.
        FdLimitOutcome::Failed { soft } => {
            tracing::warn!("{}", archductor_core::fd_limit::failed_message(soft));
        }
    }
}

fn init_logger(paths: &AppPaths) -> Result<WorkerGuard> {
    fs::create_dir_all(&paths.logs_dir)
        .with_context(|| format!("create archcar logs dir {}", paths.logs_dir.display()))?;
    let log_path = paths.logs_dir.join("archcar.log");
    // Size-capped: a daemon that had run for months grew this file to 1.6 GB.
    // The live path is unchanged, so anything pointing at `archcar.log` (the
    // docs, `archductor doctor`, a bug report) still finds the current log.
    let log_file = RotatingLogFile::open(&log_path, log_max_bytes(), log_rotation::DEFAULT_KEEP)
        .with_context(|| format!("open archcar log {}", log_path.display()))?;
    let (writer, guard) = tracing_appender::non_blocking(log_file);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::builder()
            .with_default_directive(LevelFilter::INFO.into())
            .from_env_lossy()
    });
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_filter(filter);
    tracing_subscriber::registry().with(layer).try_init()?;
    // `pid` stays first: scripts read it here to stop the daemon they started
    // (scripts/stop-dev-archcar.sh, scripts/rune-update-proof.sh).
    tracing::info!(pid = std::process::id(), log_path = %log_path.display(), "archcar logger initialized");
    Ok(guard)
}
