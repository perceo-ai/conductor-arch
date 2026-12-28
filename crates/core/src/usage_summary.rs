//! What was used over the last days, added up by day, agent, model, workspace
//! or chat. Every surface shows these figures; none adds up its own.

use std::collections::HashMap;

use anyhow::Result;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::chat_usage::UsageTokens;
use crate::usage_prices::{estimated_cost_micros, price_list, PriceList};
use crate::workspace::WorkspaceStore;

/// The longest period: a year and a day.
pub const MAX_DAYS: u32 = 366;
/// Rows returned. The totals always cover everything.
const MAX_ROWS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageGroup {
    Day,
    Agent,
    Model,
    Workspace,
    Chat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSummary {
    pub days: u32,
    pub by: UsageGroup,
    /// The first day covered (`YYYY-MM-DD`), in the time zone of the machine
    /// the service runs on. The last one is today.
    pub since: String,
    /// The day of the oldest record (`YYYY-MM-DD`), in the same time zone.
    /// What agents used before it is not known. `None` with no records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counted_since: Option<String>,
    pub total: UsageSum,
    /// By day: every day, oldest first. Otherwise the most expensive first.
    pub rows: Vec<UsageRow>,
    /// Rows left out because there are too many. `total` includes them.
    #[serde(default)]
    pub rows_left_out: usize,
    /// Agents that had a chat in this time and report no figures.
    #[serde(default)]
    pub not_reported: Vec<String>,
    /// The price list behind the costs that agents do not state themselves.
    pub prices: PriceList,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageRow {
    /// The day, agent, model, workspace or chat title. `None` for a model that
    /// was not stated and for chats that no longer exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// For a workspace, the name of its repository; for a chat, of its workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<i64>,
    /// The workspace is gone; its name is the one it had.
    #[serde(default)]
    pub deleted: bool,
    pub sum: UsageSum,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageSum {
    pub tokens: UsageTokens,
    /// Millionths of a US dollar at pay-per-use prices: the agent's own
    /// estimate, or tokens times the price list. `None` when nothing has a
    /// price. On a subscription this is not what the person pays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_micros: Option<i64>,
    /// Whether the cost covers all of `tokens`.
    pub cost_complete: bool,
    /// Whether every turn counted here is counted in full. The first turn of
    /// a Claude chat after its agent was killed leaves out its sub-agents.
    #[serde(default = "yes")]
    pub tokens_complete: bool,
    /// Whether every agent counted here reports its cache writes.
    #[serde(default = "yes")]
    pub cache_write_complete: bool,
}

/// What an older service, which does not say, is taken to mean.
pub(crate) const fn yes() -> bool {
    true
}

/// Nothing used, and nothing missing from that.
impl Default for UsageSum {
    fn default() -> Self {
        Self {
            tokens: UsageTokens::default(),
            estimated_cost_micros: None,
            cost_complete: true,
            tokens_complete: true,
            cache_write_complete: true,
        }
    }
}

/// Missing only when it is missing on both sides.
fn add_known(one: Option<i64>, two: Option<i64>) -> Option<i64> {
    match (one, two) {
        (None, None) => None,
        (one, two) => Some(one.unwrap_or(0) + two.unwrap_or(0)),
    }
}

impl UsageTokens {
    pub fn add(&mut self, other: &Self) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write = add_known(self.cache_write, other.cache_write);
        self.output += other.output;
        self.thinking = add_known(self.thinking, other.thinking);
    }

    /// `thinking` is part of `output`.
    pub fn total(&self) -> i64 {
        self.input + self.cache_read + self.cache_write.unwrap_or(0) + self.output
    }
}

impl UsageSum {
    fn add(&mut self, part: &Self) {
        self.tokens.add(&part.tokens);
        self.estimated_cost_micros =
            add_known(self.estimated_cost_micros, part.estimated_cost_micros);
        self.cost_complete &= part.cost_complete;
        self.tokens_complete &= part.tokens_complete;
        self.cache_write_complete &= part.cache_write_complete;
    }
}

/// Columns that add up the records of one model, for [`sum_from`]. The table
/// `usage_records` goes by the name `u`.
pub(crate) const SUM_COLUMNS: &str = "u.model, cost_usd IS NOT NULL,
    SUM(input_tokens), SUM(cache_read_tokens), SUM(cache_write_tokens), SUM(output_tokens),
    SUM(thinking_tokens), SUM(cost_usd),
    COUNT(cache_write_tokens) = COUNT(*), SUM(u.agent = 'claude' AND cost_usd IS NULL) = 0";
/// Records with and without a stated cost are added up apart, because only the
/// latter need the price list.
pub(crate) const SUM_GROUP: &str = "u.model, cost_usd IS NOT NULL";

pub(crate) fn sum_from(row: &rusqlite::Row<'_>, first: usize) -> rusqlite::Result<UsageSum> {
    let model: Option<String> = row.get(first)?;
    let stated: bool = row.get(first + 1)?;
    let tokens = UsageTokens {
        input: row.get(first + 2)?,
        cache_read: row.get(first + 3)?,
        cache_write: row.get(first + 4)?,
        output: row.get(first + 5)?,
        thinking: row.get(first + 6)?,
    };
    let cost = if stated {
        row.get::<_, Option<f64>>(first + 7)?
            .map(|dollars| (dollars * 1_000_000.0).round() as i64)
    } else {
        model.and_then(|model| estimated_cost_micros(&model, &tokens))
    };
    Ok(UsageSum {
        tokens,
        estimated_cost_micros: cost,
        cost_complete: cost.is_some(),
        // Claude's running totals come with a cost. Without one, only the
        // turn's own figures were known (see `usage_records.rs`).
        tokens_complete: row.get(first + 9)?,
        cache_write_complete: row.get(first + 8)?,
    })
}

pub(crate) fn sum_up(parts: impl IntoIterator<Item = UsageSum>) -> UsageSum {
    parts
        .into_iter()
        .fold(UsageSum::default(), |mut sum, part| {
            sum.add(&part);
            sum
        })
}

#[derive(PartialEq, Eq, Hash)]
struct RowKey {
    name: Option<String>,
    parent: Option<String>,
    thread_id: Option<i64>,
    /// Two workspaces may have had the same name.
    id: Option<i64>,
    deleted: bool,
}

impl WorkspaceStore {
    pub fn usage_summary(&self, days: u32, by: UsageGroup) -> Result<UsageSummary> {
        anyhow::ensure!(
            (1..=MAX_DAYS).contains(&days),
            "days must be between 1 and {MAX_DAYS}"
        );
        // Days begin at midnight here, also across a change of the clocks, so
        // SQLite works them out rather than counting 86,400 seconds. Where the
        // clocks skip midnight itself (Cairo, Beirut), `from` is an hour
        // early, so the query compares the day as well.
        let back = format!("-{} days", days - 1);
        let (since, from): (String, i64) = self.conn.query_row(
            "SELECT date('now', 'localtime', ?1),
                    CAST(strftime('%s', date('now', 'localtime', ?1), 'utc') AS INTEGER)",
            [&back],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;

        // name, parent, thread, id, deleted
        let key = match by {
            UsageGroup::Day => "date(u.recorded_at, 'unixepoch', 'localtime'), NULL, NULL, NULL, 0",
            UsageGroup::Agent => "u.agent, NULL, NULL, NULL, 0",
            UsageGroup::Model => "u.model, NULL, NULL, NULL, 0",
            UsageGroup::Workspace => {
                "COALESCE(w.name, u.workspace), u.repository, NULL, u.workspace_id,
                 u.workspace_id IS NULL"
            }
            UsageGroup::Chat => {
                "t.title, CASE WHEN t.id IS NULL THEN NULL ELSE COALESCE(w.name, u.workspace) END,
                 t.id, NULL, t.id IS NULL"
            }
        };
        let mut groups: HashMap<RowKey, UsageSum> = HashMap::new();
        let mut statement = self.conn.prepare(&format!(
            "SELECT {key}, {SUM_COLUMNS} FROM usage_records u
               LEFT JOIN workspaces w ON w.id = u.workspace_id
               LEFT JOIN chat_threads t ON t.id = u.thread_id
              WHERE u.recorded_at >= ?1
                AND date(u.recorded_at, 'unixepoch', 'localtime') >= ?2
              GROUP BY 1, 2, 3, 4, 5, {SUM_GROUP}"
        ))?;
        let mut found = statement.query(params![from, since])?;
        while let Some(row) = found.next()? {
            let key = RowKey {
                name: row.get(0)?,
                parent: row.get(1)?,
                thread_id: row.get(2)?,
                id: row.get(3)?,
                deleted: row.get(4)?,
            };
            let part = sum_from(row, 5)?;
            groups.entry(key).or_default().add(&part);
        }

        let total = sum_up(groups.values().cloned());
        let mut rows: Vec<UsageRow> = if by == UsageGroup::Day {
            self.days_since(&since)?
                .into_iter()
                .map(|day| {
                    let key = RowKey {
                        name: Some(day.clone()),
                        parent: None,
                        thread_id: None,
                        id: None,
                        deleted: false,
                    };
                    UsageRow {
                        name: Some(day),
                        parent: None,
                        thread_id: None,
                        deleted: false,
                        sum: groups.remove(&key).unwrap_or_default(),
                    }
                })
                .collect()
        } else {
            groups
                .into_iter()
                .map(|(key, sum)| UsageRow {
                    name: key.name,
                    parent: key.parent,
                    thread_id: key.thread_id,
                    deleted: key.deleted,
                    sum,
                })
                .collect()
        };
        let mut rows_left_out = 0;
        if by != UsageGroup::Day {
            rows.sort_by(|a, b| {
                (b.sum.estimated_cost_micros, b.sum.tokens.total())
                    .cmp(&(a.sum.estimated_cost_micros, a.sum.tokens.total()))
                    .then_with(|| (&a.name, a.thread_id).cmp(&(&b.name, b.thread_id)))
            });
            rows_left_out = rows.len().saturating_sub(MAX_ROWS);
            rows.truncate(MAX_ROWS);
        }
        Ok(UsageSummary {
            days,
            by,
            since,
            counted_since: self.usage_counted_since()?,
            total,
            rows,
            rows_left_out,
            not_reported: self.agents_without_figures(from)?,
            prices: price_list(),
        })
    }

    fn usage_counted_since(&self) -> Result<Option<String>> {
        Ok(self.conn.query_row(
            "SELECT date(MIN(recorded_at), 'unixepoch', 'localtime') FROM usage_records",
            [],
            |row| row.get(0),
        )?)
    }

    fn days_since(&self, since: &str) -> Result<Vec<String>> {
        Ok(self
            .conn
            .prepare(
                "WITH RECURSIVE days(day) AS (
                   SELECT ?1 UNION ALL
                   SELECT date(day, '+1 day') FROM days WHERE day < date('now', 'localtime'))
                 SELECT day FROM days",
            )?
            .query_map([since], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    fn agents_without_figures(&self, from: i64) -> Result<Vec<String>> {
        Ok(self
            .conn
            .prepare(
                "SELECT DISTINCT provider FROM chat_threads
                  WHERE CAST(updated_at AS INTEGER) >= ?1
                    AND provider NOT IN ('claude', 'codex', 'shell')
                    AND provider NOT IN (SELECT agent FROM usage_records)
                  ORDER BY provider",
            )?
            .query_map([from], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
#[path = "usage_summary_tests.rs"]
mod tests;
