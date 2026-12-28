use super::*;
use crate::provider_events::{
    ProviderEventDraft, ProviderEventKind, ProviderEventPhase, ProviderEventStore,
};
use crate::provider_projection::provider_chat_projection_from_records;
use serde_json::json;

const LIMITS: [usize; 9] = [0, 1, 2, 3, 5, 8, 20, 150, usize::MAX];

struct Fixture {
    _temp: tempfile::TempDir,
    db: PathBuf,
    store: ProviderEventStore,
}

fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("state.db");
    let conn = Connection::open(&db).unwrap();
    crate::storage::configure_workspace_db(&conn).unwrap();
    crate::storage::migrate_workspace_db(&conn).unwrap();
    conn.execute(
        "INSERT INTO repositories (
            id, name, root_path, default_branch, remote_name, workspace_parent_path, created_at, updated_at
         ) VALUES (1, 'repo', ?1, 'main', 'origin', ?2, '1', '1')",
        params![
            temp.path().join("repo").display().to_string(),
            temp.path().join("workspaces").display().to_string(),
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO workspaces (
            id, repository_id, name, path, branch, base_ref, port_base, status, created_at, updated_at
         ) VALUES (1, 1, 'berlin', ?1, 'feature/berlin', 'main', 3000, 'active', '1', '1')",
        [temp.path().join("workspaces/berlin").display().to_string()],
    )
    .unwrap();
    for thread_id in [1, 2] {
        conn.execute(
            "INSERT INTO chat_threads (id, workspace_id, provider, title, status, created_at, updated_at)
             VALUES (?1, 1, 'claude', 'Claude', 'active', '1', '1')",
            [thread_id],
        )
        .unwrap();
    }
    let store = ProviderEventStore::new(&db);
    Fixture {
        _temp: temp,
        db,
        store,
    }
}

struct Event {
    item: String,
    kind: ProviderEventKind,
    subtype: Option<&'static str>,
    phase: ProviderEventPhase,
    parent: Option<String>,
    body: String,
    turn: Option<String>,
    raw: serde_json::Value,
    at: u64,
}

fn event(item: &str, kind: ProviderEventKind, phase: ProviderEventPhase, body: &str) -> Event {
    Event {
        item: item.to_owned(),
        kind,
        subtype: None,
        phase,
        parent: None,
        body: body.to_owned(),
        turn: None,
        raw: json!({}),
        at: 1_000,
    }
}

fn draft(thread_id: i64, event: &Event) -> ProviderEventDraft {
    ProviderEventDraft {
        provider: "claude".to_owned(),
        provider_event_id: None,
        provider_item_id: Some(event.item.clone()),
        provider_thread_id: Some("session".to_owned()),
        provider_turn_id: event.turn.clone(),
        parent_provider_item_id: event.parent.clone(),
        parent_provider_thread_id: None,
        workspace_id: Some(1),
        chat_thread_id: Some(thread_id),
        process_id: None,
        phase: event.phase,
        kind: event.kind,
        provider_subtype: event.subtype.map(str::to_owned),
        provider_sequence: None,
        occurred_at_ms: event.at,
        normalized_payload: json!({"title": event.item, "body": event.body}),
        raw_json: event.raw.clone(),
        schema_version: 1,
        adapter_version: "test".to_owned(),
    }
}

fn expected(store: &ProviderEventStore, thread_id: i64, limit: usize) -> IndexedWindow {
    let records = store.list_for_chat_thread(thread_id).unwrap();
    let items = chat_timeline_items(provider_chat_projection_from_records(&records));
    let (items, total_top_level, active_subagent_count, leading_user_turn) =
        crate::projection_window::window_provider_items(items, Some(limit));
    IndexedWindow {
        items: items.into_iter().map(archcar_projection_item).collect(),
        total_top_level,
        active_subagent_count,
        leading_user_turn,
    }
}

fn indexed(db: &Path, thread_id: i64, limit: usize) -> Option<IndexedWindow> {
    let mut conn = Connection::open(db).unwrap();
    load_window(&mut conn, thread_id, limit).unwrap()
}

#[track_caller]
fn assert_matches(fixture: &Fixture, thread_id: i64, context: &str) {
    for limit in LIMITS {
        let got = indexed(&fixture.db, thread_id, limit)
            .unwrap_or_else(|| panic!("{context}: index not current (limit {limit})"));
        assert_eq!(
            got,
            expected(&fixture.store, thread_id, limit),
            "{context}: limit {limit}"
        );
    }
}

/// What Claude reports while it waits to ask the API again.
fn retry(item: &str) -> Event {
    let mut e = event(
        item,
        ProviderEventKind::LimitFailure,
        ProviderEventPhase::Progress,
        "overloaded",
    );
    e.subtype = Some("api_retry");
    e
}

/// A small deterministic generator.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, items: &'a [String]) -> Option<&'a String> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }
}

/// A chat with users (and their echoes), streamed assistant text, turns,
/// subagent cards nesting tools and further subagents, background tasks that
/// fold into their Agent cards (some written before the card), orphans and
/// parent cycles.
fn random_event(
    rng: &mut Rng,
    step: usize,
    pool: &mut Vec<String>,
    agents: &mut Vec<String>,
) -> Event {
    use ProviderEventKind as K;
    use ProviderEventPhase as P;
    let phase = |rng: &mut Rng| match rng.below(4) {
        0 => P::Started,
        1 => P::Delta,
        2 => P::Completed,
        _ => P::Failed,
    };
    let reuse = rng.below(3) == 0 && !pool.is_empty();
    let mut e = match rng.below(11) {
        0 | 1 => {
            let bodies = ["hello", "again", "hello", "", "different"];
            let item = if reuse && rng.below(2) == 0 {
                pool[rng.below(pool.len())].clone()
            } else {
                format!("user-{step}")
            };
            event(
                &item,
                K::UserInput,
                P::Completed,
                bodies[rng.below(bodies.len())],
            )
        }
        2 | 3 => {
            let bodies = ["", "thinking out loud", "done", "hello"];
            let item = if reuse {
                pool[rng.below(pool.len())].clone()
            } else {
                format!("assistant-{step}")
            };
            let p = phase(rng);
            event(
                &item,
                K::AssistantOutput,
                p,
                bodies[rng.below(bodies.len())],
            )
        }
        4 => {
            let item = format!("agent-{step}");
            agents.push(item.clone());
            let mut e = event(
                &item,
                K::SubagentCollaboration,
                P::Started,
                "Working in the background.",
            );
            e.phase = if rng.below(2) == 0 {
                P::Started
            } else {
                P::Completed
            };
            e
        }
        5 | 6 => {
            let item = if reuse {
                pool[rng.below(pool.len())].clone()
            } else {
                format!("tool-{step}")
            };
            let p = phase(rng);
            event(&item, K::Tool, p, "ls -la")
        }
        7 => {
            let target = rng
                .pick(agents)
                .cloned()
                .unwrap_or_else(|| format!("agent-{}", step + 3));
            let item = format!("task-{}", rng.below(6));
            let mut e = event(&item, K::GoalTask, phase(rng), "subagent report");
            e.subtype = Some(crate::provider_projection::BACKGROUND_AGENT_TASK_SUBTYPE);
            e.raw = json!({"tool_use_id": target});
            e
        }
        8 => {
            let turn = format!("turn-{}", rng.below(4));
            let mut e = event(&turn, K::Turn, phase(rng), "");
            e.turn = Some(turn);
            e.at = 1_000 + step as u64 * 250;
            e
        }
        9 => retry(&format!("retry-{step}")),
        _ => {
            let mut e = event(
                &format!("nested-{step}"),
                K::SubagentCollaboration,
                P::Started,
                "nested transcript text",
            );
            e.subtype = Some("nested_transcript");
            e
        }
    };
    if e.kind != K::UserInput && e.kind != K::Turn {
        e.parent = match rng.below(5) {
            0 | 1 => None,
            2 => rng.pick(agents).cloned(),
            3 => rng.pick(pool).cloned(),
            _ => Some("missing-parent".to_owned()),
        };
        if e.parent.as_deref() == Some(e.item.as_str()) && rng.below(2) == 0 {
            e.parent = None;
        }
    }
    if !pool.contains(&e.item) {
        pool.push(e.item.clone());
    }
    e
}

#[test]
fn full_build_matches_the_projection_at_every_limit() {
    for seed in 1..=6u64 {
        let fixture = fixture();
        let mut rng = Rng(seed);
        let (mut pool, mut agents) = (Vec::new(), Vec::new());
        for step in 0..180 {
            let e = random_event(&mut rng, step, &mut pool, &mut agents);
            fixture.store.upsert_event(&draft(1, &e)).unwrap();
        }
        assert!(indexed(&fixture.db, 1, 10).is_none(), "never built");
        assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::Built);
        assert_matches(&fixture, 1, &format!("seed {seed} build"));
        assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::Current);
    }
}

#[test]
fn event_writes_keep_the_index_current_in_their_own_transaction() {
    let seeds: u64 = std::env::var("PROJECTION_FUZZ_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(6);
    for seed in 11..11 + seeds {
        let fixture = fixture();
        let mut rng = Rng(seed);
        let (mut pool, mut agents) = (Vec::new(), Vec::new());
        for step in 0..20 {
            let e = random_event(&mut rng, step, &mut pool, &mut agents);
            fixture.store.upsert_event(&draft(1, &e)).unwrap();
        }
        assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::Built);
        for step in 20..200 {
            let e = random_event(&mut rng, step, &mut pool, &mut agents);
            fixture.store.upsert_event(&draft(1, &e)).unwrap();
            // Checking every limit after every write is slow in debug; the
            // full check runs every few steps and the newest window always.
            if step % 7 == 0 {
                assert_matches(&fixture, 1, &format!("seed {seed} step {step}"));
            } else {
                assert_eq!(
                    indexed(&fixture.db, 1, 5),
                    Some(expected(&fixture.store, 1, 5)),
                    "seed {seed} step {step}"
                );
            }
        }
        assert_matches(&fixture, 1, &format!("seed {seed} end"));
    }
}

#[test]
fn writes_that_bypass_the_store_make_a_miss_then_catch_up() {
    let fixture = fixture();
    let mut rng = Rng(99);
    let (mut pool, mut agents) = (Vec::new(), Vec::new());
    for step in 0..120 {
        let e = random_event(&mut rng, step, &mut pool, &mut agents);
        fixture.store.upsert_event(&draft(1, &e)).unwrap();
    }
    assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::Built);
    let conn = Connection::open(&fixture.db).unwrap();
    // A delete, an edit and a fork-style move to another chat, none of which
    // goes through the event store.
    conn.execute_batch(
        "DELETE FROM provider_events WHERE id IN (
            SELECT id FROM provider_events WHERE chat_thread_id = 1 ORDER BY id LIMIT 5
         );
         UPDATE provider_events SET normalized_payload_json = '{\"title\":\"x\",\"body\":\"edited\"}'
         WHERE id IN (SELECT id FROM provider_events WHERE chat_thread_id = 1 ORDER BY id DESC LIMIT 3);
         UPDATE provider_events SET chat_thread_id = 2
         WHERE id IN (SELECT id FROM provider_events WHERE chat_thread_id = 1 ORDER BY id LIMIT 4 OFFSET 20);",
    )
    .unwrap();
    assert!(
        indexed(&fixture.db, 1, 10).is_none(),
        "stale index is a miss"
    );
    assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::CaughtUp);
    assert_matches(&fixture, 1, "after catch-up");
    assert_eq!(rebuild_thread(&fixture.db, 2).unwrap(), Rebuild::Built);
    assert_matches(&fixture, 2, "the chat the events moved to");
}

#[test]
fn writes_during_a_build_are_replayed_before_it_is_served() {
    let fixture = fixture();
    let mut rng = Rng(7);
    let (mut pool, mut agents) = (Vec::new(), Vec::new());
    for step in 0..80 {
        let e = random_event(&mut rng, step, &mut pool, &mut agents);
        fixture.store.upsert_event(&draft(1, &e)).unwrap();
    }
    // Tracking on, as the build does before its snapshot; then writes land
    // while there is no usable index.
    Connection::open(&fixture.db)
        .unwrap()
        .execute(
            "UPDATE chat_projection_state SET tracking = 1 WHERE thread_id = 1",
            [],
        )
        .unwrap();
    for step in 80..120 {
        let e = random_event(&mut rng, step, &mut pool, &mut agents);
        fixture.store.upsert_event(&draft(1, &e)).unwrap();
        assert!(indexed(&fixture.db, 1, 3).is_none());
    }
    assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::Built);
    assert_matches(&fixture, 1, "after build");
}

/// `clear_abandoned_builds` must never clear a build this process has
/// mid-flight -- `in_flight_thread_ids` is how it tells a build left behind
/// by an earlier process from one it is still running itself.
#[test]
fn clear_abandoned_builds_does_not_clear_a_build_this_process_has_queued() {
    let fixture = fixture();
    let mut rng = Rng(5);
    let (mut pool, mut agents) = (Vec::new(), Vec::new());
    for step in 0..10 {
        let e = random_event(&mut rng, step, &mut pool, &mut agents);
        fixture.store.upsert_event(&draft(1, &e)).unwrap();
    }
    // Tracking on, no indexed version yet: looks abandoned unless this
    // process's own queue says otherwise.
    Connection::open(&fixture.db)
        .unwrap()
        .execute(
            "UPDATE chat_projection_state SET tracking = 1, indexed_version = NULL \
             WHERE thread_id = 1",
            [],
        )
        .unwrap();
    {
        let (lock, _ready) = queue();
        lock.lock().unwrap().queued.insert((fixture.db.clone(), 1));
    }
    let cleared = clear_abandoned_builds(&fixture.db);
    {
        let (lock, _ready) = queue();
        lock.lock().unwrap().queued.remove(&(fixture.db.clone(), 1));
    }
    cleared.unwrap();
    let tracking: i64 = Connection::open(&fixture.db)
        .unwrap()
        .query_row(
            "SELECT tracking FROM chat_projection_state WHERE thread_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        tracking, 1,
        "a build this process has queued must survive the sweep"
    );
}

/// Queuing the build before `clear_abandoned_builds` is even called (as
/// `clear_abandoned_builds_does_not_clear_a_build_this_process_has_queued`
/// does) cannot tell the stale-id `SELECT` and the `in_flight_thread_ids`
/// read apart -- the entry is in the queue for both, whichever runs first.
/// This test lands the queue entry *inside* that gap instead, so it only
/// survives the sweep if `in_flight_thread_ids` is read after the `SELECT`.
#[test]
fn clear_abandoned_builds_does_not_clear_a_build_queued_in_the_gap() {
    let fixture = fixture();
    let mut rng = Rng(9);
    let (mut pool, mut agents) = (Vec::new(), Vec::new());
    for step in 0..10 {
        let e = random_event(&mut rng, step, &mut pool, &mut agents);
        fixture.store.upsert_event(&draft(1, &e)).unwrap();
    }
    Connection::open(&fixture.db)
        .unwrap()
        .execute(
            "UPDATE chat_projection_state SET tracking = 1, indexed_version = NULL \
             WHERE thread_id = 1",
            [],
        )
        .unwrap();
    let db = fixture.db.clone();
    clear_abandoned_builds_with(&fixture.db, || {
        let (lock, _ready) = queue();
        lock.lock().unwrap().queued.insert((db.clone(), 1));
    })
    .unwrap();
    {
        let (lock, _ready) = queue();
        lock.lock().unwrap().queued.remove(&(fixture.db.clone(), 1));
    }
    let tracking: i64 = Connection::open(&fixture.db)
        .unwrap()
        .query_row(
            "SELECT tracking FROM chat_projection_state WHERE thread_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        tracking, 1,
        "a build queued between the SELECT and the live read must survive the sweep"
    );
}

/// A thread with no corresponding queue entry -- left behind by a process
/// that is simply gone -- is exactly what the sweep exists to clear.
#[test]
fn clear_abandoned_builds_clears_a_thread_with_no_queue_entry() {
    let fixture = fixture();
    let mut rng = Rng(6);
    let (mut pool, mut agents) = (Vec::new(), Vec::new());
    for step in 0..10 {
        let e = random_event(&mut rng, step, &mut pool, &mut agents);
        fixture.store.upsert_event(&draft(1, &e)).unwrap();
    }
    Connection::open(&fixture.db)
        .unwrap()
        .execute(
            "UPDATE chat_projection_state SET tracking = 1, indexed_version = NULL \
             WHERE thread_id = 1",
            [],
        )
        .unwrap();
    clear_abandoned_builds(&fixture.db).unwrap();
    let tracking: i64 = Connection::open(&fixture.db)
        .unwrap()
        .query_row(
            "SELECT tracking FROM chat_projection_state WHERE thread_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tracking, 0, "a build nobody owns must be swept");
}

#[test]
fn a_request_can_wait_for_a_scheduled_rebuild() {
    let fixture = fixture();
    let mut rng = Rng(17);
    let (mut pool, mut agents) = (Vec::new(), Vec::new());
    for step in 0..80 {
        let e = random_event(&mut rng, step, &mut pool, &mut agents);
        fixture.store.upsert_event(&draft(1, &e)).unwrap();
    }

    assert!(indexed(&fixture.db, 1, 10).is_none());
    assert!(schedule_rebuild_and_wait(
        &fixture.db,
        1,
        Duration::from_secs(5)
    ));
    assert_matches(&fixture, 1, "waited rebuild");
}

#[test]
fn a_fold_chain_falls_back_to_a_full_rebuild() {
    use ProviderEventKind as K;
    use ProviderEventPhase as P;
    let fixture = fixture();
    let write = |e: &Event| fixture.store.upsert_event(&draft(1, e)).unwrap();
    write(&event("user", K::UserInput, P::Completed, "go"));
    write(&event(
        "agent",
        K::SubagentCollaboration,
        P::Started,
        "Working in the background.",
    ));
    assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::Built);
    let task = |item: &str, target: &str| {
        let mut e = event(item, K::GoalTask, P::Completed, &format!("{item} report"));
        e.subtype = Some(crate::provider_projection::BACKGROUND_AGENT_TASK_SUBTYPE);
        e.raw = json!({"tool_use_id": target});
        e
    };
    write(&task("task-a", "agent"));
    assert_matches(&fixture, 1, "simple fold");
    // A task folding into a card that itself folds: not patched locally.
    write(&task("task-b", "task-a"));
    assert!(indexed(&fixture.db, 1, 10).is_none(), "chain invalidates");
    assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::Built);
    assert_matches(&fixture, 1, "rebuilt chain");
}

#[test]
fn deleting_a_chat_drops_its_index() {
    let fixture = fixture();
    let mut rng = Rng(3);
    let (mut pool, mut agents) = (Vec::new(), Vec::new());
    for step in 0..30 {
        let e = random_event(&mut rng, step, &mut pool, &mut agents);
        fixture.store.upsert_event(&draft(1, &e)).unwrap();
    }
    assert_eq!(rebuild_thread(&fixture.db, 1).unwrap(), Rebuild::Built);
    let conn = Connection::open(&fixture.db).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM chat_threads WHERE id = 1;")
        .unwrap();
    let rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM chat_projection_rows WHERE thread_id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rows, 0);
    assert!(indexed(&fixture.db, 1, 10).is_none());
}

/// A retry notice says what the chat is waiting for. Once anything newer
/// arrives the wait is over, and so is the notice.
#[test]
fn a_retry_notice_shows_only_while_nothing_newer_has_arrived() {
    use ProviderEventKind as K;
    use ProviderEventPhase as P;
    let shown = |fixture: &Fixture| -> Vec<String> {
        indexed(&fixture.db, 1, 50)
            .expect("the index is current")
            .items
            .into_iter()
            .filter(|item| item.render_class == "retry_card")
            .map(|item| item.id)
            .collect()
    };
    let fixture = fixture();
    let add = |e: Event| fixture.store.upsert_event(&draft(1, &e)).unwrap();
    add(event("user-1", K::UserInput, P::Completed, "hello"));
    rebuild_thread(&fixture.db, 1).unwrap();

    add(retry("retry-1"));
    assert_eq!(shown(&fixture).len(), 1);
    add(retry("retry-2"));
    let now = shown(&fixture);
    assert_eq!(now.len(), 1, "only the newest attempt: {now:?}");
    assert!(now[0].contains("retry-2"), "{now:?}");
    assert_matches(&fixture, 1, "while retrying");

    // Something the chat does not show proves nothing yet.
    add(event("assistant-1", K::AssistantOutput, P::Started, ""));
    assert_eq!(shown(&fixture).len(), 1);
    add(event("assistant-1", K::AssistantOutput, P::Delta, "Hi"));
    assert_eq!(shown(&fixture), Vec::<String>::new());
    assert_matches(&fixture, 1, "once the retry worked");
}

#[test]
fn window_reads_use_the_indexes() {
    let fixture = fixture();
    let conn = Connection::open(&fixture.db).unwrap();
    let plan = |sql: &str| -> String {
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        rows.join("\n")
    };
    let roots = plan(
        "SELECT id FROM chat_projection_rows WHERE thread_id = 1 AND is_root = 1
         ORDER BY sequence DESC, id DESC LIMIT 150",
    );
    assert!(roots.contains("idx_chat_projection_roots"), "{roots}");
    assert!(!roots.contains("TEMP B-TREE"), "{roots}");
    let children =
        plan("SELECT id FROM chat_projection_rows WHERE thread_id = 1 AND parent_id = 'x'");
    assert!(
        children.contains("idx_chat_projection_children"),
        "{children}"
    );
    let newer = plan(
        "SELECT 1 FROM chat_projection_rows
         WHERE thread_id = 1 AND visible = 1 AND (sequence, id) > (5, 'x')",
    );
    assert!(newer.contains("idx_chat_projection_visible"), "{newer}");
    let retries = plan(
        "SELECT id FROM chat_projection_rows
         WHERE thread_id = 1 AND render_class = 'retry_card'
         ORDER BY sequence DESC, id DESC LIMIT 1",
    );
    assert!(retries.contains("idx_chat_projection_retries"), "{retries}");
}

/// Event-write latency on a real database copy, with and without the index.
/// `ARCH_BENCH_DB=<copy> cargo test --release -p archductor-core --lib \
///   projection_index::tests::bench_event_writes -- --ignored --nocapture`
#[test]
#[ignore]
fn bench_event_writes() {
    let Some(db) = std::env::var_os("ARCH_BENCH_DB").map(PathBuf::from) else {
        return;
    };
    let thread_id: i64 = std::env::var("ARCH_BENCH_THREAD")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(106);
    let store = ProviderEventStore::new(&db);
    let time_writes = |label: &str, offset: usize| {
        let mut times = Vec::new();
        for step in 0..200 {
            let mut e = if step % 4 == 0 {
                event(
                    &format!("bench-tool-{label}-{}", step + offset),
                    ProviderEventKind::Tool,
                    ProviderEventPhase::Completed,
                    "ls",
                )
            } else {
                event(
                    &format!("bench-assistant-{label}"),
                    ProviderEventKind::AssistantOutput,
                    ProviderEventPhase::Delta,
                    "more text ",
                )
            };
            e.at = 2_000_000 + step as u64;
            let started = std::time::Instant::now();
            let mut d = draft(thread_id, &e);
            d.workspace_id = None;
            store.upsert_event(&d).unwrap();
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{label}: p50 {:.2} ms  p95 {:.2} ms  max {:.2} ms",
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times[times.len() - 1]
        );
    };
    time_writes("unindexed", 0);
    let started = std::time::Instant::now();
    println!(
        "build: {:?} in {} ms",
        rebuild_thread(&db, thread_id).unwrap(),
        started.elapsed().as_millis()
    );
    time_writes("indexed", 1000);
    let mut conn = Connection::open(&db).unwrap();
    for limit in [150usize, 0, usize::MAX] {
        let started = std::time::Instant::now();
        let window = load_window(&mut conn, thread_id, limit).unwrap().unwrap();
        println!(
            "window {limit}: {} items, {} roots, {:.1} ms",
            window.items.len(),
            window.total_top_level,
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

/// How long an unrelated write waits while an agent streams events.
/// `ARCH_BENCH_DB=<copy> cargo test --release -p archductor-core --lib \
///   projection_index::tests::bench_writer_starvation -- --ignored --nocapture`
#[test]
#[ignore]
fn bench_writer_starvation() {
    let Some(db) = std::env::var_os("ARCH_BENCH_DB").map(PathBuf::from) else {
        return;
    };
    // Migrate before timing anything.
    drop(
        ProviderEventStore::new(&db)
            .list_for_chat_thread(-1)
            .unwrap(),
    );
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let streamer = {
        let (db, stop) = (db.clone(), stop.clone());
        std::thread::spawn(move || {
            let store = ProviderEventStore::new(&db);
            let mut step = 0u64;
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                let mut e = event(
                    "starvation-stream",
                    ProviderEventKind::AssistantOutput,
                    ProviderEventPhase::Delta,
                    "token ",
                );
                e.at = 3_000_000 + step;
                let mut d = draft(106, &e);
                d.workspace_id = None;
                store.upsert_event(&d).unwrap();
                step += 1;
            }
            step
        })
    };
    let mut times = Vec::new();
    for _ in 0..20 {
        let conn = Connection::open(&db).unwrap();
        crate::storage::configure_workspace_db(&conn).unwrap();
        let started = std::time::Instant::now();
        let result = conn.execute("UPDATE chat_threads SET title = title WHERE id = 106", []);
        times.push((started.elapsed().as_secs_f64() * 1000.0, result.is_ok()));
        std::thread::sleep(Duration::from_millis(50));
    }
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    let events = streamer.join().unwrap();
    let failed = times.iter().filter(|(_, ok)| !ok).count();
    let mut ms = times.iter().map(|(ms, _)| *ms).collect::<Vec<_>>();
    ms.sort_by(f64::total_cmp);
    println!(
        "contended write: p50 {:.1} ms  max {:.1} ms  failed {failed}/20; streamer wrote {events} events",
        ms[10], ms[19]
    );
}

/// What the first start after a new [`FORMAT`] costs, on made-up chats: how
/// long each chat's rebuild takes, and how long another chat's writes and
/// window reads wait meanwhile. Needs about 6 GB in `TMPDIR`:
/// `ARCH_BENCH_REBUILD=1 cargo test -p archductor-core --lib \
///   projection_index::tests::bench_new_format_rebuild -- --ignored --nocapture`
#[test]
#[ignore]
fn bench_new_format_rebuild() {
    if std::env::var_os("ARCH_BENCH_REBUILD").is_none() {
        return;
    }
    // Events per chat: a dozen long ones, and many of ordinary length.
    let mut sizes = vec![
        28_273, 20_443, 14_874, 13_275, 11_622, 10_916, 10_683, 10_665, 10_420, 10_190, 7_861,
        7_848,
    ];
    sizes.extend([2_432; 47]);
    let rebuilt = 15;
    let Fixture { _temp, db, store } = fixture();
    let mut conn = Connection::open(&db).unwrap();
    crate::storage::configure_workspace_db(&conn).unwrap();
    let started = std::time::Instant::now();
    for (index, size) in sizes.iter().enumerate() {
        let thread_id = index as i64 + 1;
        let tx = conn.transaction().unwrap();
        tx.execute(
            "INSERT OR IGNORE INTO chat_threads (id, workspace_id, provider, title, status, created_at, updated_at)
             VALUES (?1, 1, 'claude', 'Claude', 'active', '1', '1')",
            [thread_id],
        )
        .unwrap();
        let mut insert = tx
            .prepare(
                "INSERT INTO provider_events (identity_key, provider, provider_item_id,
                    provider_thread_id, provider_turn_id, chat_thread_id, phase, kind,
                    received_sequence, timeline_seq, occurred_at_ms, normalized_payload_json,
                    raw_json, schema_version, adapter_version, created_at, updated_at)
                 VALUES (?1, 'claude', ?2, 'session', ?3, ?4, ?5, ?6, ?7, ?7, ?7, ?8, ?9, 1,
                    'test', '1', '1')",
            )
            .unwrap();
        for step in 0..*size {
            // A tool call and its result share a card; every fifth is prose.
            let (item, kind, phase) = match step % 5 {
                4 => (
                    step,
                    ProviderEventKind::AssistantOutput,
                    ProviderEventPhase::Completed,
                ),
                odd if odd % 2 == 1 => (
                    step - 1,
                    ProviderEventKind::Tool,
                    ProviderEventPhase::Completed,
                ),
                _ => (step, ProviderEventKind::Tool, ProviderEventPhase::Started),
            };
            let text = format!("line {step} of made-up output\n");
            insert
                .execute(params![
                    format!("{thread_id}-{step}"),
                    format!("item-{item}"),
                    format!("turn-{}", step / 60),
                    thread_id,
                    phase.as_str(),
                    kind.as_str(),
                    step,
                    json!({"title": "ls", "body": text.repeat(4_000 / text.len())}).to_string(),
                    json!({"output": text.repeat(6_000 / text.len())}).to_string(),
                ])
                .unwrap();
        }
        drop(insert);
        tx.commit().unwrap();
    }
    println!("filled in {:.0} s", started.elapsed().as_secs_f64());
    // The chat someone is working in meanwhile, and the old format's rows.
    let busy = sizes.len() as i64;
    for thread_id in (1..=rebuilt).chain([busy]) {
        rebuild_thread(&db, thread_id).unwrap();
    }
    conn.execute(
        "UPDATE chat_projection_state SET format = ?1 WHERE thread_id != ?2",
        params![FORMAT - 1, busy],
    )
    .unwrap();
    println!(
        "{:.2} GB",
        std::fs::metadata(&db).unwrap().len() as f64 / 1e9
    );

    let summary = |label: &str, mut ms: Vec<f64>| {
        ms.sort_by(f64::total_cmp);
        println!(
            "  {label}: {} times, p50 {:.0} ms  p95 {:.0} ms  max {:.0} ms",
            ms.len(),
            ms[ms.len() / 2],
            ms[ms.len() * 95 / 100],
            ms[ms.len() - 1]
        );
    };
    let probe = |stop: &std::sync::atomic::AtomicBool| {
        let (mut writes, mut reads) = (Vec::new(), Vec::new());
        let mut conn = Connection::open(&db).unwrap();
        while writes.is_empty() || !stop.load(std::sync::atomic::Ordering::SeqCst) {
            let mut e = event(
                "meanwhile",
                ProviderEventKind::AssistantOutput,
                ProviderEventPhase::Delta,
                "word ",
            );
            e.at = 9_000_000 + writes.len() as u64;
            let mut d = draft(busy, &e);
            d.workspace_id = None;
            let at = std::time::Instant::now();
            store.upsert_event(&d).unwrap();
            writes.push(at.elapsed().as_secs_f64() * 1000.0);
            let at = std::time::Instant::now();
            load_window(&mut conn, busy, 150).unwrap();
            reads.push(at.elapsed().as_secs_f64() * 1000.0);
            std::thread::sleep(Duration::from_millis(20));
        }
        (writes, reads)
    };
    let quiet = std::sync::atomic::AtomicBool::new(false);
    let (writes, reads) = std::thread::scope(|scope| {
        let probing = scope.spawn(|| probe(&quiet));
        std::thread::sleep(Duration::from_secs(3));
        quiet.store(true, std::sync::atomic::Ordering::SeqCst);
        probing.join().unwrap()
    });
    println!("nothing else going on");
    summary("writes", writes);
    summary("window reads", reads);

    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let probing = scope.spawn(|| probe(&done));
        let all = std::time::Instant::now();
        for thread_id in 1..=rebuilt {
            let at = std::time::Instant::now();
            let outcome = rebuild_thread(&db, thread_id).unwrap();
            println!(
                "chat of {} events: {outcome:?} in {:.1} s",
                sizes[thread_id as usize - 1],
                at.elapsed().as_secs_f64()
            );
        }
        println!("{rebuilt} chats in {:.1} s", all.elapsed().as_secs_f64());
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        let (writes, reads) = probing.join().unwrap();
        println!("while rebuilding");
        summary("writes", writes);
        summary("window reads", reads);
    });
}
