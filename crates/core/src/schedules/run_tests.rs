use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;

use super::run::{plan, tick, Agent, ChatTarget, Host, Ticked};
use super::times_tests::{Berlin, DAY, HOUR, MONDAY};
use super::*;
use crate::archcar::protocol::ArchcarInputKind;
use crate::archductors::WATCH_PREFIX;
use crate::repository::{AddRepository, RepositoryStore};
use crate::ship::run::{ShipState, StartedBy};
use crate::turn_stop::CONTINUE_INPUT;
use crate::workspace::{SessionKind, WorkspaceStore};

const NINE: i64 = MONDAY + 9 * HOUR;

/// A repository `demo`, whose agents do what the test says.
struct Bench {
    temp: tempfile::TempDir,
    store: WorkspaceStore,
    agent: Cell<Agent>,
    broken: Cell<bool>,
    /// A chat that cannot be read.
    unreadable: Cell<Option<i64>>,
    sent: RefCell<Vec<(ChatTarget, String, String)>>,
    opened: RefCell<Vec<String>>,
    put_away: RefCell<Vec<(String, bool)>>,
    stopped: RefCell<Vec<i64>>,
}

impl Host for Bench {
    fn agent(&self, thread_id: i64) -> Result<Agent> {
        anyhow::ensure!(self.unreadable.get() != Some(thread_id), "a broken chat");
        Ok(self.agent.get())
    }
    fn create_workspace(&self, repository: &str, name: &str) -> Result<String> {
        anyhow::ensure!(!self.broken.get(), "no space left");
        Ok(self
            .store
            .create_from_prompt(repository, name, None, None, None)?
            .name)
    }
    fn create_chat(&self, workspace: &str, provider: &str, title: &str) -> Result<i64> {
        Ok(self
            .store
            .create_chat_thread(workspace, provider, title, None)?
            .id)
    }
    fn send(&self, chat: &ChatTarget, text: String, shown: &str) -> Result<()> {
        self.store.enqueue_chat_input(
            chat.thread_id,
            &text,
            Some(shown),
            ArchcarInputKind::User,
            SessionKind::new(&chat.provider),
        )?;
        self.sent
            .borrow_mut()
            .push((chat.clone(), text, shown.to_owned()));
        Ok(())
    }
    fn open_pull_request(&self, workspace: &str, _: &str) -> Result<()> {
        self.opened.borrow_mut().push(workspace.to_owned());
        Ok(())
    }
    fn stop(&self, thread_id: i64) -> Result<()> {
        self.stopped.borrow_mut().push(thread_id);
        // What an agent had not answered goes back to the queue.
        let unanswered: Vec<String> = self
            .store
            .conn
            .prepare(
                "SELECT provider_input FROM provider_inputs
                  WHERE thread_id = ?1 AND state IN ('queued', 'written') ORDER BY rowid DESC",
            )?
            .query_map([thread_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for text in unanswered {
            self.store
                .put_back_chat_input(thread_id, &text, None, SessionKind::new("claude"))?;
        }
        Ok(())
    }
    fn put_away(&self, workspace: &str, remove: bool) -> Result<()> {
        self.put_away
            .borrow_mut()
            .push((workspace.to_owned(), remove));
        if remove {
            self.store.discard(workspace)?;
        } else {
            self.store.archive(workspace)?;
        }
        Ok(())
    }
}

fn git(cwd: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(["-c", "user.name=Archductor"])
        .args(["-c", "user.email=archductor@example.test"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
}

fn daily(draft_pr: bool) -> ScheduleSpec {
    ScheduleSpec {
        name: "Morning look".to_owned(),
        prompt: "Look for bugs".to_owned(),
        when: When::Day { hour: 9, minute: 0 },
        target: Target::NewWorkspace {
            repository: "demo".to_owned(),
            provider: "claude".to_owned(),
            model: None,
            draft_pr,
        },
    }
}

impl Bench {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("demo");
        let github = temp.path().join("github.git");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&github).unwrap();
        git(&github, &["init", "--bare", "--initial-branch", "main"]);
        git(&root, &["init", "--initial-branch", "main"]);
        std::fs::write(root.join("README.md"), "demo\n").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-m", "initial"]);
        git(
            &root,
            &["remote", "add", "origin", github.to_str().unwrap()],
        );
        git(&root, &["push", "-u", "origin", "main"]);
        let db = temp.path().join("state.db");
        RepositoryStore::open(&db)
            .unwrap()
            .add(AddRepository {
                name: Some("demo".to_owned()),
                root_path: root,
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(temp.path().join("workspaces")),
            })
            .unwrap();
        Self {
            store: WorkspaceStore::open(&db).unwrap(),
            temp,
            agent: Cell::new(Agent::Busy),
            broken: Cell::new(false),
            unreadable: Cell::new(None),
            sent: RefCell::default(),
            opened: RefCell::default(),
            put_away: RefCell::default(),
            stopped: RefCell::default(),
        }
    }

    /// A schedule as if it was made on the Monday at midnight. The store plans
    /// by the clock of this machine, so the test sets the first time itself.
    fn schedule(&self, spec: ScheduleSpec) -> i64 {
        let id = self.store.create_schedule(spec, MONDAY).unwrap().id;
        self.store.set_next_run(id, Some(NINE)).unwrap();
        id
    }

    fn tick(&self, now: i64) -> Ticked {
        tick(&self.store, self, &Berlin, now, true).unwrap()
    }

    /// Looks once a minute, from `from` on, for `minutes`. Returns the end.
    fn look_on(&self, from: i64, minutes: i64) -> i64 {
        for minute in 1..=minutes {
            self.tick(from + minute * 60);
        }
        from + minutes * 60
    }

    /// The chat of a run takes its message, and the agent is at work.
    fn take_message(&self, id: i64) -> i64 {
        let thread = self.last(id).thread_id.unwrap();
        for queued in self.store.list_queued_chat_inputs(thread).unwrap() {
            self.store.delete_queued_chat_input(queued.id).unwrap();
            self.give(thread, &queued.input);
        }
        thread
    }

    /// The agent of a chat is given `text`, and has not answered it.
    fn give(&self, thread: i64, text: &str) {
        let conn = &self.store.conn;
        conn.execute(
            "INSERT OR IGNORE INTO processes (id, workspace_id, chat_thread_id, kind, command, pid,
                                              log_path, status, started_at)
             SELECT 900 + id, workspace_id, id, 'session', 'claude', 1, '', 'stopped', '1'
               FROM chat_threads WHERE id = ?1",
            [thread],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO provider_inputs (id, provider, thread_id, process_id, input_kind, delivery,
                                          provider_input, state, created_at, updated_at)
             VALUES (hex(randomblob(8)), 'claude', ?1, 900 + ?1, 'user', 'auto', ?2, 'written',
                     '1', '1')",
            rusqlite::params![thread, text],
        )
        .unwrap();
    }

    fn queued(&self, thread: i64) -> Vec<String> {
        let queued = self.store.list_queued_chat_inputs(thread).unwrap();
        queued.into_iter().map(|queued| queued.input).collect()
    }

    fn runs(&self, id: i64) -> Vec<(RunState, i64)> {
        let runs = self.store.schedule_runs(id, 50).unwrap();
        runs.iter().map(|run| (run.state, run.due_at)).collect()
    }

    fn last(&self, id: i64) -> ScheduleRun {
        self.store.schedule_runs(id, 1).unwrap().remove(0)
    }

    fn folder(&self, workspace: &str) -> PathBuf {
        self.store.get_by_name(workspace).unwrap().path
    }

    /// The agent takes the message of the schedule's run and answers at `at`.
    fn answer(&self, id: i64, phase: &str, at: i64) {
        let thread = self.take_message(id);
        self.event(thread, at - 1, "completed", "assistant_output");
        self.event(thread, at, phase, "turn");
    }

    fn event(&self, thread: i64, at: i64, phase: &str, kind: &str) {
        self.store
            .conn
            .execute(
                "INSERT INTO provider_events (identity_key, provider, provider_item_id,
                    chat_thread_id, phase, kind, received_sequence, occurred_at_ms,
                    normalized_payload_json, raw_json, schema_version, adapter_version,
                    created_at, updated_at)
                 VALUES (?1, 'claude', ?1, ?2, ?3, ?4, ?5, ?5 * 1000,
                    '{\"text\": \" Found one. \"}', '{}', 1, 'test', '0', '0')",
                rusqlite::params![format!("{thread}-{at}-{kind}"), thread, phase, kind, at],
            )
            .unwrap();
    }

    /// Lets the run at work end, and looks until that is noticed.
    fn finish(&self, id: i64, phase: &str, at: i64) -> Ticked {
        self.answer(id, phase, at);
        self.agent.set(Agent::Idle);
        self.tick(at + 1);
        let ticked = self.tick(at + 20);
        self.agent.set(Agent::Busy);
        ticked
    }

    fn stop(&self, thread: i64, cause: &str, resets_at: Option<i64>, at: i64) {
        self.store
            .conn
            .execute(
                "INSERT INTO turn_stops (thread_id, provider, cause, resets_at, stopped_at, shapes_json)
                 VALUES (?1, 'claude', ?2, ?3, ?4, '[]')",
                rusqlite::params![thread, cause, resets_at, at],
            )
            .unwrap();
    }
}

#[test]
fn a_run_opens_a_workspace_sends_the_prompt_and_keeps_the_answer() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    assert_eq!(bench.tick(NINE - 1), Ticked::default());

    assert!(bench.tick(NINE).changed);
    let run = bench.last(id);
    assert_eq!((run.state, run.due_at), (RunState::Working, NINE));
    assert_eq!(run.workspace.as_deref(), Some("morning-look"));
    let sent = bench.sent.borrow()[0].clone();
    assert_eq!(sent.2, "Look for bugs", "the chat shows the prompt alone");
    let opening = "[Archductor] Sent by schedule: Morning look\n\nLook for bugs\n";
    assert!(sent.1.starts_with(opening), "{}", sent.1);
    assert!(sent.1.contains("Do not merge anything"), "{}", sent.1);
    let next = bench.store.schedule(id).unwrap().next_at;
    assert_eq!(next, Some(NINE + DAY));

    // Nothing ends while the agent works or its message waits.
    bench.tick(NINE + HOUR);
    bench.agent.set(Agent::Idle);
    bench.tick(NINE + HOUR + 10);
    bench.tick(NINE + HOUR + 60);
    assert_eq!(bench.last(id).state, RunState::Working);

    // Nor while a command it left behind goes on, up to an hour.
    bench.answer(id, "completed", NINE + 2 * HOUR);
    bench.agent.set(Agent::Background);
    bench.tick(NINE + 2 * HOUR);
    bench.tick(NINE + 3 * HOUR - 60);
    assert_eq!(bench.last(id).state, RunState::Working);
    bench.tick(NINE + 3 * HOUR + 60);
    let run = bench.last(id);
    assert_eq!(run.state, RunState::Done, "{}", run.note);
    assert_eq!(run.result.as_deref(), Some("Found one."));
    assert!(bench.opened.borrow().is_empty());
    assert!(bench.put_away.borrow().is_empty());
}

#[test]
fn a_draft_pull_request_opens_only_for_changes() {
    let bench = Bench::new();
    let id = bench.schedule(daily(true));
    bench.tick(NINE);
    bench.finish(id, "completed", NINE + 60);
    let run = bench.last(id);
    assert_eq!(run.state, RunState::Done);
    assert!(run.note.contains("Nothing changed"), "{}", run.note);

    bench.tick(NINE + DAY);
    let workspace = bench.last(id).workspace.unwrap();
    std::fs::write(bench.folder(&workspace).join("fix"), "x").unwrap();
    bench.finish(id, "completed", NINE + DAY + 60);
    assert_eq!(bench.last(id).state, RunState::Done);
    assert_eq!(*bench.opened.borrow(), [workspace]);
}

#[test]
fn a_time_that_comes_while_a_run_is_at_work_is_skipped() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    bench.tick(NINE);
    bench.tick(NINE + DAY);
    assert_eq!(
        bench.runs(id),
        [(RunState::Skipped, NINE + DAY), (RunState::Working, NINE)]
    );
    assert_eq!(bench.sent.borrow().len(), 1);
}

#[test]
fn a_late_run_begins_once_and_not_after_twelve_hours() {
    let bench = Bench::new();
    let id = bench.schedule(ScheduleSpec {
        when: When::Hour { minute: 0 },
        ..daily(false)
    });
    // Five hours asleep: one run, for the latest time.
    let ticked = tick(&bench.store, &bench, &Berlin, NINE + 5 * HOUR + 60, false).unwrap();
    assert!(ticked.changed);
    assert_eq!(bench.runs(id), [(RunState::Waiting, NINE + 5 * HOUR)]);
    assert!(bench.sent.borrow().is_empty(), "not before it has settled");
    bench.tick(NINE + 5 * HOUR + 120);
    assert_eq!(bench.sent.borrow().len(), 1);

    let daily = bench.schedule(daily(false));
    bench.tick(NINE + 13 * HOUR);
    assert_eq!(bench.runs(daily), [(RunState::Missed, NINE)]);
    let next = bench.store.schedule(daily).unwrap().next_at;
    assert_eq!(next, Some(NINE + DAY));
}

#[test]
fn two_runs_work_at_a_time_and_a_held_one_lets_others_go_first() {
    let bench = Bench::new();
    let ids = [0, 1, 2].map(|_| bench.schedule(daily(false)));
    bench.tick(NINE);
    let states = || ids.map(|id| bench.last(id).state);
    let two = [RunState::Working, RunState::Working, RunState::Waiting];
    assert_eq!(states(), two);
    bench.tick(NINE + HOUR);
    assert_eq!(states(), two);

    bench.agent.set(Agent::Asking);
    bench.tick(NINE + HOUR + 10);
    bench.tick(NINE + HOUR + 20);
    assert_eq!(states(), [RunState::Working; 3]);
    let run = bench.last(ids[0]);
    assert!(run.held);
    assert_eq!(run.note, "The agent has a question for you");

    // One that never got its turn is not begun the next day.
    let late = Bench::new();
    let id = late.schedule(daily(false));
    tick(&late.store, &late, &Berlin, NINE, false).unwrap();
    late.tick(NINE + 13 * HOUR);
    assert_eq!(late.last(id).state, RunState::Missed);
}

#[test]
fn three_failures_in_a_row_pause_a_schedule() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    let fail = |day: i64| {
        bench.tick(NINE + day * DAY);
        bench.finish(id, "failed", NINE + day * DAY + 60)
    };
    fail(0);
    fail(1);
    bench.tick(NINE + 2 * DAY);
    bench.finish(id, "completed", NINE + 2 * DAY + 60);
    fail(3);
    bench.broken.set(true);
    assert!(bench.tick(NINE + 4 * DAY).paused.is_empty());
    assert!(bench.last(id).note.contains("no space left"));
    let paused = bench.tick(NINE + 5 * DAY).paused;
    assert_eq!(paused.len(), 1);
    assert_eq!(
        paused[0].paused_because.as_deref(),
        Some("It failed 3 times in a row")
    );
    assert_eq!(paused[0].next_at, None);
    assert!(bench.tick(NINE + 6 * DAY).paused.is_empty(), "said once");

    // Resumed, it starts counting anew.
    bench
        .store
        .set_schedule_paused(Some(id), false, NINE + 6 * DAY)
        .unwrap();
    let schedule = bench.store.schedule(id).unwrap();
    assert!(!schedule.paused && schedule.paused_because.is_none());
    assert_eq!(bench.store.schedule_failures(id).unwrap(), 0);
}

#[test]
fn a_place_that_is_gone_pauses_the_schedule() {
    let bench = Bench::new();
    let workspace = bench.create_workspace("demo", "Desk").unwrap();
    let thread_id = bench.create_chat(&workspace, "claude", "Talk").unwrap();
    let chat = ScheduleSpec {
        target: Target::Chat { thread_id },
        ..daily(false)
    };
    let id = bench.schedule(chat.clone());
    assert_eq!(bench.store.schedule(id).unwrap().place, "Talk in desk");
    bench.store.archive(&workspace).unwrap();
    let paused = bench.tick(NINE).paused;
    assert_eq!(
        paused[0].paused_because.as_deref(),
        Some("The workspace of the chat is archived")
    );
    assert!(bench.store.create_schedule(chat, MONDAY).is_err());

    let repository = bench.schedule(daily(false));
    bench.store.remove_repository("demo").unwrap();
    let paused = bench.tick(NINE + 60).paused;
    assert_eq!(paused[0].id, repository);
    assert_eq!(
        paused[0].paused_because.as_deref(),
        Some("The repository was removed")
    );
}

#[test]
fn pausing_everything_skips_what_waits_and_resuming_catches_nothing_up() {
    let bench = Bench::new();
    let ids = [0, 1, 2].map(|_| bench.schedule(daily(false)));
    bench.tick(NINE);
    bench
        .store
        .set_schedule_paused(None, true, NINE + 5)
        .unwrap();
    let all = bench.store.schedules().unwrap();
    assert_eq!(all.all_paused_since, Some(NINE + 5));
    assert!(all.schedules.iter().all(|one| one.next_at.is_none()));
    assert_eq!(
        ids.map(|id| bench.last(id).state),
        [RunState::Working, RunState::Working, RunState::Skipped]
    );
    // Neither an edit nor a new schedule gets around it.
    bench
        .store
        .edit_schedule(ids[0], daily(true), NINE + 6)
        .unwrap();
    let new = bench.store.create_schedule(daily(false), NINE + 6).unwrap();
    assert_eq!(new.next_at, None);
    bench.tick(NINE + 3 * DAY);
    assert_eq!(bench.sent.borrow().len(), 2);

    let back = NINE + 3 * DAY + 60;
    bench.store.set_schedule_paused(None, false, back).unwrap();
    let all = bench.store.schedules().unwrap();
    assert!(all.schedules.iter().all(|one| one.next_at > Some(back)));
    bench.tick(back + 1);
    assert_eq!(bench.sent.borrow().len(), 2);
}

#[test]
fn a_pause_stands_when_a_look_read_the_schedule_before_it() {
    for everything in [false, true] {
        for now in [NINE - 60, NINE + 5] {
            let bench = Bench::new();
            let id = bench.schedule(daily(false));
            // Planned by other clock rules, so that a look moves it as well.
            bench.store.set_next_run(id, Some(NINE - 30)).unwrap();
            let read = bench.store.schedule(id).unwrap();
            let paused = (!everything).then_some(id);
            bench.store.set_schedule_paused(paused, true, now).unwrap();
            assert!(!plan(&bench.store, &read, &Berlin, now).unwrap());
            assert_eq!(bench.store.schedule(id).unwrap().next_at, None);
            assert!(bench.runs(id).is_empty());
        }
    }
}

#[test]
fn a_run_that_cannot_be_looked_after_holds_up_no_other_schedule() {
    let bench = Bench::new();
    let broken = bench.schedule(daily(false));
    bench.tick(NINE);
    bench.unreadable.set(bench.last(broken).thread_id);
    let healthy = bench.schedule(daily(false));
    // Its third failure in a row comes in the same look.
    bench
        .store
        .conn
        .execute("UPDATE schedules SET failures = 2 WHERE id = ?1", [healthy])
        .unwrap();
    assert!(bench.tick(NINE + 10).changed);
    let run = bench.last(broken);
    assert_eq!(run.state, RunState::Working);
    assert!(run.note.contains("a broken chat"), "{}", run.note);
    assert_eq!(bench.last(healthy).state, RunState::Working);
    let ticked = bench.finish(healthy, "failed", NINE + 60);
    assert_eq!(bench.last(healthy).state, RunState::Failed);
    assert_eq!(ticked.paused.len(), 1, "the person hears of it");

    // It keeps its place, and goes on once it can be read again.
    bench.unreadable.set(None);
    bench.finish(broken, "completed", NINE + 120);
    assert_eq!(bench.last(broken).state, RunState::Done);
}

#[test]
fn a_run_by_hand_works_while_paused_but_not_twice() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    let store = &bench.store;
    store
        .set_schedule_paused(Some(id), true, NINE - 60)
        .unwrap();
    store.run_schedule_now(id, NINE - 50).unwrap();
    assert!(store.run_schedule_now(id, NINE - 49).is_err());
    bench.tick(NINE - 40);
    let run = bench.last(id);
    assert!(run.by_hand);
    assert_eq!(run.state, RunState::Working);
    assert!(store.schedule(id).unwrap().paused);
}

#[test]
fn a_usage_limit_is_waited_out_and_other_stops_end_the_run() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    bench.tick(NINE);
    let thread = bench.last(id).thread_id.unwrap();
    let reset = NINE + 4 * HOUR;
    bench.stop(thread, "usage_limit", Some(reset), NINE + 60);
    bench.agent.set(Agent::Idle);
    bench.tick(NINE + 70);
    bench.tick(NINE + 2 * HOUR);
    let run = bench.last(id);
    assert_eq!(run.state, RunState::Working);
    assert!(run.held && run.note.contains("limit"), "{}", run.note);
    bench.tick(reset + 13 * HOUR);
    assert_eq!(bench.last(id).state, RunState::Failed);
    let queued = bench.store.list_queued_chat_inputs(thread).unwrap();
    assert!(queued.is_empty(), "its message does not go out any more");

    bench.agent.set(Agent::Busy);
    bench.tick(NINE + DAY);
    let thread = bench.last(id).thread_id.unwrap();
    bench.stop(thread, "sign_in", None, NINE + DAY + 60);
    bench.agent.set(Agent::Idle);
    bench.tick(NINE + DAY + 70);
    assert_eq!(bench.last(id).state, RunState::Working);
    bench.tick(NINE + DAY + 90);
    let run = bench.last(id);
    assert_eq!(run.state, RunState::Failed);
    assert!(run.note.contains("sign in again"), "{}", run.note);
}

#[test]
fn a_person_ends_a_run_by_stopping_or_archiving_and_that_is_no_failure() {
    let bench = Bench::new();
    let id = bench.schedule(daily(true));
    bench.tick(NINE);
    let workspace = bench.last(id).workspace.unwrap();
    std::fs::write(bench.folder(&workspace).join("half"), "x").unwrap();
    bench.finish(id, "interrupted", NINE + 60);
    assert_eq!(bench.last(id).state, RunState::Stopped);
    assert!(bench.opened.borrow().is_empty());

    bench.tick(NINE + DAY);
    let workspace = bench.last(id).workspace.unwrap();
    bench.store.archive(&workspace).unwrap();
    bench.tick(NINE + DAY + 60);
    assert_eq!(bench.last(id).state, RunState::Stopped);
    assert_eq!(bench.store.schedule_failures(id).unwrap(), 0);
}

#[test]
fn a_start_that_was_cut_off_is_not_repeated() {
    let bench = Bench::new();
    let other = bench.schedule(daily(false));
    bench.tick(NINE);
    let id = bench.schedule(daily(false));
    tick(&bench.store, &bench, &Berlin, NINE + 1, false).unwrap();
    let run = bench.last(id).id;
    assert!(bench.store.take_schedule_run(run, NINE + 1).unwrap());

    let lost = bench
        .store
        .give_up_half_started_schedule_runs(NINE + 60)
        .unwrap();
    assert_eq!(lost, 1);
    assert_eq!(bench.last(id).state, RunState::Lost);
    assert_eq!(bench.last(other).state, RunState::Working);
}

#[test]
fn old_workspaces_go_only_when_nothing_would_be_lost() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    let mut names = Vec::new();
    for day in 0..11 {
        bench.tick(NINE + day * DAY);
        let name = bench.last(id).workspace.unwrap();
        let folder = bench.folder(&name);
        let branch = bench.store.get_by_name(&name).unwrap().branch;
        match day {
            // Pushed, committed only here, and not committed at all.
            0 | 1 => {
                std::fs::write(folder.join("fix"), day.to_string()).unwrap();
                git(&folder, &["add", "fix"]);
                git(&folder, &["commit", "-m", "fix"]);
                if day == 0 {
                    git(&folder, &["push", "origin", &branch]);
                }
            }
            2 | 5..=9 => std::fs::write(folder.join("fix"), day.to_string()).unwrap(),
            // Nothing changed on the others.
            _ => {}
        }
        bench.finish(id, "completed", NINE + day * DAY + 60);
        if day == 4 {
            // The person wrote in this one, so it is theirs.
            let thread = bench.last(id).thread_id.unwrap();
            bench.event(thread, NINE + 4 * DAY + HOUR, "completed", "turn");
        }
        names.push((name, folder));
    }
    let put_away = bench.put_away.borrow();
    let of = |day: usize| {
        put_away
            .iter()
            .find(|(name, _)| *name == names[day].0)
            .map(|(_, removed)| *removed)
    };
    assert_eq!(of(0), Some(true), "pushed");
    assert!(!names[0].1.exists());
    assert_eq!(of(1), Some(false), "a commit only here");
    assert_eq!(of(2), Some(false), "files only here");
    assert!(names[1].1.join("fix").exists() && names[2].1.join("fix").exists());
    assert_eq!(of(3), Some(true), "nothing changed");
    assert_eq!(of(4), None, "the person wrote there");
    for (day, name) in names.iter().enumerate().skip(5) {
        assert_eq!(of(day), None, "{name:?}");
    }
    drop(put_away);
    assert!(bench.temp.path().exists());
}

/// An agent renames the workspace of its run, and the folder goes with the
/// next run, but the record keeps the path of that folder.
#[test]
fn a_schedule_goes_on_after_its_workspaces_were_renamed_and_put_away() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    let mut folders = Vec::new();
    for day in 0..6 {
        bench.tick(NINE + day * DAY);
        let run = bench.last(id);
        let name = run
            .workspace
            .unwrap_or_else(|| panic!("day {day}: {:?}", run.state));
        folders.push(bench.folder(&name));
        bench.store.rename(&name, &format!("hello-{day}")).unwrap();
        bench.finish(id, "completed", NINE + day * DAY + 60);
        assert_eq!(bench.last(id).state, RunState::Done, "day {day}");
    }
    assert_eq!(bench.put_away.borrow().len(), 5);
    assert!(folders[..5].iter().all(|folder| !folder.exists()));
    assert!(folders[5].exists());
}

/// Only a person starts shipping, and the chat may have no turn after that.
#[test]
fn a_workspace_the_person_ships_is_never_put_away() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    let mut names = Vec::new();
    for day in 0..4 {
        bench.tick(NINE + day * DAY);
        let at = NINE + day * DAY + 60;
        bench.finish(id, "completed", at);
        let run = bench.last(id);
        let name = run.workspace.unwrap();
        // The first is at work, the second waits for the person.
        if day < 2 {
            let mut ship = bench
                .store
                .start_ship_run(&name, run.thread_id.unwrap(), StartedBy::Person, at)
                .unwrap();
            if day == 1 {
                ship.state = ShipState::NeedsPerson;
                assert!(bench.store.save_ship_run(&ship, at).unwrap());
            }
        }
        names.push(name);
    }
    assert_eq!(*bench.put_away.borrow(), [(names[2].clone(), true)]);
    assert!(bench.folder(&names[0]).exists() && bench.folder(&names[1]).exists());
}

#[test]
fn a_change_to_a_tracked_file_is_never_taken_for_a_note() {
    let bench = Bench::new();
    let root = bench.temp.path().join("demo");
    for (file, text) in [
        (".archductor/prompt-packs/default.toml", "a = 1\n"),
        (
            ".context/plan.md",
            "a plan that is long enough to be found again\n",
        ),
    ] {
        let file = root.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    git(&root, &["add", "-f", ".archductor", ".context"]);
    git(&root, &["commit", "-m", "tracked"]);
    git(&root, &["push", "origin", "main"]);
    let id = bench.schedule(daily(false));
    bench.tick(NINE);
    let name = bench.last(id).workspace.unwrap();
    let folder = bench.folder(&name);
    let has_changes = || bench.store.has_changes(&name).unwrap();
    assert!(!has_changes());
    std::fs::write(folder.join(".context/note.md"), "a note\n").unwrap();
    assert!(!has_changes(), "a note that git does not track");

    std::fs::write(
        folder.join(".archductor/prompt-packs/default.toml"),
        "a = 2\n",
    )
    .unwrap();
    assert!(has_changes(), "a tracked prompt pack");
    git(&folder, &["checkout", "--", ".archductor"]);
    assert!(!has_changes());
    std::fs::write(folder.join(".context/plan.md"), "another plan\n").unwrap();
    assert!(!has_changes(), "a tracked note");
    git(&folder, &["checkout", "--", ".context"]);
    git(&folder, &["mv", ".context/plan.md", "plan.md"]);
    assert!(has_changes(), "a rename out of the notes");
}

/// Archductor writes the brief anew in every workspace, so where git tracks it
/// every workspace has a change that nobody made.
#[test]
fn a_run_that_changed_only_a_tracked_note_is_done_without_a_pull_request() {
    let bench = Bench::new();
    let root = bench.temp.path().join("demo");
    std::fs::create_dir_all(root.join(".context")).unwrap();
    std::fs::write(root.join(".context/brief.md"), "an old brief\n").unwrap();
    git(&root, &["add", "-f", ".context/brief.md"]);
    git(&root, &["commit", "-m", "tracked"]);
    git(&root, &["push", "origin", "main"]);
    let id = bench.schedule(daily(true));
    let mut folders = Vec::new();
    for day in 0..4 {
        bench.tick(NINE + day * DAY);
        folders.push(bench.folder(&bench.last(id).workspace.unwrap()));
        bench.finish(id, "completed", NINE + day * DAY + 60);
        assert_eq!(bench.last(id).state, RunState::Done, "day {day}");
    }
    assert!(bench.opened.borrow().is_empty());
    // Putting old workspaces away is as careful as before.
    assert!(bench.put_away.borrow().is_empty());
    assert!(folders.iter().all(|folder| folder.exists()));
}

#[test]
fn an_agent_that_hangs_is_stopped_after_three_hours_and_frees_its_place() {
    let bench = Bench::new();
    let ids = [0, 1, 2].map(|_| bench.schedule(daily(false)));
    bench.tick(NINE);
    let hung = bench.take_message(ids[0]);
    // The chat of the second one cannot even be read.
    let unreadable = bench.take_message(ids[1]);
    bench.unreadable.set(Some(unreadable));
    let at = bench.look_on(NINE, 179);
    assert_eq!(bench.last(ids[2]).state, RunState::Waiting);
    assert!(bench.stopped.borrow().is_empty());

    bench.tick(at + 60);
    assert_eq!(*bench.stopped.borrow(), [hung, unreadable]);
    for id in [ids[0], ids[1]] {
        let run = bench.last(id);
        assert_eq!(run.state, RunState::Failed);
        assert!(
            run.note.contains("after 3 hours, so it was stopped"),
            "{}",
            run.note
        );
        assert_eq!(bench.store.schedule_failures(id).unwrap(), 1);
        assert!(bench.folder(&run.workspace.unwrap()).exists());
    }
    assert!(bench.put_away.borrow().is_empty());
    assert_eq!(
        bench.last(ids[2]).state,
        RunState::Working,
        "its turn at last"
    );
}

#[test]
fn a_scheduled_slash_command_still_opens_with_its_slash() {
    let bench = Bench::new();
    let mut spec = daily(false);
    spec.prompt = "/review".to_owned();
    bench.schedule(spec);
    bench.tick(NINE);
    let sent = bench.sent.borrow()[0].clone();
    assert!(sent.1.starts_with("/review\n"), "{}", sent.1);
    let line = "\n\n[Archductor] Sent by schedule: Morning look";
    assert!(sent.1.ends_with(line), "{}", sent.1);
    assert_eq!(sent.2, "/review");
}

#[test]
fn a_run_that_took_too_long_is_not_sent_again() {
    // What the service sent after the run's message: nothing, "Continue", the
    // same message once more, or news of what the chat watches.
    for more in 0..4 {
        let bench = Bench::new();
        let id = bench.schedule(daily(false));
        bench.tick(NINE);
        let message = bench.sent.borrow()[0].1.clone();
        let thread = bench.take_message(id);
        match more {
            1 => {
                let stop = "INSERT INTO turn_stops (thread_id, provider, cause, stopped_at)
                            VALUES (?1, 'claude', 'interrupted', 1)";
                bench.store.conn.execute(stop, [thread]).unwrap();
                bench.give(thread, CONTINUE_INPUT);
            }
            2 => bench.give(thread, &message),
            3 => bench.give(thread, &format!("{WATCH_PREFIX} one chat is done")),
            _ => {}
        }
        bench.look_on(NINE, 181);
        assert_eq!(bench.last(id).state, RunState::Failed, "case {more}");
        assert_eq!(*bench.stopped.borrow(), [thread]);
        assert_eq!(bench.store.schedule_failures(id).unwrap(), 1);
        let left = bench.queued(thread);
        assert!(
            left.iter()
                .all(|text| *text != message && text != CONTINUE_INPUT),
            "case {more}: {left:?}"
        );
        assert!(bench.store.list_chat_stops(false).unwrap().is_empty());
    }
}

#[test]
fn only_time_at_work_counts_towards_the_three_hours() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    bench.tick(NINE);
    bench.take_message(id);
    let mut at = bench.look_on(NINE, 100);
    // Asleep for a night, then waiting for an answer.
    at += 9 * HOUR;
    bench.agent.set(Agent::Asking);
    at = bench.look_on(at, 300);
    bench.agent.set(Agent::Busy);
    at = bench.look_on(at, 70);
    assert_eq!(bench.last(id).state, RunState::Working);
    bench.look_on(at, 10);
    assert_eq!(bench.last(id).state, RunState::Failed);
}

#[test]
fn work_of_the_person_is_never_stopped() {
    // What the agent was given, and how the run ends.
    let cases: [(bool, &[&str], RunState); 5] = [
        (false, &[], RunState::Missed),
        (false, &["Mine"], RunState::Missed),
        (true, &["Mine"], RunState::Stopped),
        (true, &[CONTINUE_INPUT, "Mine"], RunState::Stopped),
        (true, &["Mine", CONTINUE_INPUT], RunState::Stopped),
    ];
    for (taken, given, state) in cases {
        for unreadable in [false, true] {
            let bench = Bench::new();
            bench
                .store
                .create_from_prompt("demo", "mine", None, None, None)
                .unwrap();
            let thread = bench.create_chat("mine", "claude", "Mine").unwrap();
            bench.give(thread, "Mine, from before");
            let id = bench.schedule(ScheduleSpec {
                target: Target::Chat { thread_id: thread },
                ..daily(false)
            });
            bench.tick(NINE);
            if taken {
                bench.take_message(id);
            }
            for text in given {
                bench.give(thread, text);
            }
            bench.unreadable.set(unreadable.then_some(thread));
            bench.look_on(NINE, 181);
            let run = bench.last(id);
            assert_eq!(run.state, state, "{given:?}: {}", run.note);
            assert!(bench.stopped.borrow().is_empty());
            assert!(bench.queued(thread).is_empty());
            assert_eq!(bench.store.schedule_failures(id).unwrap(), 0);
        }
    }
}

#[test]
fn a_review_the_person_asked_for_is_never_stopped() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    bench.tick(NINE);
    let thread = bench.take_message(id);
    bench.give(thread, "Look at the comments");
    let kind = "UPDATE provider_inputs SET input_kind = 'review_prompt'
                 WHERE provider_input = 'Look at the comments'";
    assert_eq!(bench.store.conn.execute(kind, []).unwrap(), 1);
    bench.look_on(NINE, 181);
    assert_eq!(bench.last(id).state, RunState::Stopped);
    assert!(bench.stopped.borrow().is_empty());
}

#[test]
fn a_message_taken_out_of_the_queue_does_not_stop_the_chat() {
    let bench = Bench::new();
    let id = bench.schedule(daily(false));
    bench.tick(NINE);
    let thread = bench.last(id).thread_id.unwrap();
    let queued = bench.store.list_queued_chat_inputs(thread).unwrap();
    bench.store.delete_queued_chat_input(queued[0].id).unwrap();
    bench.look_on(NINE, 181);
    let run = bench.last(id);
    assert_eq!(run.state, RunState::Missed, "{}", run.note);
    assert!(bench.stopped.borrow().is_empty());
}
