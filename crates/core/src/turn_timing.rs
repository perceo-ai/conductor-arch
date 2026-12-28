//! How long each of a chat's turns took, when it ended, and on which model.
//!
//! A client shows this under the answer that ends a turn. Every provider
//! leaves the figure somewhere else, so it is worked out here once: Claude's
//! result record states it, Codex records when a turn started and ended, and
//! for an ACP agent, whose protocol says neither, the daemon writes what it
//! measured into the record (`normalized_payload.duration_ms`).
//!
//! The model is what the agent said of that very turn, never what the chat is
//! set to: Claude names it on every answer, and for Codex the daemon notes on
//! the turn's end what it was started on. Usage records would not do. They
//! count sub-agents, and do not say which turn they are of.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashMap;

use crate::archcar::protocol::{ArchcarResponse, ArchcarTurnTiming};

/// The subtype of the record the daemon writes when it finds a turn whose
/// session is gone. When that was noticed says nothing about the work.
const RECOVERED: &str = "archcar/session-interrupted";

/// How much of a turn may be counted in the next one without its start being
/// wrong to a reader. A turn's end is timed when it is heard of, so two that
/// follow each other can seem to overlap a little.
const OVERLAP_UNSEEN_MS: i64 = 1_000;

struct TurnRecord {
    /// Pairs a turn's start with its end.
    key: Option<String>,
    ended: bool,
    recovered: bool,
    timeline_seq: Option<i64>,
    at_ms: i64,
    stated_ms: Option<i64>,
    /// What the daemon noted.
    model: Option<String>,
    /// Claude's own end of a turn, whose answers name their model.
    claude: bool,
    received: i64,
}

/// A turn that ended. Ordered by when.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Ended {
    at_ms: i64,
    took: i64,
    seq: i64,
    model: Option<String>,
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
                END,
                CASE WHEN timeline_seq >= ?2 AND json_valid(normalized_payload_json)
                     THEN json_extract(normalized_payload_json, '$.model') END,
                CASE WHEN timeline_seq >= ?2 AND json_valid(raw_json)
                     THEN COALESCE(json_extract(raw_json, '$.type') = 'result', 0)
                     ELSE 0 END,
                received_sequence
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
                model: row.get(6)?,
                claude: row.get(7)?,
                received: row.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut started = HashMap::<String, i64>::new();
    let mut ended = Vec::<Ended>::new();
    // Where the turn before the one at hand ended.
    let mut before = 0;
    for record in records {
        if !record.ended {
            if let Some(key) = record.key {
                started.entry(key).or_insert(record.at_ms);
            }
            continue;
        }
        let after = std::mem::replace(&mut before, record.received);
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
            let model = match record.model {
                None if record.claude => {
                    claude_answered_with(conn, thread_id, after, record.received)?
                }
                noted => noted,
            };
            ended.push(Ended {
                at_ms: record.at_ms,
                took,
                seq,
                model,
            });
        }
    }

    ended.sort_unstable();
    let mut counted_from = i64::MAX;
    let mut timings = Vec::with_capacity(ended.len());
    for turn in ended.into_iter().rev() {
        let start = turn.at_ms - turn.took;
        let own = turn.at_ms.min(counted_from) - start;
        counted_from = counted_from.min(start);
        if let Ok(duration_ms @ 1..) = u64::try_from(own) {
            timings.push(ArchcarTurnTiming {
                ended_seq: turn.seq,
                duration_ms,
                // A reader takes the one from the other to know when it
                // began, which is right only for a turn counted in full.
                ended_at_ms: (turn.took - own <= OVERLAP_UNSEEN_MS).then_some(turn.at_ms),
                model: turn.model,
            });
        }
    }
    timings.sort_unstable_by_key(|timing| timing.ended_seq);
    Ok(timings)
}

/// The model of Claude's last answer between two records of a chat. Not a
/// sub-agent's, which has a parent, nor a message Claude Code wrote itself.
fn claude_answered_with(
    conn: &Connection,
    thread_id: i64,
    after: i64,
    before: i64,
) -> Result<Option<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT json_extract(raw_json, '$.message.model') AS model
         FROM provider_events
         WHERE chat_thread_id = ?1 AND received_sequence > ?2 AND received_sequence < ?3
           AND parent_provider_item_id IS NULL AND phase <> 'delta'
           AND CASE WHEN json_valid(raw_json)
                    THEN json_extract(raw_json, '$.type') = 'assistant'
                     AND json_extract(raw_json, '$.message.model') <> '<synthetic>'
                    ELSE 0 END
         ORDER BY received_sequence DESC, id DESC
         LIMIT 1",
    )?;
    Ok(statement
        .query_row(params![thread_id, after, before], |row| row.get(0))
        .optional()?)
}

/// A moment, given in milliseconds since 1970, in this machine's own time:
/// `2026-03-04 15:40`. SQLite knows the time zone rules.
pub fn local_time(at_ms: i64) -> Option<String> {
    let conn = Connection::open_in_memory().ok()?;
    conn.query_row(
        "SELECT strftime('%Y-%m-%d %H:%M', ?1, 'unixepoch', 'localtime')",
        [at_ms.div_euclid(1_000)],
        |row| row.get(0),
    )
    .ok()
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

        /// An answer of Claude's, or of the sub-agent `parent` started.
        fn answer(&mut self, model: &str, parent: Option<&str>) {
            self.next += 1;
            let raw = json!({"type": "assistant", "message": {"model": model}});
            self.conn
                .execute(
                    "INSERT INTO provider_events (
                       identity_key, provider, parent_provider_item_id, chat_thread_id,
                       phase, kind, received_sequence, timeline_seq, occurred_at_ms,
                       normalized_payload_json, raw_json, schema_version,
                       adapter_version, created_at, updated_at)
                     VALUES (?1, 'claude', ?2, 7, 'completed', 'assistant_output', ?1, ?1,
                             0, '{}', ?3, 1, 'test', '', '')",
                    params![self.next, parent, raw.to_string()],
                )
                .unwrap();
        }

        /// The end of a turn of Claude's that took a second.
        fn result(&mut self, at_ms: i64) {
            let raw = json!({"type": "result", "duration_ms": 1_000});
            self.record("r", "completed", at_ms, raw, json!({}));
        }

        fn models(&self, from: i64) -> Vec<Option<String>> {
            let timings = turn_timings(&self.conn, 7, from).unwrap();
            timings.into_iter().map(|timing| timing.model).collect()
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
    fn a_turn_names_the_model_of_the_main_agents_last_answer() {
        let mut chat = Chat::new();
        chat.answer("small", None);
        chat.answer("large", None);
        // Sub-agents write more, and may still be writing at the end.
        for _ in 0..5 {
            chat.answer("helper", Some("tool"));
        }
        chat.answer("<synthetic>", None);
        chat.result(10_000);
        // At once after it, on another model.
        chat.answer("small", None);
        chat.result(11_000);
        // Stopped before it said anything.
        chat.result(12_000);
        let large = Some("large".to_owned());
        let small = Some("small".to_owned());
        assert_eq!(chat.models(0), [large, small.clone(), None]);
        // The first turn asked for is told from the one before it, too.
        let last = chat.next;
        assert_eq!(chat.models(last), [None]);
        assert_eq!(chat.models(last - 1), [small, None]);
    }

    #[test]
    fn a_model_the_daemon_noted_is_the_turns() {
        let mut chat = Chat::new();
        for (turn, own) in [("a", json!({"model": "large"})), ("b", json!({}))] {
            let at = chat.next * 1_000;
            chat.record(turn, "started", at, json!({}), json!({}));
            chat.record(turn, "completed", at + 500, json!({}), own);
        }
        assert_eq!(chat.models(0), [Some("large".to_owned()), None]);
    }

    #[test]
    fn a_turn_counted_in_part_does_not_say_when_it_ended() {
        let mut chat = Chat::new();
        chat.record("main", "started", 0, json!({}), json!({}));
        chat.record("helper", "started", 5_000, json!({}), json!({}));
        chat.record("main", "completed", 10_000, json!({}), json!({}));
        chat.record("helper", "completed", 20_000, json!({}), json!({}));
        let timings = turn_timings(&chat.conn, 7, 0).unwrap();
        let said = timings.iter().map(|t| (t.duration_ms, t.ended_at_ms));
        assert_eq!(
            said.collect::<Vec<_>>(),
            [(5_000, None), (15_000, Some(20_000))]
        );
    }

    #[test]
    fn a_turn_heard_of_late_still_says_when_it_ended() {
        let mut chat = Chat::new();
        let ends = |at_ms| (at_ms, json!({"duration_ms": 5_000}));
        // The second began before the first was heard to have ended.
        for (at_ms, raw) in [ends(10_020), ends(15_000)] {
            chat.record("r", "completed", at_ms, raw, json!({}));
        }
        let timings = turn_timings(&chat.conn, 7, 0).unwrap();
        let said = timings.iter().map(|t| (t.duration_ms, t.ended_at_ms));
        assert_eq!(
            said.collect::<Vec<_>>(),
            [(4_980, Some(10_020)), (5_000, Some(15_000))]
        );
    }

    #[test]
    fn an_older_service_says_only_how_long() {
        let old = r#"{"ended_seq":3,"duration_ms":40}"#;
        let timing: ArchcarTurnTiming = serde_json::from_str(old).unwrap();
        assert_eq!((timing.ended_at_ms, &timing.model), (None, &None));
        assert_eq!(serde_json::to_string(&timing).unwrap(), old);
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
