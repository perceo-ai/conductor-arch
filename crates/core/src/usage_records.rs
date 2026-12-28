//! What each turn used: tokens by kind and, when the agent states one, a cost.
//!
//! Agents report *running totals* for a whole conversation, not what one turn
//! added, and they repeat them: after a resume, in every later turn, and for
//! sub-agents inside the parent's figure. Adding reports up would count the
//! same tokens many times. So the last totals seen are kept per conversation
//! and only the difference is recorded; a report seen twice adds nothing.
//!
//! Records hold numbers and names, never message text. They outlive the chat
//! and the workspace they came from.

use std::collections::HashMap;

use anyhow::Result;
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::Value;

use crate::workspace::{timestamp, WorkspaceStore};

/// Costs are sums of floating point numbers; a smaller step back is rounding.
const COST_ROUNDING: f64 = 1e-6;

/// Tokens by kind. The kinds do not overlap, except that `thinking` is the
/// part of `output` spent on thinking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenCounts {
    pub input: i64,
    pub cache_read: i64,
    /// `None` when the agent does not say, here and below.
    pub cache_write: Option<i64>,
    pub output: i64,
    pub thinking: Option<i64>,
}

impl TokenCounts {
    fn is_zero(&self) -> bool {
        self.input == 0
            && self.cache_read == 0
            && self.cache_write.unwrap_or(0) == 0
            && self.output == 0
    }

    fn add(&mut self, other: &Self) {
        let sum = |one: Option<i64>, two: Option<i64>| match (one, two) {
            (None, None) => None,
            (one, two) => Some(one.unwrap_or(0) + two.unwrap_or(0)),
        };
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write = sum(self.cache_write, other.cache_write);
        self.output += other.output;
        self.thinking = sum(self.thinking, other.thinking);
    }

    fn less_than(&self, earlier: &Self) -> bool {
        self.input < earlier.input
            || self.cache_read < earlier.cache_read
            || matches!((self.cache_write, earlier.cache_write), (Some(now), Some(then)) if now < then)
            || self.output < earlier.output
    }

    fn since(&self, earlier: &Self) -> Self {
        Self {
            input: (self.input - earlier.input).max(0),
            cache_read: (self.cache_read - earlier.cache_read).max(0),
            cache_write: self
                .cache_write
                .map(|now| (now - earlier.cache_write.unwrap_or(0)).max(0)),
            output: (self.output - earlier.output).max(0),
            thinking: self
                .thinking
                .map(|now| (now - earlier.thinking.unwrap_or(0)).max(0)),
        }
    }
}

/// One figure of a report.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageFigure {
    /// Tells the running totals of one conversation apart: the model for
    /// Claude, which counts by model, and empty for Codex, which does not.
    pub counter: String,
    pub model: Option<String>,
    pub tokens: TokenCounts,
    /// US dollars, as the agent itself estimates them.
    pub cost_usd: Option<f64>,
}

/// What an agent said it has used, at the end of a turn.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageReport {
    /// The agent's own id for the conversation the totals belong to.
    pub conversation: String,
    /// Running totals. Empty when the agent only stated the turn's figures.
    pub totals: Vec<UsageFigure>,
    /// What to record when the totals cannot be compared with earlier ones:
    /// none are known, or they went down.
    pub when_unknown: Vec<UsageFigure>,
    /// In the first report after a resume: what the turn itself used. The
    /// totals began from whatever the agent had saved, which may be older than
    /// the ones known here, so the difference can turn out too small.
    pub at_least: Option<TokenCounts>,
}

/// What a Claude process picked up when it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaudeStart {
    /// Nothing: the conversation began in this process.
    New,
    /// An earlier conversation, and this is the first report since.
    JustResumed,
    /// An earlier conversation, reported on before.
    Resumed,
}

// ---- Claude Code ---------------------------------------------------------

/// Read a `result` message.
///
/// A resumed conversation's totals may include turns nobody recorded. They may
/// also miss turns that were: Claude saves its totals only when it exits by
/// itself, so after a kill a resume goes on from older ones.
pub fn claude_usage(
    result: &Value,
    conversation: &str,
    model: Option<&str>,
    start: ClaudeStart,
) -> Option<UsageReport> {
    let turn = || {
        let usage = result.get("usage")?;
        let tokens = TokenCounts {
            input: count(usage, "input_tokens"),
            cache_read: count(usage, "cache_read_input_tokens"),
            cache_write: said(usage, "cache_creation_input_tokens"),
            output: count(usage, "output_tokens"),
            thinking: None,
        };
        (!tokens.is_zero()).then(|| UsageFigure {
            counter: model.unwrap_or_default().to_owned(),
            model: model.map(str::to_owned),
            tokens,
            cost_usd: None,
        })
    };
    let Some(by_model) = result.get("modelUsage").and_then(Value::as_object) else {
        return turn().map(|figure| UsageReport {
            conversation: conversation.to_owned(),
            totals: Vec::new(),
            when_unknown: vec![figure],
            at_least: None,
        });
    };
    let totals: Vec<UsageFigure> = by_model
        .iter()
        .map(|(model, usage)| UsageFigure {
            counter: model.clone(),
            model: Some(model.clone()),
            tokens: TokenCounts {
                input: count(usage, "inputTokens"),
                cache_read: count(usage, "cacheReadInputTokens"),
                cache_write: said(usage, "cacheCreationInputTokens"),
                output: count(usage, "outputTokens"),
                thinking: None,
            },
            cost_usd: usage
                .get("costUSD")
                .and_then(Value::as_f64)
                .filter(|cost| cost.is_finite() && *cost >= 0.0),
        })
        .collect();
    // After a crash Claude reports zeros. They are not totals.
    if totals.iter().all(|figure| figure.tokens.is_zero()) {
        return None;
    }
    let when_unknown: Vec<UsageFigure> = match start {
        ClaudeStart::New => totals.clone(),
        ClaudeStart::JustResumed | ClaudeStart::Resumed => turn().into_iter().collect(),
    };
    Some(UsageReport {
        conversation: conversation.to_owned(),
        at_least: match start {
            ClaudeStart::JustResumed => when_unknown.first().map(|figure| figure.tokens),
            ClaudeStart::New | ClaudeStart::Resumed => None,
        },
        totals,
        when_unknown,
    })
}

// ---- Codex app server ----------------------------------------------------

#[derive(Debug, Default)]
struct CodexThread {
    model: Option<String>,
    in_turn: bool,
    /// The totals before the first turn this process saw.
    before: Option<TokenCounts>,
    /// The latest totals, until they are reported.
    total: Option<TokenCounts>,
}

/// Follows the threads of one Codex process. Sub-agents run in threads with
/// totals of their own, so each thread is its own conversation.
#[derive(Debug, Default)]
pub struct CodexUsageTracker {
    threads: HashMap<String, CodexThread>,
}

impl CodexUsageTracker {
    /// `own_thread` is the chat's thread and `own_model` the model it is set
    /// to. Returns what there is to record: something only when a turn ends.
    pub fn observe(
        &mut self,
        message: &Value,
        own_thread: Option<&str>,
        own_model: Option<&str>,
    ) -> Vec<UsageReport> {
        // A thread announces itself in a notification or in an answer.
        for thread in ["/params/thread", "/result/thread"]
            .into_iter()
            .filter_map(|path| message.pointer(path))
        {
            if let Some(id) = text(thread, "id") {
                let model = text(thread, "model").map(str::to_owned);
                let known = self.threads.entry(id.to_owned()).or_default();
                known.model = model.or(known.model.take());
            }
        }
        let Some(params) = message.get("params") else {
            return Vec::new();
        };
        let Some(id) = text(params, "threadId") else {
            return Vec::new();
        };
        match text(message, "method") {
            Some("turn/started") => {
                self.threads.entry(id.to_owned()).or_default().in_turn = true;
                Vec::new()
            }
            Some("thread/tokenUsage/updated") => {
                let Some(total) = params.pointer("/tokenUsage/total").map(codex_tokens) else {
                    return Vec::new();
                };
                let thread = self.threads.entry(id.to_owned()).or_default();
                if !thread.in_turn {
                    // Codex repeats a resumed thread's totals before any turn.
                    thread.before = Some(total);
                } else if thread.before.is_none() {
                    // A sub-agent's thread may begin with its parent's totals.
                    let last = params
                        .pointer("/tokenUsage/last")
                        .map(codex_tokens)
                        .unwrap_or(total);
                    thread.before = Some(total.since(&last));
                }
                thread.total = Some(total);
                Vec::new()
            }
            Some("turn/completed") => {
                if let Some(thread) = self.threads.get_mut(id) {
                    thread.in_turn = false;
                }
                // The chat's turn also ends what its sub-agents did for it.
                let all = own_thread == Some(id);
                self.threads
                    .iter_mut()
                    .filter(|(thread_id, _)| all || *thread_id == id)
                    .filter_map(|(thread_id, thread)| {
                        let own = (own_thread == Some(thread_id))
                            .then_some(own_model)
                            .flatten();
                        thread.report(thread_id, own)
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

impl CodexThread {
    fn report(&mut self, id: &str, own_model: Option<&str>) -> Option<UsageReport> {
        let total = self.total.take()?;
        let figure = |tokens| UsageFigure {
            counter: String::new(),
            model: own_model.map(str::to_owned).or_else(|| self.model.clone()),
            tokens,
            cost_usd: None,
        };
        Some(UsageReport {
            conversation: id.to_owned(),
            totals: vec![figure(total)],
            when_unknown: vec![figure(total.since(&self.before.unwrap_or_default()))],
            // Codex saves its totals as it goes.
            at_least: None,
        })
    }
}

/// Codex counts cached tokens as part of the input; here they are apart.
fn codex_tokens(usage: &Value) -> TokenCounts {
    let cache_read = count(usage, "cachedInputTokens");
    // Older versions do not say.
    let cache_write = said(usage, "cacheWriteInputTokens");
    TokenCounts {
        input: (count(usage, "inputTokens") - cache_read - cache_write.unwrap_or(0)).max(0),
        cache_read,
        cache_write,
        output: count(usage, "outputTokens"),
        thinking: said(usage, "reasoningOutputTokens"),
    }
}

// ---- Shared helpers ------------------------------------------------------

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn count(value: &Value, key: &str) -> i64 {
    said(value, key).unwrap_or(0)
}

fn said(value: &Value, key: &str) -> Option<i64> {
    let count = value.get(key).and_then(Value::as_i64);
    count.map(|count| count.max(0))
}

// ---- Storage -------------------------------------------------------------

impl WorkspaceStore {
    /// Record what a chat used since the last report about the conversation.
    /// Returns whether there was anything new.
    pub fn record_usage(&self, thread_id: i64, report: &UsageReport) -> Result<bool> {
        // It reads first, so it takes the write lock up front: see
        // `storage::begin_write_transaction`.
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let Some((agent, workspace_id, workspace, repository)) = tx
            .query_row(
                "SELECT t.provider, w.id, w.name, r.name FROM chat_threads t
                   JOIN workspaces w ON w.id = t.workspace_id
                   JOIN repositories r ON r.id = w.repository_id
                  WHERE t.id = ?1",
                [thread_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?
        else {
            return Ok(false);
        };

        let known = tx
            .prepare_cached(
                "SELECT counter, input_tokens, cache_read_tokens, cache_write_tokens,
                        output_tokens, thinking_tokens, cost_usd
                   FROM usage_totals WHERE thread_id = ?1 AND conversation = ?2",
            )?
            .query_map(params![thread_id, report.conversation], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    (
                        TokenCounts {
                            input: row.get(1)?,
                            cache_read: row.get(2)?,
                            cache_write: row.get(3)?,
                            output: row.get(4)?,
                            thinking: row.get(5)?,
                        },
                        row.get::<_, Option<f64>>(6)?,
                    ),
                ))
            })?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;

        let used = used_since(&known, report);

        let now: i64 = timestamp().parse().unwrap_or_default();
        let mut recorded = false;
        for figure in used.iter().filter(|figure| !figure.tokens.is_zero()) {
            recorded = true;
            tx.prepare_cached(
                "INSERT INTO usage_records
                   (recorded_at, thread_id, workspace_id, workspace, repository, agent, model,
                    input_tokens, cache_read_tokens, cache_write_tokens, output_tokens,
                    thinking_tokens, cost_usd)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            )?
            .execute(params![
                now,
                thread_id,
                workspace_id,
                workspace,
                repository,
                agent,
                figure.model,
                figure.tokens.input,
                figure.tokens.cache_read,
                figure.tokens.cache_write,
                figure.tokens.output,
                figure.tokens.thinking,
                figure.cost_usd,
            ])?;
        }

        if !report.totals.is_empty() {
            tx.execute(
                "DELETE FROM usage_totals WHERE thread_id = ?1 AND conversation = ?2",
                params![thread_id, report.conversation],
            )?;
        }
        for figure in &report.totals {
            tx.prepare_cached(
                "INSERT INTO usage_totals
                   (thread_id, conversation, counter, input_tokens, cache_read_tokens,
                    cache_write_tokens, output_tokens, thinking_tokens, cost_usd)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?
            .execute(params![
                thread_id,
                report.conversation,
                figure.counter,
                figure.tokens.input,
                figure.tokens.cache_read,
                figure.tokens.cache_write,
                figure.tokens.output,
                figure.tokens.thinking,
                figure.cost_usd,
            ])?;
        }
        tx.commit()?;
        Ok(recorded)
    }
}

type KnownTotals = HashMap<String, (TokenCounts, Option<f64>)>;

fn used_since(known: &KnownTotals, report: &UsageReport) -> Vec<UsageFigure> {
    if known.is_empty() || report.totals.is_empty() || restarted(known, &report.totals) {
        return report.when_unknown.clone();
    }
    let used: Vec<UsageFigure> = report
        .totals
        .iter()
        .map(|figure| match known.get(&figure.counter) {
            Some((tokens, cost)) => UsageFigure {
                tokens: figure.tokens.since(tokens),
                cost_usd: figure
                    .cost_usd
                    .map(|now| (now - cost.unwrap_or(0.0)).max(0.0)),
                ..figure.clone()
            },
            None => figure.clone(),
        })
        .collect();
    let mut sum = TokenCounts::default();
    for figure in &used {
        sum.add(&figure.tokens);
    }
    match &report.at_least {
        Some(turn) if sum.less_than(turn) => report.when_unknown.clone(),
        _ => used,
    }
}

/// Totals only grow. One that shrank or went missing means that the agent
/// began counting again, so all of what it reports now is new.
fn restarted(known: &HashMap<String, (TokenCounts, Option<f64>)>, totals: &[UsageFigure]) -> bool {
    known.iter().any(|(counter, (tokens, cost))| {
        totals
            .iter()
            .find(|figure| figure.counter == *counter)
            .is_none_or(|figure| {
                figure.tokens.less_than(tokens)
                    || matches!((figure.cost_usd, cost), (Some(now), Some(then)) if now + COST_ROUNDING < *then)
            })
    })
}

#[cfg(test)]
#[path = "usage_records_tests.rs"]
mod tests;
