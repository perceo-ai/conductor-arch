use super::*;

const SEED: &str = "
    INSERT INTO repositories
      (id, name, root_path, default_branch, workspace_parent_path, created_at, updated_at)
      VALUES (1, 'demo', '/made-up/demo', 'main', '/made-up', '1', '1');
    INSERT INTO workspaces
      (id, repository_id, name, path, branch, base_ref, port_base, status, created_at, updated_at)
      VALUES (1, 1, 'berlin', '/made-up/berlin', 'b', 'main', 1, 'active', '1', '1'),
             (2, 1, 'oslo', '/made-up/oslo', 'o', 'main', 2, 'active', '1', '1');
    INSERT INTO chat_threads
      (id, workspace_id, provider, title, status, created_at, updated_at)
      VALUES (1, 1, 'claude', 'Fix login', 'active', '1', '1'),
             (2, 1, 'codex', 'Review', 'active', '1', '1'),
             (3, 2, 'codex', 'Review', 'active', '1', '1');";

struct Used<'a> {
    /// A time as SQLite reads it, in local time.
    at: &'a str,
    thread: i64,
    workspace: i64,
    agent: &'a str,
    model: Option<&'a str>,
    input: i64,
    cost: Option<f64>,
}

fn store(temp: &tempfile::TempDir, used: &[Used<'_>]) -> WorkspaceStore {
    let store = WorkspaceStore::open(temp.path().join("state.db")).unwrap();
    store.conn.execute_batch(SEED).unwrap();
    for used in used {
        store
            .conn
            .execute(
                "INSERT INTO usage_records
                   (recorded_at, thread_id, workspace_id, workspace, repository, agent, model,
                    input_tokens, cache_read_tokens, cache_write_tokens, output_tokens, cost_usd)
                 SELECT CAST(strftime('%s', datetime(date('now', 'localtime'), ?1), 'utc')
                             AS INTEGER),
                        ?2, ?3, name, 'demo', ?4, ?5, ?6, 0,
                        CASE ?4 WHEN 'claude' THEN 3 END, 0, ?7
                   FROM workspaces WHERE id = ?3",
                params![
                    used.at,
                    used.thread,
                    used.workspace,
                    used.agent,
                    used.model,
                    used.input,
                    used.cost
                ],
            )
            .unwrap();
    }
    store
}

fn claude(at: &str, input: i64, cost: f64) -> Used<'_> {
    Used {
        at,
        thread: 1,
        workspace: 1,
        agent: "claude",
        model: Some("claude-fixture"),
        input,
        cost: Some(cost),
    }
}

fn codex<'a>(thread: i64, model: Option<&'a str>, input: i64) -> Used<'a> {
    Used {
        at: "+1 hour",
        thread,
        workspace: if thread == 3 { 2 } else { 1 },
        agent: "codex",
        model,
        input,
        cost: None,
    }
}

/// `(parent, name, input, cost in thousandths, complete)`
type Line = (String, String, i64, Option<i64>, bool);

fn lines(summary: &UsageSummary) -> Vec<Line> {
    summary
        .rows
        .iter()
        .map(|row| {
            (
                row.parent.clone().unwrap_or_default(),
                row.name.clone().unwrap_or_else(|| "?".to_owned()),
                row.sum.tokens.input,
                row.sum.estimated_cost_micros.map(|micros| micros / 1000),
                row.sum.cost_complete,
            )
        })
        .collect()
}

fn line(parent: &str, name: &str, input: i64, cost: Option<i64>, complete: bool) -> Line {
    (parent.to_owned(), name.to_owned(), input, cost, complete)
}

#[test]
fn days_begin_at_local_midnight_and_none_is_left_out() {
    let temp = tempfile::tempdir().unwrap();
    let store = store(
        &temp,
        &[
            claude("-2 days", 1, 0.001),
            claude("-1 second", 10, 0.01),
            claude("+0 days", 100, 0.1),
            // One second before the three days begin.
            Used {
                at: "-172801 seconds",
                ..claude("", 1_000, 1.0)
            },
        ],
    );
    let summary = store.usage_summary(3, UsageGroup::Day).unwrap();
    let found: Vec<_> = lines(&summary)
        .into_iter()
        .map(|(_, _, input, cost, complete)| (input, cost, complete))
        .collect();
    assert_eq!(
        found,
        [
            (1, Some(1), true),
            (10, Some(10), true),
            (100, Some(100), true)
        ]
    );
    assert_eq!(
        summary.rows[0].name.as_deref(),
        Some(summary.since.as_str())
    );
    assert_eq!(summary.total.tokens.input, 111);

    let week = store.usage_summary(7, UsageGroup::Day).unwrap();
    assert_eq!(week.rows.len(), 7);
    assert_eq!(week.rows[0].sum, UsageSum::default());
    assert_eq!(week.total.tokens.input, 1_111);
}

#[test]
fn every_grouping_adds_up_to_the_same_total() {
    let temp = tempfile::tempdir().unwrap();
    let store = store(
        &temp,
        &[
            claude("+1 hour", 5, 0.5),
            claude("+2 hours", 5, 0.25),
            codex(2, Some("gpt-6.2-sol"), 1_000_000),
            codex(3, Some("gpt-unknown"), 7),
            codex(3, None, 8),
        ],
    );
    let summary = |by| store.usage_summary(1, by).unwrap();
    assert_eq!(
        lines(&summary(UsageGroup::Agent)),
        [
            line("", "codex", 1_000_015, Some(2_000), false),
            line("", "claude", 10, Some(750), true),
        ]
    );
    assert_eq!(
        lines(&summary(UsageGroup::Model)),
        [
            line("", "gpt-6.2-sol", 1_000_000, Some(2_000), true),
            line("", "claude-fixture", 10, Some(750), true),
            line("", "?", 8, None, false),
            line("", "gpt-unknown", 7, None, false),
        ]
    );
    assert_eq!(
        lines(&summary(UsageGroup::Workspace)),
        [
            line("demo", "berlin", 1_000_010, Some(2_750), true),
            line("demo", "oslo", 15, None, false),
        ]
    );
    assert_eq!(
        lines(&summary(UsageGroup::Chat)),
        [
            line("berlin", "Review", 1_000_000, Some(2_000), true),
            line("berlin", "Fix login", 10, Some(750), true),
            line("oslo", "Review", 15, None, false),
        ]
    );
    for by in [
        UsageGroup::Day,
        UsageGroup::Agent,
        UsageGroup::Model,
        UsageGroup::Workspace,
        UsageGroup::Chat,
    ] {
        let total = summary(by).total;
        assert_eq!(total.tokens.input, 1_000_025, "{by:?}");
        assert_eq!(total.estimated_cost_micros, Some(2_750_000), "{by:?}");
        assert!(!total.cost_complete, "{by:?}");
    }
    // Cache writes that an agent does not report are not zero.
    let written: Vec<_> = summary(UsageGroup::Agent)
        .rows
        .iter()
        .map(|row| row.sum.tokens.cache_write)
        .collect();
    assert_eq!(written, [None, Some(6)]);
    let whole = |by| {
        let sums = summary(by).rows.into_iter().map(|row| row.sum);
        sums.map(|sum| sum.cache_write_complete).collect::<Vec<_>>()
    };
    assert_eq!(whole(UsageGroup::Agent), [false, true]);
    assert!(!summary(UsageGroup::Agent).total.cache_write_complete);
    assert!(summary(UsageGroup::Agent).total.tokens_complete);
    // One chat's own figures come from the same sums and the same prices.
    let chat = store.chat_usage(2).unwrap();
    assert_eq!(chat.estimated_cost_micros, Some(2_000_000));
    assert!(chat.cost_complete);
}

#[test]
fn a_renamed_workspace_is_one_row_and_a_deleted_one_keeps_its_name() {
    let temp = tempfile::tempdir().unwrap();
    let store = store(&temp, &[claude("+1 hour", 5, 0.5), codex(3, None, 7)]);
    store
        .conn
        .execute_batch("UPDATE workspaces SET name = 'bergen' WHERE id = 1")
        .unwrap();
    store
        .conn
        .execute_batch("DELETE FROM chat_threads WHERE id = 3; DELETE FROM workspaces WHERE id = 2")
        .unwrap();
    let workspaces = store.usage_summary(1, UsageGroup::Workspace).unwrap();
    let named: Vec<_> = workspaces
        .rows
        .iter()
        .map(|row| (row.name.as_deref(), row.deleted))
        .collect();
    assert_eq!(named, [(Some("bergen"), false), (Some("oslo"), true)]);
    let chats = store.usage_summary(1, UsageGroup::Chat).unwrap();
    assert_eq!(chats.rows[1].name, None);
    assert!(chats.rows[1].deleted);
}

#[test]
fn it_says_since_when_it_counts_and_which_totals_miss_something() {
    let temp = tempfile::tempdir().unwrap();
    let killed = Used {
        cost: None,
        ..claude("+1 hour", 5, 0.0)
    };
    let store = store(&temp, &[claude("-3 days", 5, 0.5), killed]);
    let today = store.usage_summary(1, UsageGroup::Agent).unwrap();
    let days = store.usage_summary(4, UsageGroup::Day).unwrap();
    assert_eq!(today.counted_since.as_deref(), Some(days.since.as_str()));
    let whole: Vec<_> = days
        .rows
        .iter()
        .map(|day| day.sum.tokens_complete)
        .collect();
    assert_eq!(whole, [true, true, true, false]);
    assert!(!today.total.tokens_complete && !days.total.tokens_complete);
    assert!(!store.chat_usage(1).unwrap().tokens_complete);
}

#[test]
fn agents_that_state_nothing_are_named() {
    let temp = tempfile::tempdir().unwrap();
    let store = store(&temp, &[]);
    store
        .conn
        .execute_batch(
            "INSERT INTO chat_threads
               (workspace_id, provider, title, status, created_at, updated_at)
               SELECT 1, provider, 'x', 'active', '1', at FROM (
                 SELECT 'devin' AS provider, strftime('%s', 'now') AS at UNION ALL
                 SELECT 'shell', strftime('%s', 'now') UNION ALL
                 SELECT 'old-agent', '1')",
        )
        .unwrap();
    let summary = store.usage_summary(30, UsageGroup::Agent).unwrap();
    assert_eq!(summary.not_reported, ["devin"]);
    assert_eq!(summary.counted_since, None);
    assert_eq!(summary.rows, []);
    assert_eq!(summary.total, UsageSum::default());
}

#[test]
fn a_period_that_makes_no_sense_is_refused() {
    let temp = tempfile::tempdir().unwrap();
    let store = store(&temp, &[]);
    assert!(store.usage_summary(0, UsageGroup::Day).is_err());
    assert!(store.usage_summary(MAX_DAYS + 1, UsageGroup::Day).is_err());
    let longest = store.usage_summary(MAX_DAYS, UsageGroup::Day).unwrap();
    assert_eq!(longest.rows.len(), MAX_DAYS as usize);
}

/// Where the clocks go forward at midnight, that day begins at 01:00, and
/// the hour before it still belongs to the day before.
#[cfg(unix)]
#[test]
fn a_day_without_a_midnight_leaves_out_the_hour_before_it() {
    // Such a zone every year on day 115, spelled out so that no change of a
    // country's rules can break this. It holds for a whole process, so this
    // test runs itself again in one of its own.
    const ZONE: &str = "AAA-2BBB,J115/0,J300/24";
    if std::env::var("TZ").as_deref() != Ok(ZONE) {
        let name = "usage_summary::tests::a_day_without_a_midnight_leaves_out_the_hour_before_it";
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env("TZ", ZONE)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && said.contains("1 passed"),
            "{said}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let store = store(&temp, &[]);
    let (back, day, from): (u32, String, i64) = store
        .conn
        .query_row(
            "WITH RECURSIVE days(back, day) AS (
               SELECT 0, date('now', 'localtime') UNION ALL
               SELECT back + 1, date(day, '-1 day') FROM days WHERE back < 365)
             SELECT back, day, CAST(strftime('%s', day, 'utc') AS INTEGER) FROM days
              WHERE datetime(day, 'utc', 'localtime') != datetime(day)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    for (after, input) in [(30 * 60, 7), (61 * 60, 5)] {
        store
            .conn
            .execute(
                "INSERT INTO usage_records
                   (recorded_at, thread_id, workspace_id, workspace, repository, agent, model,
                    input_tokens, cache_read_tokens, cache_write_tokens, output_tokens, cost_usd)
                 VALUES (?1, 1, 1, 'berlin', 'demo', 'claude', 'claude-fixture', ?2, 0, 0, 0, 1)",
                params![from + after, input],
            )
            .unwrap();
    }
    let summary = store.usage_summary(back + 1, UsageGroup::Day).unwrap();
    assert_eq!(summary.total.tokens.input, 5);
    let on_the_day = summary
        .rows
        .iter()
        .find(|row| row.name.as_deref() == Some(day.as_str()))
        .unwrap();
    assert_eq!(on_the_day.sum.tokens.input, 5);
}
