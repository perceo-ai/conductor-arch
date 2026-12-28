//! How full a chat's context is, and what the chat has used in all.
//!
//! The two are different things. The *context* is what the agent sent with its
//! last request: it goes down when a conversation is compacted. The *usage* is
//! every token ever counted for the chat (see `usage_records.rs`).

use anyhow::{Context, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::usage_summary::{sum_from, sum_up, yes, SUM_COLUMNS, SUM_GROUP};
use crate::workspace::{timestamp, WorkspaceStore};

/// Any part an agent has not told us is missing, never zero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatUsage {
    pub thread_id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<UsageTokens>,
    /// Millionths of a US dollar at pay-per-use prices: the agent's own
    /// estimate, or tokens times the price list. On a subscription this is not
    /// what the person pays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_micros: Option<i64>,
    /// Whether the cost covers all of `tokens`.
    #[serde(default)]
    pub cost_complete: bool,
    /// Whether `tokens` covers every counted turn in full, and every agent's
    /// cache writes; see [`crate::usage_summary::UsageSum`].
    #[serde(default = "yes")]
    pub tokens_complete: bool,
    #[serde(default = "yes")]
    pub cache_write_complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextUsage {
    pub used_tokens: i64,
    /// Claude states it only at the end of a chat's first turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_tokens: Option<i64>,
    /// 0 to 100, when the window is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    /// Epoch seconds.
    pub measured_at: i64,
}

/// The kinds do not overlap, except that `thinking` is part of `output`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageTokens {
    pub input: i64,
    pub cache_read: i64,
    /// Not every agent reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write: Option<i64>,
    pub output: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<i64>,
}

/// What an agent said about its context. A part it did not mention is `None`
/// and leaves the stored one as it is, but a window belongs to its model: once
/// another model is named, the stored window is forgotten.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextFill {
    pub used: Option<i64>,
    pub window: Option<i64>,
    pub model: Option<String>,
}

/// An `assistant` message of the chat itself: a sub-agent has its own context.
pub fn claude_context(message: &Value) -> Option<ContextFill> {
    if message.get("type").and_then(Value::as_str) != Some("assistant")
        || !message.get("parent_tool_use_id").is_none_or(Value::is_null)
    {
        return None;
    }
    let usage = message.pointer("/message/usage")?;
    let used = [
        "input_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
        "output_tokens",
    ]
    .into_iter()
    .filter_map(|key| positive(usage.get(key)))
    .sum();
    // Claude writes some messages itself, without a request: all zeros.
    (used > 0).then_some(ContextFill {
        used: Some(used),
        ..ContextFill::default()
    })
}

/// The window size in a `result`, for the model the chat runs on. The `result`
/// names sub-agents' models too.
pub fn claude_window(result: &Value, model: Option<&str>) -> Option<ContextFill> {
    let models = result.get("modelUsage")?.as_object()?;
    // `claude-x[1m]` and `claude-x` may name the same model.
    let plain = |name: &str| name.split('[').next().unwrap_or(name).to_owned();
    let usage = model
        .and_then(|model| {
            models.get(model).or_else(|| {
                models
                    .iter()
                    .find(|(name, _)| plain(name) == plain(model))
                    .map(|(_, usage)| usage)
            })
        })
        .or_else(|| models.values().next().filter(|_| models.len() == 1))?;
    positive(usage.get("contextWindow")).map(|window| ContextFill {
        used: None,
        window: Some(window),
        model: model.map(str::to_owned),
    })
}

/// The model a conversation goes on with. Claude names it as a turn starts, but
/// states its window only as the turn ends.
pub fn claude_model(model: &str) -> ContextFill {
    ContextFill {
        model: Some(model.to_owned()),
        ..ContextFill::default()
    }
}

/// A Codex token report about the chat's own thread.
pub fn codex_context(
    message: &Value,
    own_thread: Option<&str>,
    model: Option<&str>,
) -> Option<ContextFill> {
    if message.get("method").and_then(Value::as_str) != Some("thread/tokenUsage/updated") {
        return None;
    }
    let params = message.get("params")?;
    if params.get("threadId").and_then(Value::as_str) != own_thread {
        return None;
    }
    let fill = ContextFill {
        used: positive(params.pointer("/tokenUsage/last/totalTokens")),
        window: positive(params.pointer("/tokenUsage/modelContextWindow")),
        model: model.map(str::to_owned),
    };
    (fill.used.is_some() || fill.window.is_some()).then_some(fill)
}

fn positive(value: Option<&Value>) -> Option<i64> {
    value.and_then(Value::as_i64).filter(|value| *value > 0)
}

fn percent(used: i64, window: i64) -> Option<u8> {
    let percent = used.checked_mul(100)?.checked_div(window)?;
    u8::try_from(percent.clamp(0, 100)).ok()
}

impl WorkspaceStore {
    /// Returns whether it changed what is stored.
    pub fn record_context_fill(&self, thread_id: i64, fill: ContextFill) -> Result<bool> {
        let changed = self.conn.execute(
            "INSERT INTO chat_context (thread_id, used_tokens, window_tokens, model, measured_at)
             SELECT id, ?2, ?3, ?4, ?5 FROM chat_threads WHERE id = ?1
             ON CONFLICT(thread_id) DO UPDATE SET
               used_tokens = COALESCE(excluded.used_tokens, used_tokens),
               window_tokens = CASE
                 WHEN excluded.window_tokens IS NOT NULL THEN excluded.window_tokens
                 WHEN COALESCE(excluded.model, model) IS model THEN window_tokens
               END,
               model = COALESCE(excluded.model, model),
               measured_at = excluded.measured_at
             WHERE COALESCE(excluded.used_tokens, used_tokens) IS NOT used_tokens
                OR COALESCE(excluded.window_tokens, window_tokens) IS NOT window_tokens
                OR COALESCE(excluded.model, model) IS NOT model",
            params![
                thread_id,
                fill.used,
                fill.window,
                fill.model,
                timestamp().parse::<i64>().unwrap_or_default()
            ],
        )?;
        Ok(changed > 0)
    }

    /// How full the chat's context is, once its agent has said.
    pub fn context_usage(&self, thread_id: i64) -> Result<Option<ContextUsage>> {
        Ok(self
            .conn
            .query_row(
                "SELECT used_tokens, window_tokens, measured_at FROM chat_context
                  WHERE thread_id = ?1 AND used_tokens IS NOT NULL",
                [thread_id],
                |row| {
                    let used_tokens = row.get(0)?;
                    let window_tokens: Option<i64> = row.get(1)?;
                    Ok(ContextUsage {
                        used_tokens,
                        window_tokens,
                        percent: window_tokens.and_then(|window| percent(used_tokens, window)),
                        measured_at: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn chat_usage(&self, thread_id: i64) -> Result<ChatUsage> {
        self.conn
            .query_row(
                "SELECT 1 FROM chat_threads WHERE id = ?1",
                [thread_id],
                |_| Ok(()),
            )
            .optional()?
            .with_context(|| format!("chat {thread_id} not found"))?;
        let context = self.context_usage(thread_id)?;
        let parts = self
            .conn
            .prepare(&format!(
                "SELECT {SUM_COLUMNS} FROM usage_records u WHERE thread_id = ?1
                  GROUP BY {SUM_GROUP}"
            ))?
            .query_map([thread_id], |row| sum_from(row, 0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let used = (!parts.is_empty()).then(|| sum_up(parts));
        Ok(ChatUsage {
            thread_id,
            context,
            tokens: used.as_ref().map(|used| used.tokens),
            estimated_cost_micros: used.as_ref().and_then(|used| used.estimated_cost_micros),
            cost_complete: used.as_ref().is_some_and(|used| used.cost_complete),
            tokens_complete: used.as_ref().is_none_or(|used| used.tokens_complete),
            cache_write_complete: used.is_none_or(|used| used.cache_write_complete),
        })
    }
}

#[cfg(test)]
#[path = "chat_usage_tests.rs"]
mod tests;
