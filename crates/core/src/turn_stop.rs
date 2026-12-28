//! Why an agent's turn stopped, when the provider refused to go on.
//!
//! A turn that fails can fail for reasons that need opposite reactions: a plan
//! limit passes by itself at a known time, a spend cap or a lost sign-in needs
//! the person, and a short rate limit is the provider CLI's own to retry. This
//! module sorts them from the provider's machine-readable fields only, never
//! from the wording of a message.
//!
//! Anything not recognised is [`TurnStopCause::Unclear`]. Whatever acts on a
//! stop must treat that as "do nothing". For every stop the *shape* of what the
//! provider sent is kept (field names, codes, numbers; no text), so shapes we
//! have not met yet can be added here later.

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::archcar::protocol::ArchcarInputKind;
use crate::workspace::{timestamp, SessionKind, WorkspaceStore};

/// Cleared stops kept for their shapes. The current ones are always kept.
const KEPT_CLEARED_STOPS: i64 = 200;
/// How far this machine's local time is ahead of UTC at `at` (epoch seconds),
/// in seconds. SQLite knows the time zone rules, so no other library is needed.
pub fn local_utc_offset(at: i64) -> Option<i64> {
    let conn = rusqlite::Connection::open_in_memory().ok()?;
    conn.query_row(
        "SELECT CAST(strftime('%s', ?1, 'unixepoch', 'localtime') AS INTEGER) - ?1",
        [at],
        |row| row.get(0),
    )
    .ok()
}

/// How long after a limit's reset the messages behind it wait. The provider's
/// clock and ours need not agree.
const RESET_GRACE_SECONDS: i64 = 60;
/// How late waiting messages may still go out by themselves, for a machine that
/// slept through the reset. Later than this they wait for the person.
const LATEST_RELEASE_SECONDS: i64 = 12 * 60 * 60;
/// How long a refusal after the reset, which names no new time, keeps the
/// provider's other chats from trying.
const REFUSED_AGAIN_SECONDS: i64 = 60 * 60;
/// How long a refused turn may take to end or go on before its message goes
/// back to the queue. Claude's own end of the turn normally follows at once.
const REFUSED_TURN_ENDS_SECONDS: i64 = 10;
/// A chat cut off again this soon after the person resumed it may be what ends
/// the agent or the daemon, so resuming all chats leaves it out.
const CUT_OFF_AGAIN_SECONDS: i64 = 10 * 60;
/// What the agent is told when the person accepts the offer to continue. The
/// refused message is already in the provider's own history. A row in the queue
/// with this text is how an accepted offer is recognised.
pub const CONTINUE_INPUT: &str =
    "Your last turn was stopped before it finished. Continue where you left off.";
/// Shapes kept per stop: a provider may describe one stop in several messages.
const MAX_SHAPES: usize = 4;
const MAX_SHAPE_DEPTH: usize = 5;
const MAX_SHAPE_FIELDS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnStopCause {
    /// A plan window is used up. It opens again by itself.
    UsageLimit,
    /// Credits or a spending limit ran out. Waiting does not help.
    SpendCap,
    /// The provider no longer accepts this sign-in.
    SignIn,
    /// Too many requests just now. The provider CLI retries these itself.
    RateLimit,
    /// The agent or the daemon ended in the middle of the turn. Nobody refused
    /// anything, so it can go on whenever the person says so.
    Interrupted,
    /// Not recognised. Never act on it automatically.
    #[serde(other)]
    Unclear,
}

impl TurnStopCause {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UsageLimit => "usage_limit",
            Self::SpendCap => "spend_cap",
            Self::SignIn => "sign_in",
            Self::RateLimit => "rate_limit",
            Self::Interrupted => "interrupted",
            Self::Unclear => "unclear",
        }
    }

    /// An unknown word (a row a newer daemon wrote) is unclear, not an error.
    fn from_stored(value: &str) -> Self {
        match value {
            "usage_limit" => Self::UsageLimit,
            "spend_cap" => Self::SpendCap,
            "sign_in" => Self::SignIn,
            "rate_limit" => Self::RateLimit,
            "interrupted" => Self::Interrupted,
            _ => Self::Unclear,
        }
    }
}

/// What one provider message, or a few about the same stop, said.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnStop {
    pub cause: TurnStopCause,
    /// The plan window, as the provider names it (`five_hour`, `seven_day`).
    pub window: Option<String>,
    /// Epoch seconds when the window opens again, when the provider said.
    pub resets_at: Option<i64>,
    /// Redacted copies of the messages; see [`redacted_shape`].
    pub shapes: Vec<Value>,
    /// The turn was refused before the agent did anything, so its message can
    /// be sent again without repeating work. Not stored.
    pub nothing_done: bool,
    /// The agent had done nothing so far, but the refusal came alone: the turn
    /// may still go on. Not stored.
    pub not_begun: bool,
}

impl TurnStop {
    fn new(cause: TurnStopCause, message: &Value) -> Self {
        Self {
            cause,
            window: None,
            resets_at: None,
            shapes: vec![redacted_shape(message)],
            nothing_done: false,
            not_begun: false,
        }
    }

    pub fn is_usage_limit(&self) -> bool {
        self.cause == TurnStopCause::UsageLimit
    }

    /// Add what a later message about this same stop said. The caller has made
    /// sure that it is about the same one and names no other reason.
    #[must_use]
    pub fn confirmed_by(mut self, later: Self) -> Self {
        self.shapes.extend(later.shapes);
        self.shapes.truncate(MAX_SHAPES);
        self
    }
}

/// A stop as it is stored for a chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatStop {
    pub id: i64,
    pub thread_id: i64,
    pub workspace: String,
    pub chat_title: String,
    pub provider: String,
    pub cause: TurnStopCause,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    /// Epoch seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    /// Epoch seconds.
    pub stopped_at: i64,
    /// Epoch seconds at which the chat went on. `None` while it is stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared_at: Option<i64>,
    /// Messages in the chat's queue.
    #[serde(default)]
    pub waiting_messages: i64,
    /// Whether those messages are held back because of this stop.
    #[serde(default)]
    pub holds_queue: bool,
    /// Epoch seconds at which those messages go out by themselves, when they do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sends_at: Option<i64>,
    /// The person stopped the chat, so nothing goes out until they send.
    #[serde(default)]
    pub parked: bool,
    /// The person accepted the offer to continue, and it has not happened yet.
    #[serde(default)]
    pub continuing: bool,
    /// Whether to offer continuing now: a recognised limit stopped the chat,
    /// and nothing will continue it unless the person says so.
    #[serde(default)]
    pub can_continue: bool,
    /// Epoch seconds at which the chat would continue if the person said so
    /// now; absent when it would at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues_at: Option<i64>,
    /// The turn was cut off within ten minutes of the person resuming the chat.
    /// Resuming all chats leaves it out; it can still be continued by itself.
    #[serde(default)]
    pub cut_off_again: bool,
    #[serde(default)]
    pub shapes: Vec<Value>,
}

impl ChatStop {
    /// Which limit was reached, such as "5-hour usage limit".
    pub fn limit_name(&self) -> &'static str {
        match self.window.as_deref() {
            Some("five_hour") => "5-hour usage limit",
            Some("seven_day") => "Weekly usage limit",
            Some("seven_day_opus") => "Weekly Opus usage limit",
            Some("seven_day_sonnet") => "Weekly Sonnet usage limit",
            _ => "Usage limit",
        }
    }

    /// What happens to the messages held back, if there are any.
    pub fn describe_waiting(&self, now: i64) -> Option<String> {
        if !self.holds_queue || self.waiting_messages == 0 {
            return None;
        }
        let one = self.waiting_messages == 1;
        let messages = if one {
            "1 message waits".to_owned()
        } else {
            format!("{} messages wait", self.waiting_messages)
        };
        let Some(sends_at) = self.sends_at else {
            return Some(format!("{messages} until you send another"));
        };
        // The chat's own reset is in the sentence before this one. A later
        // time, for a limit another chat ran into, has to be said.
        let later = self.resets_at.map_or(0, |at| at + RESET_GRACE_SECONDS) < sends_at;
        let when = (later && sends_at > now).then(|| format!(" in {}", span(sends_at - now)));
        if self.continuing {
            let when = when.unwrap_or_else(|| " after the reset".to_owned());
            return Some(format!("continues by itself{when}"));
        }
        let itself = if one { "itself" } else { "themselves" };
        let when = when.unwrap_or_default();
        Some(format!("{messages} and will be sent by {itself}{when}"))
    }

    /// One sentence for a person, relative to `now` (epoch seconds).
    pub fn describe(&self, now: i64) -> String {
        match self.cause {
            TurnStopCause::UsageLimit => {
                let limit = self.limit_name();
                match self.resets_at {
                    Some(at) if at > now => {
                        format!("{limit} reached; resets in {}", span(at - now))
                    }
                    Some(_) => format!("{limit} reached; it has reset since"),
                    None => format!("{limit} reached; the reset time is not known"),
                }
            }
            TurnStopCause::SpendCap => {
                "Credits or spending limit used up; this does not reset by waiting".to_owned()
            }
            TurnStopCause::SignIn => "The agent is signed out; sign in again".to_owned(),
            TurnStopCause::RateLimit => "Too many requests in a short time".to_owned(),
            TurnStopCause::Interrupted if self.cut_off_again => {
                "The agent was cut off again soon after it was resumed".to_owned()
            }
            TurnStopCause::Interrupted => {
                "The agent was cut off before it finished its turn".to_owned()
            }
            TurnStopCause::Unclear => "The turn failed for a reason not recognised".to_owned(),
        }
    }
}

/// "2d 3h", "4h 10m", "12m"; rounded up, so it never promises too early.
fn span(seconds: i64) -> String {
    let minutes = (seconds + 59) / 60;
    let (days, hours, rest) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{rest}m"),
        (0, _) => format!("{hours}h {rest}m"),
        _ => format!("{days}d {hours}h"),
    }
}

// ---- Claude Code ---------------------------------------------------------

/// Sort a `rate_limit_event` that refused the request.
pub fn claude_refusal(event: &Value) -> TurnStop {
    let mut stop = TurnStop::new(TurnStopCause::Unclear, event);
    let Some(info) = event.get("rate_limit_info") else {
        return stop;
    };
    // `isUsingOverage` says the request was served from credits, which
    // contradicts a refusal: something here is not what we think it is.
    if text(info, "status") != Some("rejected")
        || info.get("isUsingOverage").and_then(Value::as_bool) == Some(true)
    {
        return stop;
    }
    match text(info, "rateLimitType") {
        Some(window @ ("five_hour" | "seven_day" | "seven_day_opus" | "seven_day_sonnet")) => {
            stop.cause = TurnStopCause::UsageLimit;
            stop.window = Some(window.to_owned());
            stop.resets_at = info.get("resetsAt").and_then(epoch_seconds);
        }
        Some("overage") => stop.cause = TurnStopCause::SpendCap,
        _ => {}
    }
    stop
}

pub fn claude_result_is_429(result: &Value) -> bool {
    claude_http_status(result) == Some(429)
}

fn claude_http_status(result: &Value) -> Option<u64> {
    result
        .get("api_error_status")
        .or_else(|| result.get("error_status"))
        .and_then(Value::as_u64)
}

/// Sort a `result` that failed. A 429 on its own stays unclear: Claude uses it
/// for plan limits and short rate limits alike.
pub fn claude_failed_result(result: &Value) -> TurnStop {
    let cause = match (text(result, "error"), claude_http_status(result)) {
        (Some("authentication_failed"), _) | (_, Some(401)) => TurnStopCause::SignIn,
        (Some("billing_error"), _) => TurnStopCause::SpendCap,
        _ => TurnStopCause::Unclear,
    };
    TurnStop::new(cause, result)
}

// ---- Codex app server ----------------------------------------------------

#[derive(Debug, PartialEq)]
pub enum CodexStopSignal {
    /// A turn began, so whatever stopped the chat before is over.
    TurnStarted,
    Stopped(TurnStop),
}

/// Follows one Codex session. Codex says *that* a limit was hit in the turn's
/// error, and *when* it resets in separate account notifications, so the
/// latest of those has to be remembered.
#[derive(Debug, Default)]
pub struct CodexStopTracker {
    limits: Map<String, Value>,
    reported: Option<TurnStop>,
    /// The turn got further than taking in its message.
    worked: bool,
}

impl CodexStopTracker {
    /// `own_thread` is the chat's Codex thread. Sub-agents report over the same
    /// connection under threads of their own, and theirs is not the chat's stop.
    pub fn observe(
        &mut self,
        message: &Value,
        own_thread: Option<&str>,
    ) -> Option<CodexStopSignal> {
        let params = message.get("params")?;
        if let (Some(thread), Some(own)) = (text(params, "threadId"), own_thread) {
            if thread != own {
                return None;
            }
        }
        match text(message, "method")? {
            "account/rateLimits/updated" => {
                if let Some(limits) = params.get("rateLimits").and_then(Value::as_object) {
                    // Updates are sparse: a null is "not said", not "gone".
                    for (key, value) in limits.iter().filter(|(_, value)| !value.is_null()) {
                        self.limits.insert(key.clone(), value.clone());
                    }
                }
                None
            }
            "turn/started" => {
                self.reported = None;
                self.worked = false;
                Some(CodexStopSignal::TurnStarted)
            }
            "error" => {
                if params.get("willRetry").and_then(Value::as_bool) != Some(true) {
                    self.reported = Some(self.sort(params.get("error"), message));
                }
                None
            }
            "turn/completed" => {
                let reported = self.reported.take();
                let nothing_done = !std::mem::take(&mut self.worked);
                let turn = params.get("turn")?;
                if text(turn, "status") != Some("failed") {
                    return None;
                }
                let stop = self.sort(turn.get("error"), message);
                // The turn's own error counts; the one before it fills in when
                // the turn names no reason.
                let names_a_reason = turn
                    .pointer("/error/codexErrorInfo")
                    .is_some_and(|info| !info.is_null());
                let stop = match reported {
                    Some(reported) if !names_a_reason => reported.confirmed_by(stop),
                    _ => stop,
                };
                Some(CodexStopSignal::Stopped(TurnStop {
                    nothing_done,
                    ..stop
                }))
            }
            method if method.starts_with("item/") => {
                let kind = params.get("item").and_then(|item| text(item, "type"));
                self.worked |= kind != Some("userMessage");
                None
            }
            _ => None,
        }
    }

    /// A turn Codex refused to start, answered as a JSON-RPC error.
    pub fn refused_start(&self, response: &Value) -> TurnStop {
        TurnStop {
            nothing_done: true,
            ..self.sort(response.pointer("/error/data"), response)
        }
    }

    fn sort(&self, error: Option<&Value>, message: &Value) -> TurnStop {
        let mut stop = TurnStop::new(TurnStopCause::Unclear, message);
        match error.and_then(|error| text(error, "codexErrorInfo")) {
            Some("usageLimitExceeded") => {
                stop.shapes.push(redacted_shape(&serde_json::json!({
                    "type": "last_known_limits",
                    "rateLimits": self.limits,
                })));
                if self.spending_stopped() {
                    stop.cause = TurnStopCause::SpendCap;
                } else {
                    stop.cause = TurnStopCause::UsageLimit;
                    if let Some((window, resets_at)) = self.used_up_window() {
                        stop.window = window;
                        stop.resets_at = Some(resets_at);
                    }
                }
            }
            Some("sessionBudgetExceeded") => stop.cause = TurnStopCause::SpendCap,
            Some("rateLimitExceeded") => stop.cause = TurnStopCause::RateLimit,
            Some("unauthorized") => stop.cause = TurnStopCause::SignIn,
            _ => {}
        }
        stop
    }

    fn spending_stopped(&self) -> bool {
        self.limits.get("spendControlReached") == Some(&Value::Bool(true))
            || self
                .limits
                .get("rateLimitReachedType")
                .and_then(Value::as_str)
                .is_some_and(|reached| reached != "rate_limit_reached")
    }

    /// The used-up window that opens last: the chat cannot go on before it.
    fn used_up_window(&self) -> Option<(Option<String>, i64)> {
        ["primary", "secondary"]
            .into_iter()
            .filter_map(|key| self.limits.get(key))
            .filter(|window| {
                window
                    .get("usedPercent")
                    .and_then(Value::as_f64)
                    .is_some_and(|used| used >= 100.0)
            })
            .filter_map(|window| {
                let resets_at = window.get("resetsAt").and_then(epoch_seconds)?;
                let name = match window.get("windowDurationMins").and_then(Value::as_i64) {
                    Some(300) => Some("five_hour".to_owned()),
                    Some(10_080) => Some("seven_day".to_owned()),
                    Some(minutes) => Some(format!("{minutes}_minutes")),
                    None => None,
                };
                Some((name, resets_at))
            })
            .max_by_key(|(_, resets_at)| *resets_at)
    }
}

// ---- Shared helpers ------------------------------------------------------

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// A time in epoch seconds. Anything outside 2001..2286 is some other unit.
fn epoch_seconds(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .filter(|at| (1_000_000_000..10_000_000_000).contains(at))
}

/// String fields whose value is a code. Every other string is replaced.
const CODE_FIELDS: [&str; 13] = [
    "type",
    "subtype",
    "status",
    "error",
    "rateLimitType",
    "overageStatus",
    "overageDisabledReason",
    "codexErrorInfo",
    "rateLimitReachedType",
    "planType",
    "stop_reason",
    "terminal_reason",
    "limitId",
];

/// The provider's message without its text: field names, booleans, numbers and
/// known code fields stay; every other string becomes `"<text>"`.
pub fn redacted_shape(message: &Value) -> Value {
    redact(None, message, 0)
}

fn redact(field: Option<&str>, value: &Value, depth: usize) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(text) => {
            let known = match field {
                // The one code with slashes: `account/rateLimits/updated`.
                Some("method") => is_code(&text.replace('/', "_")),
                Some(field) => CODE_FIELDS.contains(&field) && is_code(text),
                None => false,
            };
            Value::from(if known { text.as_str() } else { "<text>" })
        }
        Value::Array(items) => Value::from(format!("<list of {}>", items.len())),
        Value::Object(_) if depth >= MAX_SHAPE_DEPTH => Value::from("<object>"),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                // A key that is not a plain word may be data (a path, a name).
                .filter(|(key, _)| is_code(key))
                .take(MAX_SHAPE_FIELDS)
                .map(|(key, value)| (key.clone(), redact(Some(key), value, depth + 1)))
                .collect(),
        ),
    }
}

fn is_code(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

// ---- Storage -------------------------------------------------------------

/// The last column is `cut_off_again`. In the stop's own row, a time of resuming
/// that is not before the stop is about this stop, not an earlier one.
const COLUMNS: &str = "s.id, s.thread_id, w.name, t.title, s.provider, s.cause, s.limit_window, \
     s.resets_at, s.stopped_at, s.cleared_at, s.shapes_json, \
     (SELECT COUNT(*) FROM chat_queued_inputs q WHERE q.thread_id = s.thread_id), \
     s.cause = 'usage_limit' AND s.cleared_at IS NULL \
       AND (s.released_at IS NULL OR s.parked_at IS NOT NULL), \
     s.cause = 'usage_limit' AND s.parked_at IS NOT NULL, \
     s.cleared_at IS NULL AND EXISTS (SELECT 1 FROM chat_queued_inputs q \
       WHERE q.thread_id = s.thread_id AND q.input = ?1), \
     s.cause IN ('usage_limit', 'interrupted') AND t.archived_at IS NULL \
       AND w.status = 'active', \
     s.cause = 'interrupted' AND EXISTS (SELECT 1 FROM turn_stops r \
       WHERE r.thread_id = s.thread_id AND r.resumed_at >= s.stopped_at - ?2 \
       AND r.resumed_at < s.stopped_at + (r.id <> s.id))";

/// Whether the messages behind a row of `turn_stops` go out by themselves: they
/// are held, and the person did not stop the chat or accepted the offer since.
/// `?1` is [`CONTINUE_INPUT`].
const WAITS: &str = "cleared_at IS NULL AND CASE WHEN parked_at IS NULL THEN released_at IS NULL \
     ELSE EXISTS (SELECT 1 FROM chat_queued_inputs q \
       WHERE q.thread_id = turn_stops.thread_id AND q.input = ?1) END";

/// A usage limit as [`sends_at`] looks at it, current or past.
struct LimitStop {
    id: i64,
    thread_id: i64,
    provider: String,
    window: Option<String>,
    resets_at: Option<i64>,
    stopped_at: i64,
    cleared: bool,
    /// Its messages wait, and the person did not stop the chat.
    waits: bool,
}

impl LimitStop {
    /// The provider's reset time, unless it had passed when it refused.
    fn reset(&self) -> Option<i64> {
        self.resets_at.filter(|at| *at > self.stopped_at)
    }

    /// Whether running into `self` tells that `other` is refused as well. All
    /// limits count for the whole account, except those of a single model.
    fn holds(&self, other: &Self) -> bool {
        self.provider == other.provider
            && (self.window == other.window
                || !matches!(
                    self.window.as_deref(),
                    Some("seven_day_opus" | "seven_day_sonnet")
                ))
    }
}

/// When the messages behind `stop` go out by themselves; `None` when they wait
/// for the person: the chat was stopped, no usable reset time is known, or it
/// was more than twelve hours ago.
///
/// `limits` are all known ones. A chat waits for each limit of its provider
/// that others ran into before its own wait was over: until that limit resets,
/// or for an hour when the provider refused after the reset and named no time.
fn sends_at(stop: &LimitStop, limits: &[LimitStop], now: i64) -> Option<i64> {
    stop.waits.then(|| opens_at(stop, limits, now)).flatten()
}

/// The same, whether or not the person stopped the chat.
fn opens_at(stop: &LimitStop, limits: &[LimitStop], now: i64) -> Option<i64> {
    let own = stop.reset()?;
    let at = limits
        .iter()
        .filter(|other| other.id != stop.id && other.holds(stop))
        .filter(|other| other.stopped_at <= own + LATEST_RELEASE_SECONDS)
        .filter_map(|other| match other.reset() {
            // That chat has gone on: its limit holds nobody any more, but if it
            // lasted until its reset, the wait was that long.
            Some(reset) if other.cleared => (reset <= now).then_some(reset + RESET_GRACE_SECONDS),
            Some(reset) => Some(reset + RESET_GRACE_SECONDS),
            None => (!other.cleared && other.stopped_at >= own)
                .then_some(other.stopped_at + REFUSED_AGAIN_SECONDS),
        })
        .fold(own + RESET_GRACE_SECONDS, i64::max);
    (now <= at - RESET_GRACE_SECONDS + LATEST_RELEASE_SECONDS).then_some(at)
}

fn row_to_chat_stop(row: &Row<'_>) -> rusqlite::Result<ChatStop> {
    Ok(ChatStop {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        workspace: row.get(2)?,
        chat_title: row.get(3)?,
        provider: row.get(4)?,
        cause: TurnStopCause::from_stored(&row.get::<_, String>(5)?),
        window: row.get(6)?,
        resets_at: row.get(7)?,
        stopped_at: row.get(8)?,
        cleared_at: row.get(9)?,
        shapes: serde_json::from_str(&row.get::<_, String>(10)?).unwrap_or_default(),
        waiting_messages: row.get(11)?,
        holds_queue: row.get(12)?,
        parked: row.get(13)?,
        sends_at: None,
        continuing: row.get(14)?,
        can_continue: row.get(15)?,
        continues_at: None,
        cut_off_again: row.get(16)?,
    })
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct AlwaysContinue {
    #[serde(default)]
    enabled: bool,
}

impl WorkspaceStore {
    /// Beside the database: one per machine, not per client.
    fn always_continue_path(&self) -> std::path::PathBuf {
        self.db_path().with_file_name("always-continue.json")
    }

    /// Whether a chat that a usage limit stops continues after the reset
    /// without being asked. Off unless someone turned it on.
    pub fn always_continue(&self) -> bool {
        std::fs::read_to_string(self.always_continue_path())
            .ok()
            .and_then(|raw| serde_json::from_str::<AlwaysContinue>(&raw).ok())
            .is_some_and(|setting| setting.enabled)
    }

    /// Counts for limits from now on. Chats that are stopped already keep the
    /// answer they have.
    pub fn set_always_continue(&self, enabled: bool) -> Result<()> {
        let path = self.always_continue_path();
        std::fs::write(&path, serde_json::to_string(&AlwaysContinue { enabled })?)
            .with_context(|| format!("write {}", path.display()))
    }

    /// Remember why a chat stopped. A chat has at most one current stop, and
    /// it ends when a turn starts, so a second report before then is about the
    /// same stop and corrects it in place. Unless its messages were let out in
    /// between: then this is a new stop, and what the person answered to the
    /// old one does not count for it.
    ///
    /// A message that had been let out of the queue and was refused before the
    /// agent did anything goes back to the front of it. With
    /// [`Self::always_continue`], a new limit is answered here as the person
    /// would have. Returns whether the queue has something more.
    pub fn record_turn_stop(&self, thread_id: i64, stop: &TurnStop) -> Result<bool> {
        let always_continue = self.always_continue();
        // It reads before it writes, so it takes the write lock first: another
        // write in between would otherwise make it fail.
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let limited = stop.cause == TurnStopCause::UsageLimit;
        let refused = if limited && (stop.nothing_done || stop.not_begun) {
            self.released_message(thread_id)?
        } else {
            None
        };
        // Certain now, or only if nothing more is heard of the turn.
        let (refused, unsure) = if stop.nothing_done {
            (refused, None)
        } else {
            (None, refused.map(|(input_id, ..)| input_id))
        };
        let tried_again = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM turn_stops
              WHERE thread_id = ?1 AND cleared_at IS NULL AND released_at IS NOT NULL)",
            [thread_id],
            |row| row.get(0),
        )?;
        // Once for each stop: whoever took "Continue" back since meant it.
        let answered = self.waits_for_known_reset(thread_id)?;
        if tried_again {
            self.drop_acceptance(thread_id)?;
        }
        tx.execute(
            "INSERT INTO turn_stops
               (thread_id, provider, cause, limit_window, resets_at, shapes_json, stopped_at,
                refused_input_id)
             SELECT id, provider, ?2, ?3, ?4, ?5, ?6, ?7 FROM chat_threads WHERE id = ?1
             ON CONFLICT(thread_id) WHERE cleared_at IS NULL DO UPDATE SET
               id = CASE WHEN released_at IS NULL THEN id
                         ELSE (SELECT MAX(id) + 1 FROM turn_stops) END,
               cause = excluded.cause, limit_window = excluded.limit_window,
               resets_at = excluded.resets_at, shapes_json = excluded.shapes_json,
               stopped_at = CASE WHEN released_at IS NULL THEN stopped_at ELSE excluded.stopped_at END,
               released_at = NULL, refused_input_id = excluded.refused_input_id",
            params![
                thread_id,
                stop.cause.as_str(),
                stop.window,
                stop.resets_at,
                serde_json::to_string(&stop.shapes)?,
                epoch_now(),
                unsure,
            ],
        )?;
        tx.execute(
            "DELETE FROM turn_stops WHERE cleared_at IS NOT NULL AND id NOT IN (
               SELECT id FROM turn_stops WHERE cleared_at IS NOT NULL ORDER BY id DESC LIMIT ?1)",
            [KEPT_CLEARED_STOPS],
        )?;
        if let Some((input_id, input, visible_input, provider)) = &refused {
            // Together with the new row: a session that dies in between would
            // otherwise put back what it still counts as undelivered.
            crate::provider_inputs::settle_on(&tx, input_id)?;
            self.enqueue_chat_input_front(
                thread_id,
                input,
                visible_input.as_deref(),
                ArchcarInputKind::User,
                SessionKind::new(provider),
            )?;
        }
        let answer = always_continue && !answered && self.waits_for_known_reset(thread_id)?;
        if answer {
            let provider: String = tx.query_row(
                "SELECT provider FROM chat_threads WHERE id = ?1",
                [thread_id],
                |row| row.get(0),
            )?;
            self.enqueue_continue(thread_id, &provider)?;
        }
        tx.commit()?;
        Ok(refused.is_some() || answer)
    }

    /// Put back the messages of turns that a usage limit refused and that were
    /// not heard of again since. Returns the chats whose queue changed.
    pub fn put_back_refused_messages(&self, now: i64) -> Result<Vec<i64>> {
        self.put_back_refused_before(None, now - REFUSED_TURN_ENDS_SECONDS)
    }

    /// Those of `thread_id`, or of every chat, stopped at `latest` or before.
    fn put_back_refused_before(&self, thread_id: Option<i64>, latest: i64) -> Result<Vec<i64>> {
        // Read first: this runs every few seconds and rarely has anything to do.
        let waiting: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM turn_stops
              WHERE cleared_at IS NULL AND refused_input_id IS NOT NULL)",
            [],
            |row| row.get(0),
        )?;
        if !waiting {
            return Ok(Vec::new());
        }
        // A caller that has a transaction open has written in it.
        let tx = if self.conn.is_autocommit() {
            Some(rusqlite::Transaction::new_unchecked(
                &self.conn,
                rusqlite::TransactionBehavior::Immediate,
            )?)
        } else {
            None
        };
        // One that is still open, or that a dying session's sweep has put
        // back, is not ours to take.
        let refused = self
            .conn
            .prepare(
                "SELECT s.thread_id, i.id, i.provider_input, i.visible_input, s.provider
                   FROM turn_stops s JOIN provider_inputs i ON i.id = s.refused_input_id
                  WHERE s.cleared_at IS NULL AND s.cause = 'usage_limit'
                    AND s.stopped_at <= ?1 AND (?2 IS NULL OR s.thread_id = ?2)
                    AND i.state = 'terminal'",
            )?
            .query_map(params![latest, thread_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut chats = Vec::new();
        for (thread_id, input_id, input, visible_input, provider) in refused {
            // A request to continue stays in front, as when the limit is
            // certain at once.
            let continues = self.drop_acceptance(thread_id)?;
            self.enqueue_chat_input_front(
                thread_id,
                &input,
                visible_input.as_deref(),
                ArchcarInputKind::User,
                SessionKind::new(&provider),
            )?;
            if continues {
                self.enqueue_continue(thread_id, &provider)?;
            }
            // Failed, so that a very late end of the turn finds nothing more
            // to put back.
            self.conn.execute(
                "UPDATE provider_inputs SET state = 'failed', updated_at = ?2 WHERE id = ?1",
                params![input_id, timestamp()],
            )?;
            self.conn.execute(
                "UPDATE turn_stops SET refused_input_id = NULL
                  WHERE thread_id = ?1 AND cleared_at IS NULL",
                [thread_id],
            )?;
            chats.push(thread_id);
        }
        if let Some(tx) = tx {
            tx.commit()?;
        }
        Ok(chats)
    }

    /// Whether the chat is held by a usage limit with a reset still to come
    /// when it stopped, and the person neither stopped it nor put it away.
    /// Without such a time "Continue" would go out at once and be refused.
    fn waits_for_known_reset(&self, thread_id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM turn_stops s
               JOIN chat_threads t ON t.id = s.thread_id
               JOIN workspaces w ON w.id = t.workspace_id
              WHERE s.thread_id = ?1 AND s.cause = 'usage_limit'
                AND s.cleared_at IS NULL AND s.released_at IS NULL AND s.parked_at IS NULL
                AND s.resets_at > s.stopped_at
                AND t.archived_at IS NULL AND w.status = 'active')",
            [thread_id],
            |row| row.get(0),
        )?)
    }

    /// Put the request to continue at the front of the chat's queue.
    fn enqueue_continue(&self, thread_id: i64, provider: &str) -> Result<()> {
        self.enqueue_chat_input_front(
            thread_id,
            CONTINUE_INPUT,
            Some("Continue"),
            ArchcarInputKind::User,
            SessionKind::new(provider),
        )?;
        Ok(())
    }

    /// The chat's last message as `(input id, text, visible text, provider)`,
    /// if it was sent while the queue was released from a usage limit. A
    /// request to continue does not count: the person is asked again for the
    /// new stop.
    #[allow(clippy::type_complexity)]
    fn released_message(
        &self,
        thread_id: i64,
    ) -> Result<Option<(String, String, Option<String>, String)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT i.id, i.provider_input, i.visible_input, t.provider
                   FROM provider_inputs i JOIN chat_threads t ON t.id = i.thread_id
                  WHERE i.rowid = (SELECT MAX(rowid) FROM provider_inputs WHERE thread_id = ?1)
                    AND i.input_kind = 'user' AND i.state != 'failed'
                    AND i.provider_input != ?2
                    AND EXISTS (
                      SELECT 1 FROM turn_stops s
                       WHERE s.thread_id = i.thread_id AND s.cause = 'usage_limit'
                         AND s.released_at <= CAST(i.created_at AS INTEGER)
                         AND (s.cleared_at IS NULL
                              OR s.cleared_at >= CAST(i.created_at AS INTEGER)))",
                params![thread_id, CONTINUE_INPUT],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?)
    }

    /// A session ended without the person asking for it. If that cut a turn
    /// off, the chat is stopped until someone resumes it. Returns the chat then.
    ///
    /// `unread` also counts a message the agent may not have read. Leave it out
    /// where such messages go back to the queue, which continues the chat.
    pub fn record_interrupted_turn(&self, process_id: i64, unread: bool) -> Result<Option<i64>> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let cut_off = tx
            .query_row(
                "SELECT t.id, t.provider FROM processes p
                   JOIN chat_threads t ON t.id = p.chat_thread_id
                  WHERE p.id = ?1 AND t.provider IN ('claude', 'codex') AND EXISTS (
                    SELECT 1 FROM provider_inputs i WHERE i.process_id = p.id
                       AND (i.state = 'acknowledged' OR (?2 AND i.state = 'written')))",
                params![process_id, unread],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((thread_id, provider)) = cut_off else {
            return Ok(None);
        };
        // A stop the chat has already says more than this one would. Only if it
        // was resumed since, and ended before its turn began, is this news.
        let recorded = tx.execute(
            "INSERT INTO turn_stops (thread_id, provider, cause, stopped_at)
             VALUES (?1, ?2, 'interrupted', ?3)
             ON CONFLICT(thread_id) WHERE cleared_at IS NULL
               DO UPDATE SET stopped_at = MAX(excluded.stopped_at, resumed_at + 1)
                WHERE cause = 'interrupted' AND resumed_at >= stopped_at",
            params![thread_id, provider, epoch_now()],
        )?;
        tx.commit()?;
        Ok((recorded > 0).then_some(thread_id))
    }

    /// The chat went on. Returns whether it had been stopped.
    pub fn clear_turn_stop(&self, thread_id: i64) -> Result<bool> {
        // Read first: this runs at the start of every turn, and a write would
        // take the database lock each time for nothing.
        let stopped = self
            .conn
            .query_row(
                "SELECT 1 FROM turn_stops WHERE thread_id = ?1 AND cleared_at IS NULL",
                [thread_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if stopped {
            let tx = self.conn.unchecked_transaction()?;
            self.conn.execute(
                "UPDATE turn_stops SET cleared_at = ?1 WHERE thread_id = ?2 AND cleared_at IS NULL",
                params![epoch_now(), thread_id],
            )?;
            self.drop_acceptance(thread_id)?;
            tx.commit()?;
        }
        Ok(stopped)
    }

    /// Whether the chat's queued messages wait for a usage limit. Only a
    /// recognised limit holds them; any other stop leaves the queue alone. A
    /// chat the person stopped is held even if its messages were just let out.
    pub fn chat_queue_is_held(&self, thread_id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM turn_stops
              WHERE thread_id = ?1 AND cause = 'usage_limit' AND cleared_at IS NULL
                AND (released_at IS NULL OR parked_at IS NOT NULL))",
            [thread_id],
            |row| row.get(0),
        )?)
    }

    /// The person sent something, which is asking to try now. It also ends the
    /// parking: should the limit still be there, the chat waits for it again.
    /// Returns whether the queue was held.
    pub fn resume_held_queue(&self, thread_id: i64) -> Result<bool> {
        // Before what the person says now, as it was said before.
        self.put_back_refused_before(Some(thread_id), i64::MAX)?;
        let held = self.chat_queue_is_held(thread_id)?;
        self.conn.execute(
            "UPDATE turn_stops SET parked_at = NULL
              WHERE thread_id = ?1 AND cleared_at IS NULL",
            [thread_id],
        )?;
        self.release_held_queue(thread_id)?;
        Ok(held)
    }

    /// Let the queue try again, unless the person stopped the chat. Returns
    /// whether it was held, so of two callers only one acts on it.
    pub fn release_held_queue(&self, thread_id: i64) -> Result<bool> {
        Ok(self.conn.execute(
            &format!(
                "UPDATE turn_stops SET released_at = ?2, parked_at = NULL
                  WHERE thread_id = ?3 AND cause = 'usage_limit' AND {WAITS}"
            ),
            params![CONTINUE_INPUT, epoch_now(), thread_id],
        )? > 0)
    }

    /// The person accepted the offer to continue that `stop_id` made. The
    /// request goes to the front of the chat's queue, so it waits, survives a
    /// restart and goes out like any other held message. Returns whether to
    /// send it now, because waiting would not help.
    ///
    /// A chat the person had stopped stays marked as such until the request
    /// goes out, so taking it back leaves everything as it was.
    pub fn accept_continue(&self, thread_id: i64, stop_id: i64, now: i64) -> Result<bool> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let stop = self.offered_stop(thread_id, stop_id)?;
        anyhow::ensure!(
            stop.can_continue || stop.continuing,
            "chat {thread_id} has nothing to continue, or its workspace is archived"
        );
        if !stop.continuing {
            self.enqueue_continue(thread_id, &stop.provider)?;
        }
        if stop.cause == TurnStopCause::Interrupted {
            tx.execute(
                "UPDATE turn_stops SET resumed_at = ?1 WHERE id = ?2",
                params![now, stop_id],
            )?;
            tx.commit()?;
            return Ok(true);
        }
        let limits = self.limit_stops()?;
        let limit = limits.iter().find(|limit| limit.id == stop_id);
        let sends_at = limit.and_then(|limit| sends_at(limit, &limits, now));
        let send_now =
            !sends_at.is_some_and(|at| at > now) && self.release_held_queue(thread_id)?;
        tx.commit()?;
        Ok(send_now)
    }

    /// Take the acceptance back. Other waiting messages stay as they are.
    pub fn cancel_continue(&self, thread_id: i64, stop_id: i64) -> Result<()> {
        let stop = self.offered_stop(thread_id, stop_id)?;
        let waits = stop.holds_queue || stop.cause == TurnStopCause::Interrupted;
        anyhow::ensure!(
            waits && self.drop_acceptance(thread_id)?,
            "chat {thread_id} is not waiting to continue"
        );
        Ok(())
    }

    /// The request to continue cannot be sent, because the chat's agent does
    /// not start. Take it back, so that the person is asked again; a chat at a
    /// usage limit waits for them from here on. Returns whether there was one.
    pub fn withdraw_continue(&self, thread_id: i64) -> Result<bool> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let withdrawn = self.drop_acceptance(thread_id)?;
        if withdrawn {
            tx.execute(
                "UPDATE turn_stops SET parked_at = ?1
                  WHERE thread_id = ?2 AND cause = 'usage_limit'
                    AND cleared_at IS NULL AND parked_at IS NULL",
                params![epoch_now(), thread_id],
            )?;
        }
        tx.commit()?;
        Ok(withdrawn)
    }

    /// Put a message the agent never read back at the front of the queue.
    /// Returns whether it did: a request to continue is dropped when the person
    /// has stopped the chat since, or the chat has gone on. In the queue it
    /// would count as the answer to an offer that is open again.
    pub(crate) fn put_back_chat_input(
        &self,
        thread_id: i64,
        input: &str,
        visible_input: Option<&str>,
        session_kind: SessionKind,
    ) -> Result<bool> {
        // One write transaction, so that a stop cannot come in between. A
        // caller that has one open has written in it, which locks as well.
        let tx = if self.conn.is_autocommit() {
            Some(rusqlite::Transaction::new_unchecked(
                &self.conn,
                rusqlite::TransactionBehavior::Immediate,
            )?)
        } else {
            None
        };
        let wanted = input != CONTINUE_INPUT
            || self.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM turn_stops
                  WHERE thread_id = ?1 AND cause IN ('usage_limit', 'interrupted')
                    AND cleared_at IS NULL AND parked_at IS NULL)",
                [thread_id],
                |row| row.get(0),
            )?;
        if wanted {
            self.enqueue_chat_input_front(
                thread_id,
                input,
                visible_input,
                ArchcarInputKind::User,
                session_kind,
            )?;
        }
        if let Some(tx) = tx {
            tx.commit()?;
        }
        Ok(wanted)
    }

    /// The chat's current stop, which has to be the one the person was shown.
    fn offered_stop(&self, thread_id: i64, stop_id: i64) -> Result<ChatStop> {
        let stops = self.list_chat_stops(false)?;
        stops
            .into_iter()
            .find(|stop| stop.id == stop_id && stop.thread_id == thread_id)
            .ok_or_else(|| anyhow::anyhow!("chat {thread_id} is no longer at that stop"))
    }

    fn drop_acceptance(&self, thread_id: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "DELETE FROM chat_queued_inputs WHERE thread_id = ?1 AND input = ?2",
            params![thread_id, CONTINUE_INPUT],
        )? > 0)
    }

    /// The person stopped this session. Whatever its chat still has queued
    /// stays there until they send something themselves, and an offer they had
    /// accepted is open again. Returns the chat, if it was stopped at a limit.
    pub fn park_held_queue(&self, session_id: i64) -> Result<Option<i64>> {
        let thread_id = self
            .conn
            .query_row(
                "SELECT s.thread_id FROM turn_stops s
                   JOIN processes p ON p.chat_thread_id = s.thread_id
                  WHERE p.id = ?1 AND s.cleared_at IS NULL",
                [session_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(thread_id) = thread_id {
            self.park_chat(thread_id)?;
        }
        Ok(thread_id)
    }

    /// The person stopped the chat or put it away. Its messages wait for them,
    /// however long that takes.
    pub(crate) fn park_chat(&self, thread_id: i64) -> Result<()> {
        // Together, so that a request to continue that is being put back meets
        // either the delete or the mark.
        let alone = self.conn.is_autocommit();
        let tx = alone
            .then(|| self.conn.unchecked_transaction())
            .transpose()?;
        self.drop_acceptance(thread_id)?;
        self.conn.execute(
            "UPDATE turn_stops SET parked_at = ?1
              WHERE thread_id = ?2 AND cleared_at IS NULL AND parked_at IS NULL",
            params![epoch_now(), thread_id],
        )?;
        if let Some(tx) = tx {
            tx.commit()?;
        }
        Ok(())
    }

    fn limit_stops(&self) -> Result<Vec<LimitStop>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, thread_id, provider, limit_window, resets_at, stopped_at,
                    cleared_at IS NOT NULL, {WAITS}
               FROM turn_stops WHERE cause = 'usage_limit'"
        ))?;
        let limits = stmt
            .query_map([CONTINUE_INPUT], |row| {
                Ok(LimitStop {
                    id: row.get(0)?,
                    thread_id: row.get(1)?,
                    provider: row.get(2)?,
                    window: row.get(3)?,
                    resets_at: row.get(4)?,
                    stopped_at: row.get(5)?,
                    cleared: row.get(6)?,
                    waits: row.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(limits)
    }

    /// Chats whose messages may go out now because their limit has reset, as
    /// `(thread, provider)`, the longest due first; see [`sends_at`]. Archived
    /// chats are left out.
    pub fn held_queues_due(&self, now: i64) -> Result<Vec<(i64, String)>> {
        let limits = self.limit_stops()?;
        let mut due = limits
            .iter()
            .filter_map(|stop| Some((sends_at(stop, &limits, now).filter(|at| *at <= now)?, stop)))
            .collect::<Vec<_>>();
        due.sort_by_key(|(at, stop)| (*at, stop.id));
        let mut waiting = self.conn.prepare(
            "SELECT EXISTS (SELECT 1 FROM chat_queued_inputs WHERE thread_id = ?1)
                AND t.archived_at IS NULL AND w.status = 'active'
               FROM chat_threads t JOIN workspaces w ON w.id = t.workspace_id
              WHERE t.id = ?1",
        )?;
        let mut chats = Vec::new();
        for (_, stop) in due {
            if waiting.query_row([stop.thread_id], |row| row.get(0))? {
                chats.push((stop.thread_id, stop.provider.clone()));
            }
        }
        Ok(chats)
    }

    /// Why this chat is stopped now, if it is. When its messages go out is left
    /// out; see [`Self::list_chat_stops`].
    pub(crate) fn current_chat_stop(&self, thread_id: i64) -> Result<Option<ChatStop>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {COLUMNS} FROM turn_stops s
                       JOIN chat_threads t ON t.id = s.thread_id
                       JOIN workspaces w ON w.id = t.workspace_id
                      WHERE s.thread_id = ?2 AND s.cleared_at IS NULL
                      ORDER BY s.id DESC LIMIT 1"
                ),
                params![CONTINUE_INPUT, thread_id],
                row_to_chat_stop,
            )
            .optional()?)
    }

    /// Chats that are stopped now, newest first. With `include_past`, also the
    /// stops of chats that have since gone on or been archived.
    pub fn list_chat_stops(&self, include_past: bool) -> Result<Vec<ChatStop>> {
        let current = if include_past {
            ""
        } else {
            "WHERE s.cleared_at IS NULL AND t.archived_at IS NULL"
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM turn_stops s
               JOIN chat_threads t ON t.id = s.thread_id
               JOIN workspaces w ON w.id = t.workspace_id
              {current} ORDER BY s.id DESC"
        ))?;
        let mut stops = stmt
            .query_map(
                params![CONTINUE_INPUT, CUT_OFF_AGAIN_SECONDS],
                row_to_chat_stop,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (limits, now) = (self.limit_stops()?, epoch_now());
        for stop in &mut stops {
            let limit = limits.iter().find(|limit| limit.id == stop.id);
            stop.sends_at = limit.and_then(|limit| sends_at(limit, &limits, now));
            stop.can_continue &= stop.cleared_at.is_none()
                && match stop.cause {
                    TurnStopCause::Interrupted => !stop.continuing,
                    _ => stop.holds_queue && !(stop.continuing && stop.sends_at.is_some()),
                };
            stop.continues_at = limit
                .filter(|_| stop.can_continue)
                .and_then(|limit| opens_at(limit, &limits, now))
                .filter(|at| *at > now);
        }
        Ok(stops)
    }
}

pub(crate) fn epoch_now() -> i64 {
    timestamp().parse().unwrap_or_default()
}

#[cfg(test)]
#[path = "turn_stop_tests.rs"]
mod tests;
