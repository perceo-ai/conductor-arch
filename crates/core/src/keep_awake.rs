//! Keeping the Mac awake while agents work.
//!
//! The daemon holds one `caffeinate -i`, which stops idle sleep only: the
//! screen still turns off, and closing the lid still sleeps. The hold is tied
//! to the daemon's process, so macOS drops it if the daemon dies, and it also
//! ends by itself unless renewed, because an update in place keeps the process
//! number and would otherwise leave an old hold behind.
//!
//! [`KeepAwake::refresh`] is the whole of it: given the workspaces with an
//! agent mid-turn, it takes, renews or drops the hold. Who counts as mid-turn
//! is the daemon's `busy_agent_workspaces`, the same rule that holds back its
//! own updates.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::paths::AppPaths;

/// How long a hold lasts when nothing renews it.
const EXPIRES_AFTER: Duration = Duration::from_secs(5 * 60);
/// How old a hold gets before a fresh one replaces it.
const RENEW_AFTER: Duration = Duration::from_secs(4 * 60);
/// How long a reading of the battery stands.
const POWER_READ_EVERY: Duration = Duration::from_secs(60);
/// The backstop between looks when no event asks for one.
const LOOK_EVERY: Duration = Duration::from_secs(15);
/// The least time between looks, however many events arrive.
const LOOK_GAP: Duration = Duration::from_secs(1);
/// Below this much battery the hold is dropped...
const LOW_BATTERY: u8 = 10;
/// ...and it is not taken again until there is this much, so it does not
/// flicker around the edge.
const ENOUGH_BATTERY: u8 = 15;

/// Why the machine is, or is not, being kept awake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepAwakeReason {
    /// An agent is in the middle of a turn.
    Working,
    /// No agent is.
    Idle,
    LowBattery,
    /// Turned off in settings.
    Off,
    /// This system has no way to do it.
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepAwakeStatus {
    /// The setting.
    pub enabled: bool,
    /// Whether this system can be kept awake at all.
    pub supported: bool,
    /// Whether it is being kept awake now.
    pub held: bool,
    /// Since when, in seconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// The workspaces with an agent mid-turn.
    #[serde(default)]
    pub workspaces: Vec<String>,
    pub reason: KeepAwakeReason,
    /// The last battery reading. None when plugged in, or not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery_percent: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Power {
    plugged_in: bool,
    percent: Option<u8>,
}

/// Whether the battery is too low to hold, given whether it was before.
fn is_low(power: Option<Power>, was_low: bool) -> bool {
    match power {
        Some(Power {
            plugged_in: false,
            percent: Some(percent),
        }) => percent < LOW_BATTERY || (was_low && percent < ENOUGH_BATTERY),
        _ => false,
    }
}

/// The rule. The hold is wanted exactly when this is `Working`.
fn reason(supported: bool, enabled: bool, working: bool, low: bool) -> KeepAwakeReason {
    if !supported {
        KeepAwakeReason::Unsupported
    } else if !enabled {
        KeepAwakeReason::Off
    } else if !working {
        KeepAwakeReason::Idle
    } else if low {
        KeepAwakeReason::LowBattery
    } else {
        KeepAwakeReason::Working
    }
}

/// Read `pmset -g batt`.
fn parse_power(text: &str) -> Option<Power> {
    let plugged_in = text.contains("'AC Power'");
    let percent = text
        .split_whitespace()
        .find_map(|word| word.trim_end_matches(';').strip_suffix('%')?.parse().ok());
    (plugged_in || percent.is_some()).then_some(Power {
        plugged_in,
        percent,
    })
}

fn read_power() -> Option<Power> {
    let output = Command::new("/usr/bin/pmset")
        .args(["-g", "batt"])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    parse_power(&String::from_utf8_lossy(&output.stdout))
}

fn caffeinate() -> Command {
    let mut command = Command::new("/usr/bin/caffeinate");
    command
        .arg("-i")
        .args(["-t", &EXPIRES_AFTER.as_secs().to_string()])
        .args(["-w", &std::process::id().to_string()]);
    command
}

/// One running program that keeps the machine awake. Dropping it ends it and
/// waits for it, so none is left behind.
struct Hold(Child);

impl Hold {
    fn take(program: &mut Command) -> std::io::Result<Self> {
        let child = program
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(Self(child))
    }

    fn has_ended(&mut self) -> bool {
        !matches!(self.0.try_wait(), Ok(None))
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Default)]
struct Inner {
    hold: Option<(Hold, Instant)>,
    since: Option<u64>,
    working: BTreeSet<String>,
    power: Option<(Option<Power>, Instant)>,
    low: bool,
    /// The daemon is going away; nothing may be taken any more.
    closed: bool,
}

pub(crate) struct KeepAwake {
    setting: PathBuf,
    supported: bool,
    program: Box<dyn Fn() -> Command + Send + Sync>,
    power: Box<dyn Fn() -> Option<Power> + Send + Sync>,
    inner: Mutex<Inner>,
    asked: Mutex<bool>,
    ask: Condvar,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl KeepAwake {
    fn new(paths: &AppPaths) -> Self {
        Self {
            setting: setting_path(paths),
            // Tests of the daemon start agents of their own, which must not
            // keep the computer they run on awake.
            supported: cfg!(target_os = "macos") && !cfg!(test),
            program: Box::new(caffeinate),
            power: Box::new(read_power),
            inner: Mutex::default(),
            asked: Mutex::new(false),
            ask: Condvar::new(),
        }
    }

    /// Take, renew or drop the hold, for the workspaces with an agent
    /// mid-turn at `now`.
    pub(crate) fn refresh(&self, working: BTreeSet<String>, now: Instant) {
        let enabled = is_enabled(&self.setting);
        let wanted = self.supported && enabled && !working.is_empty();
        let due = |inner: &Inner| {
            let read = inner.power.as_ref();
            read.is_none_or(|(_, at)| now.duration_since(*at) >= POWER_READ_EVERY)
        };
        // Read outside the lock: it runs a program, and a reader of the
        // status should not wait for that.
        let power = (wanted && due(&lock(&self.inner))).then(|| (self.power)());

        let mut inner = lock(&self.inner);
        inner.working = working;
        if let Some(power) = power {
            inner.low = is_low(power, inner.low);
            inner.power = Some((power, now));
        }
        let why = reason(
            self.supported,
            enabled,
            !inner.working.is_empty(),
            inner.low,
        );
        if inner.closed || why != KeepAwakeReason::Working {
            inner.hold = None;
            inner.since = None;
            return;
        }
        let fresh = inner.hold.as_mut().is_some_and(|(hold, taken)| {
            !hold.has_ended() && now.duration_since(*taken) < RENEW_AFTER
        });
        if fresh {
            return;
        }
        match Hold::take(&mut (self.program)()) {
            // The old one goes only once the new one is there.
            Ok(hold) => {
                inner.hold = Some((hold, now));
                let started = SystemTime::now().duration_since(UNIX_EPOCH);
                let started = started.map_or(0, |since| since.as_secs());
                inner.since.get_or_insert(started);
            }
            Err(error) => {
                warn!(%error, "archcar could not keep this machine awake");
                if inner
                    .hold
                    .as_mut()
                    .is_some_and(|(hold, _)| hold.has_ended())
                {
                    inner.hold = None;
                    inner.since = None;
                }
            }
        }
    }

    pub(crate) fn status(&self) -> KeepAwakeStatus {
        let enabled = is_enabled(&self.setting);
        let inner = lock(&self.inner);
        let battery = inner.power.as_ref().and_then(|(power, _)| *power);
        KeepAwakeStatus {
            enabled,
            supported: self.supported,
            held: inner.hold.is_some(),
            since: inner.since,
            workspaces: inner.working.iter().cloned().collect(),
            reason: reason(
                self.supported,
                enabled,
                !inner.working.is_empty(),
                inner.low,
            ),
            battery_percent: battery
                .filter(|power| !power.plugged_in)
                .and_then(|power| power.percent),
        }
    }

    pub(crate) fn set_enabled(&self, enabled: bool) -> Result<()> {
        write_setting(&self.setting, enabled)
    }

    /// Drop the hold for good. An update in place replaces this process
    /// without ending it, so nothing else would.
    fn close(&self) {
        let mut inner = lock(&self.inner);
        inner.closed = true;
        inner.hold = None;
        inner.since = None;
    }

    fn poke(&self) {
        *lock(&self.asked) = true;
        self.ask.notify_all();
    }

    /// Wait until something asks for a look, or [`LOOK_EVERY`] passes.
    fn wait(&self) {
        let asked = lock(&self.asked);
        let (mut asked, _) = self
            .ask
            .wait_timeout_while(asked, LOOK_EVERY, |asked| !*asked)
            .unwrap_or_else(PoisonError::into_inner);
        *asked = false;
    }
}

/// The hold belongs to the process, so there is one for the process.
static KEEP_AWAKE: OnceLock<Arc<KeepAwake>> = OnceLock::new();

pub(crate) fn shared() -> Arc<KeepAwake> {
    let made = || Arc::new(KeepAwake::new(&AppPaths::from_env()));
    Arc::clone(KEEP_AWAKE.get_or_init(made))
}

/// Watch for agents starting and finishing turns until [`stop`].
pub(crate) fn watch(working: impl Fn() -> BTreeSet<String> + Send + 'static) {
    let keep_awake = shared();
    std::thread::spawn(move || {
        while !lock(&keep_awake.inner).closed {
            keep_awake.refresh(working(), Instant::now());
            // A streaming agent sends events far faster than this matters.
            std::thread::sleep(LOOK_GAP);
            keep_awake.wait();
        }
    });
}

/// Something happened that may have started or ended a turn.
pub(crate) fn poke() {
    if let Some(keep_awake) = KEEP_AWAKE.get() {
        keep_awake.poke();
    }
}

/// The daemon is stopping, or about to become its updated self.
pub(crate) fn stop() {
    if let Some(keep_awake) = KEEP_AWAKE.get() {
        keep_awake.close();
        keep_awake.poke();
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Setting {
    enabled: bool,
}

/// Beside the automatic-update switch: one per machine, not per client.
fn setting_path(paths: &AppPaths) -> PathBuf {
    paths.state_dir.join("keep-awake.json")
}

/// On unless someone turned it off.
fn is_enabled(setting: &Path) -> bool {
    std::fs::read_to_string(setting)
        .ok()
        .and_then(|raw| serde_json::from_str::<Setting>(&raw).ok())
        .is_none_or(|setting| setting.enabled)
}

fn write_setting(setting: &Path, enabled: bool) -> Result<()> {
    if let Some(parent) = setting.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(setting, serde_json::to_string(&Setting { enabled })?)
        .with_context(|| format!("write {}", setting.display()))
}

#[cfg(test)]
#[path = "keep_awake/tests.rs"]
mod tests;
