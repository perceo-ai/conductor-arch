//! How long each of a chat's turns took.
//!
//! A client shows this under the answer that ends a turn. Every provider
//! leaves the figure somewhere else, so it is worked out here once: Claude's
//! result record states it, Codex records when a turn started and ended, and
//! for an ACP agent, whose protocol says neither, the daemon writes what it
//! measured into the record (`normalized_payload.duration_ms`).

use anyhow::Result;
use rusqlite::{params, Connection};
use std::collections::HashMap;

use crate::archcar::protocol::{ArchcarResponse, ArchcarTurnTiming};

/// The subtype of the record the daemon writes when it finds a turn whose
/// session is gone. When that was noticed says nothing about the work.
const RECOVERED: &str = "archcar/session-interrupted";

struct TurnRecord {
    /// Pairs a turn's start with its end.
    key: Option<String>,
    ended: bool,
    recovered: bool,
    timeline_seq: Option<i64>,
    at_ms: i64,
    stated_ms: Option<i64>,
}

/// The finished turns of a chat that ended at or after `from_seq`, oldest
/// first. A turn nothing timed is left out.
///
/// The durations add up: time two turns shared (a Codex subagent has turns
/// of its own, inside its parent's) is counted once, in the one that ended
/// last.
pub fn turn_timings(
    conn: &Connection,
    thread_id: i64,
    from_seq: i64,
) -> Result<Vec<ArchcarTurnTiming>> {
    // `raw_json` holds a whole answer on Claude's records, so it is opened
    // only for the turns asked about.
    let mut statement = conn.prepare_cached(
        "SELECT provider || ':' || COALESCE(provider_thread_id, '-') || ':' || provider_turn_id,
                phase IN ('completed', 'failed', 'declined', 'interrupted'),
                COALESCE(provider_subtype = ?3, 0),
                timeline_seq,
                occurred_at_ms,
                CASE WHEN phase IN ('completed', 'failed', 'declined', 'interrupted')
                      AND timeline_seq >= ?2
                     THEN COALESCE(
                       CASE WHEN json_valid(raw_json)
                            THEN CAST(json_extract(raw_json, '$.duration_ms') AS INTEGER) END,
                       CASE WHEN json_valid(normalized_payload_json)
                            THEN CAST(json_extract(normalized_payload_json, '$.duration_ms')
                                      AS INTEGER) END)
                END
         FROM provider_events
         WHERE kind = 'turn' AND chat_thread_id = ?1
         ORDER BY received_sequence, id",
    )?;
    let records = statement
        .query_map(params![thread_id, from_seq, RECOVERED], |row| {
            Ok(TurnRecord {
                key: row.get(0)?,
                ended: row.get(1)?,
                recovered: row.get(2)?,
                timeline_seq: row.get(3)?,
                at_ms: row.get(4)?,
                stated_ms: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut started = HashMap::<String, i64>::new();
    // When it ended, how long it took, where.
    let mut ended = Vec::<(i64, i64, i64)>::new();
    for record in records {
        if !record.ended {
            if let Some(key) = record.key {
                started.entry(key).or_insert(record.at_ms);
            }
            continue;
        }
        let Some(seq) = record.timeline_seq.filter(|seq| *seq >= from_seq) else {
            continue;
        };
        if record.recovered {
            continue;
        }
        let measured = || {
            let start = started.get(record.key.as_ref()?)?;
            Some(record.at_ms - start)
        };
        // A clock set back mid-turn leaves nothing to say.
        if let Some(took) = record.stated_ms.or_else(measured).filter(|took| *took >= 0) {
            ended.push((record.at_ms, took, seq));
        }
    }

    ended.sort_unstable();
    let mut counted_from = i64::MAX;
    let mut timings = Vec::with_capacity(ended.len());
    for (at_ms, took, ended_seq) in ended.into_iter().rev() {
        let start = at_ms - took;
        let own = at_ms.min(counted_from) - start;
        counted_from = counted_from.min(start);
        if let Ok(duration_ms @ 1..) = u64::try_from(own) {
            timings.push(ArchcarTurnTiming {
                ended_seq,
                duration_ms,
            });
        }
    }
    timings.sort_unstable_by_key(|timing| timing.ended_seq);
    Ok(timings)
}

/// Fill in the turns of a chat projection that is ready to send. Any other
/// response is left alone. A chat is worth showing without its times, so a
/// failed read costs only them.
pub(crate) fn add_turn_timings(db_path: &std::path::Path, response: &mut ArchcarResponse) {
    let ArchcarResponse::ChatProjection {
        thread_id,
        items,
        turns,
        ..
    } = response
    else {
        return;
    };
    let Some(from_seq) = items.iter().filter_map(|item| item.timeline_seq).min() else {
        return;
    };
    let read = Connection::open(db_path)
        .map_err(anyhow::Error::from)
        .and_then(|conn| turn_timings(&conn, *thread_id, from_seq));
    match read {
        Ok(read) => *turns = read,
        Err(err) => tracing::warn!(thread_id, %err, "turn durations unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    struct Chat {
        conn: Connection,
        next: i64,
    }

    impl Chat {
        fn new() -> Self {
            let conn = Connection::open_in_memory().unwrap();
            crate::storage::migrate_workspace_db(&conn).unwrap();
            conn.pragma_update(None, "foreign_keys", false).unwrap();
            Self { conn, next: 0 }
        }

        /// Store a record of `turn` and return its place in the timeline.
        fn record(&mut self, turn: &str, phase: &str, at_ms: i64, raw: Value, own: Value) -> i64 {
            self.next += 1;
            self.conn
                .execute(
                    "INSERT INTO provider_events (
                       identity_key, provider, provider_thread_id, provider_turn_id,
                       chat_thread_id, phase, kind, received_sequence, timeline_seq,
                       occurred_at_ms, normalized_payload_json, raw_json, schema_version,
                       adapter_version, created_at, updated_at)
                     VALUES (?1, 'codex', 't', ?2, 7, ?3, 'turn', ?1, ?1, ?4, ?5, ?6, 1,
                             'test', '', '')",
                    params![
                        self.next,
                        turn,
                        phase,
                        at_ms,
                        own.to_string(),
                        raw.to_string()
                    ],
                )
                .unwrap();
            self.next
        }

        fn timings(&self, from: i64) -> Vec<(i64, u64)> {
            turn_timings(&self.conn, 7, from)
                .unwrap()
                .into_iter()
                .map(|timing| (timing.ended_seq, timing.duration_ms))
                .collect()
        }
    }

    #[test]
    fn each_provider_is_timed_from_what_it_leaves() {
        let mut chat = Chat::new();
        // Claude states it on the result.
        let claude = chat.record(
            "a",
            "completed",
            10_000,
            json!({"duration_ms": 4_200}),
            json!({}),
        );
        // Codex starts and ends.
        chat.record("b", "started", 20_000, json!({}), json!({}));
        let codex = chat.record("b", "completed", 21_500, json!({}), json!({}));
        // ACP: what the daemon measured.
        let acp = chat.record(
            "c",
            "interrupted",
            40_000,
            json!({}),
            json!({"duration_ms": 900}),
        );
        // Nothing to go by.
        chat.record("d", "completed", 50_000, json!({}), json!({}));
        assert_eq!(
            chat.timings(0),
            [(claude, 4_200), (codex, 1_500), (acp, 900)]
        );
        // A window: the turns before it are not sent, and one that started
        // before it is still timed.
        assert_eq!(chat.timings(codex), [(codex, 1_500), (acp, 900)]);
    }

    #[test]
    fn time_two_turns_shared_is_counted_once() {
        let mut chat = Chat::new();
        chat.record("main", "started", 1_000, json!({}), json!({}));
        chat.record("helper", "started", 2_000, json!({}), json!({}));
        chat.record("helper", "completed", 5_000, json!({}), json!({}));
        let main = chat.record("main", "completed", 9_000, json!({}), json!({}));
        assert_eq!(chat.timings(0), [(main, 8_000)]);
    }

    #[test]
    fn a_turn_found_abandoned_or_run_backwards_has_no_time() {
        let mut chat = Chat::new();
        chat.record("a", "started", 1_000, json!({}), json!({}));
        let recovered = chat.record("a", "interrupted", 9_000_000, json!({}), json!({}));
        chat.conn
            .execute(
                "UPDATE provider_events SET provider_subtype = ?1 WHERE id = ?2",
                params![RECOVERED, recovered],
            )
            .unwrap();
        chat.record("b", "started", 50_000, json!({}), json!({}));
        chat.record("b", "completed", 40_000, json!({}), json!({}));
        assert!(chat.timings(0).is_empty());
    }
}
