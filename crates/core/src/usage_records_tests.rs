use super::*;
use serde_json::json;

const OPUS: &str = "claude-opus-fixture";
const HAIKU: &str = "claude-haiku-fixture";

fn store_with_chat(temp: &tempfile::TempDir) -> (WorkspaceStore, i64) {
    let store = WorkspaceStore::open(temp.path().join("state.db")).unwrap();
    store
        .conn
        .execute_batch(
            "INSERT INTO repositories
               (id, name, root_path, default_branch, workspace_parent_path, created_at, updated_at)
               VALUES (1, 'demo', '/made-up/demo', 'main', '/made-up', '1', '1');
             INSERT INTO workspaces
               (id, repository_id, name, path, branch, base_ref, port_base, status,
                created_at, updated_at)
               VALUES (1, 1, 'berlin', '/made-up/berlin', 'b', 'main', 1, 'active', '1', '1');
             INSERT INTO chat_threads
               (id, workspace_id, provider, title, status, created_at, updated_at)
               VALUES (1, 1, 'claude', 'Chat', 'active', '1', '1');",
        )
        .unwrap();
    (store, 1)
}

/// A `result` with running totals: `(model, input, output, cost)`.
fn result(turn_input: i64, totals: &[(&str, i64, i64, f64)]) -> Value {
    let by_model: serde_json::Map<String, Value> = totals
        .iter()
        .map(|(model, input, output, cost)| {
            let usage = json!({
                "inputTokens": input, "outputTokens": output, "cacheReadInputTokens": input * 10,
                "cacheCreationInputTokens": 0, "costUSD": cost, "contextWindow": 200_000,
            });
            ((*model).to_owned(), usage)
        })
        .collect();
    json!({
        "type": "result",
        "usage": {"input_tokens": turn_input, "output_tokens": 1},
        "modelUsage": by_model,
    })
}

fn claude(store: &WorkspaceStore, thread: i64, session: &str, resumed: bool, result: &Value) {
    let start = if resumed {
        ClaudeStart::JustResumed
    } else {
        ClaudeStart::New
    };
    if let Some(report) = claude_usage(result, session, Some(OPUS), start) {
        store.record_usage(thread, &report).unwrap();
    }
}

/// Every record as `(model, input, output, cost in thousandths)`, oldest first.
fn records(store: &WorkspaceStore) -> Vec<(String, i64, i64, Option<i64>)> {
    store
        .conn
        .prepare(
            "SELECT model, input_tokens, output_tokens, cost_usd FROM usage_records ORDER BY id",
        )
        .unwrap()
        .query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                row.get(1)?,
                row.get(2)?,
                row.get::<_, Option<f64>>(3)?
                    .map(|cost| (cost * 1000.0).round() as i64),
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn row(model: &str, input: i64, output: i64, cost: Option<i64>) -> (String, i64, i64, Option<i64>) {
    (model.to_owned(), input, output, cost)
}

#[test]
fn only_what_a_turn_added_is_recorded() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    claude(
        &store,
        thread,
        "s1",
        false,
        &result(100, &[(OPUS, 100, 10, 0.5)]),
    );
    // A sub-agent on another model joins in the second turn.
    let second = result(50, &[(OPUS, 150, 15, 0.75), (HAIKU, 40, 4, 0.01)]);
    claude(&store, thread, "s1", false, &second);
    // The same report again.
    claude(&store, thread, "s1", false, &second);
    // A turn after a resume goes on from the same totals.
    let third = result(7, &[(OPUS, 157, 16, 0.8), (HAIKU, 40, 4, 0.01)]);
    claude(&store, thread, "s1", true, &third);
    let mut found = records(&store);
    found[1..3].sort();
    assert_eq!(
        found,
        [
            row(OPUS, 100, 10, Some(500)),
            row(HAIKU, 40, 4, Some(10)),
            row(OPUS, 50, 5, Some(250)),
            row(OPUS, 7, 1, Some(50)),
        ]
    );
}

#[test]
fn totals_that_start_again_are_counted_from_zero() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    claude(
        &store,
        thread,
        "s1",
        false,
        &result(100, &[(OPUS, 100, 10, 0.5)]),
    );
    // Fewer tokens than before.
    claude(
        &store,
        thread,
        "s1",
        false,
        &result(30, &[(OPUS, 30, 3, 0.1)]),
    );
    // More tokens, but the model seen before is gone.
    claude(
        &store,
        thread,
        "s1",
        false,
        &result(90, &[(HAIKU, 90, 9, 0.2)]),
    );
    // `/clear` begins a new conversation in the same process.
    claude(
        &store,
        thread,
        "s2",
        false,
        &result(95, &[(HAIKU, 95, 9, 0.3)]),
    );
    assert_eq!(
        records(&store),
        [
            row(OPUS, 100, 10, Some(500)),
            row(OPUS, 30, 3, Some(100)),
            row(HAIKU, 90, 9, Some(200)),
            row(HAIKU, 95, 9, Some(300)),
        ]
    );
}

/// Claude saves its totals when it exits by itself. Killed, it goes on from
/// the ones it saved before, here those of the first turn.
#[test]
fn a_resume_after_a_kill_counts_only_its_own_turn() {
    for (own, total, output, cost) in [
        // Fewer than the 150 known.
        (30, 130, 11, 0.6),
        // More than those known, but less more than the turn used.
        (80, 180, 16, 0.9),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread) = store_with_chat(&temp);
        claude(
            &store,
            thread,
            "s1",
            false,
            &result(100, &[(OPUS, 100, 10, 0.5)]),
        );
        claude(
            &store,
            thread,
            "s1",
            false,
            &result(50, &[(OPUS, 150, 15, 0.75)]),
        );
        // `result` gives the turn 1 token of output.
        let after = result(own, &[(OPUS, total, output, cost)]);
        claude(&store, thread, "s1", true, &after);
        // From here on the totals can be compared again.
        let next = result(5, &[(OPUS, total + 5, output + 1, cost + 0.1)]);
        let report = claude_usage(&next, "s1", Some(OPUS), ClaudeStart::Resumed).unwrap();
        store.record_usage(thread, &report).unwrap();
        assert_eq!(
            records(&store),
            [
                row(OPUS, 100, 10, Some(500)),
                row(OPUS, 50, 5, Some(250)),
                row(OPUS, own, 1, None),
                row(OPUS, 5, 1, Some(100)),
            ]
        );
    }
}

#[test]
fn a_database_in_use_is_waited_for() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let other = WorkspaceStore::open(temp.path().join("state.db")).unwrap();
    other.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
    let writer = std::thread::spawn(move || {
        claude(
            &store,
            thread,
            "s1",
            false,
            &result(1, &[(OPUS, 1, 1, 0.1)]),
        );
        records(&store).len()
    });
    std::thread::sleep(std::time::Duration::from_millis(200));
    other
        .conn
        .execute_batch("UPDATE chat_threads SET title = 'Renamed'; COMMIT")
        .unwrap();
    assert_eq!(writer.join().unwrap(), 1);
}

#[test]
fn zeros_after_a_crash_change_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    claude(
        &store,
        thread,
        "s1",
        false,
        &result(100, &[(OPUS, 100, 10, 0.5)]),
    );
    claude(&store, thread, "s1", false, &result(0, &[]));
    claude(
        &store,
        thread,
        "s1",
        false,
        &result(0, &[(OPUS, 0, 0, 0.0)]),
    );
    claude(
        &store,
        thread,
        "s1",
        true,
        &result(20, &[(OPUS, 120, 12, 0.6)]),
    );
    assert_eq!(
        records(&store),
        [row(OPUS, 100, 10, Some(500)), row(OPUS, 20, 2, Some(100))]
    );
}

#[test]
fn a_chat_older_than_the_records_does_not_count_its_past_as_one_turn() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    // The first report after a resume covers turns nobody recorded: only the
    // turn's own figures count, and those come without a cost.
    claude(
        &store,
        thread,
        "s1",
        true,
        &result(7, &[(OPUS, 9_000, 900, 40.0)]),
    );
    claude(
        &store,
        thread,
        "s1",
        true,
        &result(5, &[(OPUS, 9_005, 902, 40.1)]),
    );
    assert_eq!(
        records(&store),
        [row(OPUS, 7, 1, None), row(OPUS, 5, 2, Some(100))]
    );
}

#[test]
fn a_claude_without_totals_by_model_still_counts_its_turn() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let old = json!({"type": "result", "total_cost_usd": 3.0,
        "usage": {"input_tokens": 4, "output_tokens": 3}});
    claude(&store, thread, "s1", false, &old);
    claude(&store, thread, "s1", false, &json!({"type": "result"}));
    assert_eq!(records(&store), [row(OPUS, 4, 3, None)]);
}

fn codex_update(thread: &str, total: (i64, i64), last: (i64, i64)) -> Value {
    let usage = |(input, output): (i64, i64)| {
        json!({"inputTokens": input, "cachedInputTokens": input / 2, "outputTokens": output,
            "reasoningOutputTokens": output / 2, "totalTokens": input + output})
    };
    json!({"method": "thread/tokenUsage/updated", "params": {"threadId": thread, "turnId": "t",
        "tokenUsage": {"total": usage(total), "last": usage(last), "modelContextWindow": 100_000}}})
}

fn codex_turn(method: &str, thread: &str) -> Value {
    json!({"method": method, "params": {"threadId": thread, "turn": {"id": "t"}}})
}

fn codex(store: &WorkspaceStore, thread: i64, messages: &[Value]) {
    let mut tracker = CodexUsageTracker::default();
    for message in messages {
        for report in tracker.observe(message, Some("main"), Some("gpt-fixture")) {
            store.record_usage(thread, &report).unwrap();
        }
    }
}

#[test]
fn codex_counts_a_turn_once_and_cached_input_apart() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let first = [
        codex_turn("turn/started", "main"),
        codex_update("main", (100, 10), (100, 10)),
        codex_update("main", (300, 30), (200, 20)),
        codex_turn("turn/completed", "main"),
        codex_turn("turn/completed", "main"),
    ];
    codex(&store, thread, &first);
    // A new process repeats the totals before its first turn.
    let resumed = [
        codex_update("main", (300, 30), (200, 20)),
        codex_turn("turn/started", "main"),
        codex_update("main", (340, 34), (40, 4)),
        codex_turn("turn/completed", "main"),
    ];
    codex(&store, thread, &resumed);
    assert_eq!(
        records(&store),
        [
            row("gpt-fixture", 150, 30, None),
            row("gpt-fixture", 20, 4, None)
        ]
    );
    let kinds: (i64, Option<i64>, i64) = store
        .conn
        .query_row(
            "SELECT cache_read_tokens, cache_write_tokens, thinking_tokens FROM usage_records",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    // This Codex does not mention cache writes: not the same as none.
    assert_eq!(kinds, (150, None, 15));
}

#[test]
fn an_older_codex_thread_counts_from_where_it_was_picked_up() {
    for repeats_totals in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread) = store_with_chat(&temp);
        let mut messages = vec![
            codex_turn("turn/started", "main"),
            codex_update("main", (5_040, 504), (40, 4)),
            codex_update("main", (5_060, 506), (20, 2)),
            codex_turn("turn/completed", "main"),
        ];
        if repeats_totals {
            messages.insert(0, codex_update("main", (5_000, 500), (900, 90)));
        }
        codex(&store, thread, &messages);
        assert_eq!(records(&store), [row("gpt-fixture", 30, 6, None)]);
    }
}

#[test]
fn codex_sub_agents_count_once_under_their_own_model() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let child = json!({"method": "thread/started",
        "params": {"thread": {"id": "child", "parentThreadId": "main", "model": "gpt-small"}}});
    codex(
        &store,
        thread,
        &[
            codex_turn("turn/started", "main"),
            codex_update("main", (100, 10), (100, 10)),
            child,
            codex_turn("turn/started", "child"),
            // It begins with a copy of its parent's conversation and totals.
            codex_update("child", (120, 12), (20, 2)),
            codex_turn("turn/completed", "child"),
            codex_turn("turn/started", "child"),
            codex_update("child", (160, 16), (40, 4)),
            // Still at work when the chat's own turn ends.
            codex_turn("turn/completed", "main"),
            codex_turn("turn/completed", "child"),
        ],
    );
    let mut found = records(&store);
    found.sort();
    assert_eq!(
        found,
        [
            row("gpt-fixture", 50, 10, None),
            row("gpt-small", 10, 2, None),
            row("gpt-small", 20, 4, None),
        ]
    );
}

#[test]
fn records_outlive_their_chat_workspace_and_repository() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    claude(
        &store,
        thread,
        "s1",
        false,
        &result(100, &[(OPUS, 100, 10, 0.5)]),
    );
    store.remove_repository("demo").unwrap();
    let kept: (Option<i64>, Option<i64>, String, String, String, i64) = store
        .conn
        .query_row(
            "SELECT thread_id, workspace_id, workspace, repository, agent, input_tokens
               FROM usage_records",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        kept,
        (
            None,
            None,
            "berlin".into(),
            "demo".into(),
            "claude".into(),
            100
        )
    );
    let totals: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM usage_totals", [], |row| row.get(0))
        .unwrap();
    assert_eq!(totals, 0);
}

#[test]
fn usage_of_a_chat_that_is_gone_is_not_an_error() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let report = claude_usage(
        &result(1, &[(OPUS, 1, 1, 0.1)]),
        "s1",
        None,
        ClaudeStart::New,
    )
    .unwrap();
    assert!(!store.record_usage(thread + 1, &report).unwrap());
    assert_eq!(records(&store), []);
}
