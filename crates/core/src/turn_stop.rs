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

use anyhow::Result;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::workspace::{timestamp, WorkspaceStore};

/// Cleared stops kept for their shapes. The current ones are always kept.
const KEPT_CLEARED_STOPS: i64 = 200;
/// Shapes kept per stop: a provider may describe one stop in several messages.
const MAX_SHAPES: usize = 4;
const MAX_SHAPE_DEPTH: usize = 5;
const MAX_SHAPE_FIELDS: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Not recognised. Never act on it automatically.
    Unclear,
}

impl TurnStopCause {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UsageLimit => "usage_limit",
            Self::SpendCap => "spend_cap",
            Self::SignIn => "sign_in",
            Self::RateLimit => "rate_limit",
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
}

impl TurnStop {
    fn new(cause: TurnStopCause, message: &Value) -> Self {
        Self {
            cause,
            window: None,
            resets_at: None,
            shapes: vec![redacted_shape(message)],
        }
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
    #[serde(default)]
    pub shapes: Vec<Value>,
}

impl ChatStop {
    /// One sentence for a person, relative to `now` (epoch seconds).
    pub fn describe(&self, now: i64) -> String {
        match self.cause {
            TurnStopCause::UsageLimit => {
                let limit = match self.window.as_deref() {
                    Some("five_hour") => "5-hour usage limit",
                    Some("seven_day") => "Weekly usage limit",
                    Some("seven_day_opus") => "Weekly Opus usage limit",
                    Some("seven_day_sonnet") => "Weekly Sonnet usage limit",
                    _ => "Usage limit",
                };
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
                Some(CodexStopSignal::Stopped(match reported {
                    Some(reported) if !names_a_reason => reported.confirmed_by(stop),
                    _ => stop,
                }))
            }
            _ => None,
        }
    }

    /// A turn Codex refused to start, answered as a JSON-RPC error.
    pub fn refused_start(&self, response: &Value) -> TurnStop {
        self.sort(response.pointer("/error/data"), response)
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

const COLUMNS: &str = "s.id, s.thread_id, w.name, t.title, s.provider, s.cause, s.limit_window, \
     s.resets_at, s.stopped_at, s.cleared_at, s.shapes_json";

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
    })
}

impl WorkspaceStore {
    /// Remember why a chat stopped. A chat has at most one current stop, and
    /// it ends when a turn starts, so a second report before then is about the
    /// same stop and corrects it in place.
    pub fn record_turn_stop(&self, thread_id: i64, stop: &TurnStop) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO turn_stops
               (thread_id, provider, cause, limit_window, resets_at, shapes_json, stopped_at)
             SELECT id, provider, ?2, ?3, ?4, ?5, ?6 FROM chat_threads WHERE id = ?1
             ON CONFLICT(thread_id) WHERE cleared_at IS NULL DO UPDATE SET
               cause = excluded.cause, limit_window = excluded.limit_window,
               resets_at = excluded.resets_at, shapes_json = excluded.shapes_json",
            params![
                thread_id,
                stop.cause.as_str(),
                stop.window,
                stop.resets_at,
                serde_json::to_string(&stop.shapes)?,
                epoch_now(),
            ],
        )?;
        tx.execute(
            "DELETE FROM turn_stops WHERE cleared_at IS NOT NULL AND id NOT IN (
               SELECT id FROM turn_stops WHERE cleared_at IS NOT NULL ORDER BY id DESC LIMIT ?1)",
            [KEPT_CLEARED_STOPS],
        )?;
        tx.commit()?;
        Ok(())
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
            self.conn.execute(
                "UPDATE turn_stops SET cleared_at = ?1 WHERE thread_id = ?2 AND cleared_at IS NULL",
                params![epoch_now(), thread_id],
            )?;
        }
        Ok(stopped)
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
        let stops = stmt
            .query_map([], row_to_chat_stop)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(stops)
    }
}

fn epoch_now() -> i64 {
    timestamp().parse().unwrap_or_default()
}

#[cfg(test)]
#[path = "turn_stop_tests.rs"]
mod tests;
