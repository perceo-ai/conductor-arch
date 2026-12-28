//! Usage: how much of each agent's plan the connected machine has used.
//!
//! The machine reads the sign-in each agent's own tool already stored and
//! asks that agent's account service, so this answers what `/usage` answers
//! inside an agent, without opening a session to ask. An agent that is
//! signed out, or signed in a way that has no plan limits, says so instead
//! of showing an empty bar.

mod view;

#[cfg(test)]
pub(super) mod tests;

use std::time::{SystemTime, UNIX_EPOCH};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::provider_usage::{ProviderUsageReport, UsageMeter};
use rune::El;

use super::fetched::Fetched;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::host_setup::usage as copy;
use crate::ui::Ui;

/// Whether an agent's usage could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Not signed in on that machine.
    Unauthenticated,
    /// Signed in a way that has no plan limits to report.
    Unsupported,
    Error,
    /// A status a newer daemon sends and this build does not know.
    Unknown,
}

impl Status {
    fn decode(status: &str) -> Self {
        match status {
            "ok" => Self::Ok,
            "unauthenticated" => Self::Unauthenticated,
            "unsupported" => Self::Unsupported,
            "error" => Self::Error,
            _ => Self::Unknown,
        }
    }
}

/// How close a meter is to its limit, as the machine judges it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Normal,
    Warning,
    Critical,
    /// A level this build does not know; drawn as normal.
    Unknown,
}

impl Severity {
    fn decode(severity: &str) -> Self {
        match severity {
            "normal" => Self::Normal,
            "warning" => Self::Warning,
            "critical" => Self::Critical,
            _ => Self::Unknown,
        }
    }
}

/// One limit window of one plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meter {
    pub label: String,
    /// 0 to 100. Clamped where it arrives, so a bar never overflows.
    pub percent_used: u8,
    pub detail: Option<String>,
    /// When the window starts again, in seconds since 1970.
    pub resets_at: Option<i64>,
    pub severity: Severity,
}

impl Meter {
    fn decode(meter: UsageMeter) -> Self {
        Self {
            label: meter.label,
            percent_used: u8::try_from(meter.percent_used.clamp(0, 100)).unwrap_or(100),
            detail: meter.detail,
            resets_at: meter.resets_at,
            severity: Severity::decode(&meter.severity),
        }
    }
}

/// One agent's plan usage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub key: String,
    pub name: String,
    pub status: Status,
    pub plan: Option<String>,
    pub account: Option<String>,
    pub message: Option<String>,
    pub meters: Vec<Meter>,
    pub manage_url: Option<String>,
}

impl Provider {
    fn decode(report: ProviderUsageReport) -> Self {
        Self {
            key: report.provider_key,
            name: report.display_name,
            status: Status::decode(&report.status),
            plan: report.plan,
            account: report.account,
            message: report.message,
            meters: report.meters.into_iter().map(Meter::decode).collect(),
            manage_url: report.manage_url,
        }
    }

    /// The meter nearest its limit.
    #[must_use]
    pub fn worst(&self) -> Option<&Meter> {
        self.meters.iter().max_by_key(|meter| meter.percent_used)
    }

    /// The one line a glance should answer: is there room left?
    #[must_use]
    pub fn headline(&self) -> String {
        let fallback = |text: &str| self.message.clone().unwrap_or_else(|| text.to_owned());
        if self.status != Status::Ok {
            return fallback(copy::NO_USAGE);
        }
        let Some(worst) = self.worst() else {
            return fallback(copy::NO_WINDOW);
        };
        let left = i64::from(100 - worst.percent_used);
        match worst.percent_used {
            100.. => copy::out_of_room(&worst.label),
            80..100 => copy::left(left, &worst.label),
            _ => copy::on_track(left, &worst.label),
        }
    }
}

/// When a limit window starts again, in words, seen from `now` (seconds
/// since 1970). Relative, so it reads the same in every time zone.
#[must_use]
pub fn reset_text(resets_at: i64, now: i64) -> String {
    let remaining = resets_at.saturating_sub(now);
    if remaining <= 0 {
        copy::RESETTING_NOW.to_owned()
    } else {
        copy::resets_in(remaining)
    }
}

#[derive(Default)]
pub struct State {
    pub report: Fetched<Vec<Provider>>,
    /// This computer's clock when the last answer arrived, in seconds since
    /// 1970. Reset times are worded from it, so what is on screen is as old
    /// as the numbers beside it and no older.
    pub now: i64,
}

/// How old the limits may be when a card that shows them opens, in seconds.
const STALE_AFTER: i64 = 3 * 60;

/// Seconds since 1970 on this computer's clock.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_secs()).ok())
        .unwrap_or(0)
}

/// Show what the machine last collected.
pub fn load(app: &mut AppState) {
    read(app, false);
}

/// Read again if the last read was more than a few minutes ago. A read that
/// failed counts too, so this may be called on every frame.
pub fn load_if_stale(app: &mut AppState) {
    if now() - app.screens.host_setup.usage.now > STALE_AFTER {
        load(app);
    }
}

/// The one Refresh: have the machine ask each agent's service again.
pub fn refresh(app: &mut AppState) {
    read(app, true);
}

fn read(app: &mut AppState, refresh: bool) {
    if !app.screens.host_setup.usage.report.begin() {
        return;
    }
    app.daemon.request(
        ArchcarRequest::GetProviderUsage { refresh },
        |app, outcome| {
            let state = &mut app.screens.host_setup.usage;
            state.now = now();
            state.report.finish(outcome.and_then(|response| {
                expect_response!(
                    response,
                    ArchcarResponse::ProviderUsage { providers, .. } => providers
                        .into_iter()
                        .map(Provider::decode)
                        .collect()
                )
            }));
        },
    );
}

/// The plan of the agent `key`, as last read, and when that was.
#[must_use]
pub fn of<'a>(app: &'a AppState, key: &str) -> Option<(&'a Provider, i64)> {
    let state = &app.screens.host_setup.usage;
    let plan = state.report.value()?.iter().find(|plan| plan.key == key)?;
    Some((plan, state.now))
}

/// The usage card.
pub fn view(app: &AppState, ui: &mut Ui) -> El {
    view::card(app, ui)
}
