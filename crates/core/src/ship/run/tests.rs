use std::path::Path;
use std::process::Command;

use super::*;
use crate::repository::{AddRepository, RepositoryStore};
use crate::ship::NeedsPerson;
use crate::workspace::CreateWorkspace;

fn run() -> ShipRun {
    ShipRun {
        id: 1,
        workspace: "berlin".to_owned(),
        repository_id: 1,
        thread_id: 7,
        started_by: StartedBy::Person,
        state: ShipState::Working,
        step: None,
        note: String::new(),
        head: None,
        head_since: None,
        tried: Tried::default(),
        base: None,
        without_bot: None,
        started_at: 0,
        updated_at: 0,
    }
}

fn fix(check: &str) -> NextStep {
    NextStep::FixChecks {
        checks: vec![check.to_owned()],
    }
}

fn asks_a_person(next: &Move) -> bool {
    matches!(
        next,
        Move::End {
            state: ShipState::NeedsPerson,
            ..
        }
    )
}

#[test]
fn the_agent_gets_three_rounds_of_fixes_over_all_reasons() {
    let mut run = run();
    assert_eq!(run.next_move(&fix("lint"), "a", true), Move::AskAgent);
    assert_eq!(
        run.next_move(&NextStep::AnswerReview { threads: 2 }, "b", true),
        Move::AskAgent
    );
    assert_eq!(
        run.next_move(&NextStep::ResolveConflicts, "c", true),
        Move::AskAgent
    );
    assert!(asks_a_person(&run.next_move(&fix("lint"), "d", true)));
    // Pushing what it already made is not a repair.
    assert_eq!(run.next_move(&NextStep::Push, "d", true), Move::AskAgent);
}

#[test]
fn an_agent_that_changed_nothing_is_not_asked_the_same_again() {
    let mut run = run();
    assert_eq!(run.next_move(&NextStep::Push, "a", true), Move::AskAgent);
    assert!(asks_a_person(&run.next_move(&NextStep::Push, "a", true)));

    let mut run = self::run();
    let review = |threads| NextStep::AnswerReview { threads };
    assert_eq!(run.next_move(&review(3), "a", true), Move::AskAgent);
    // Fewer open comments at the same commit is progress.
    assert_eq!(run.next_move(&review(1), "a", true), Move::AskAgent);
    assert!(asks_a_person(&run.next_move(&review(1), "a", true)));
}

#[test]
fn a_check_is_run_again_twice_per_commit() {
    let mut run = run();
    let lost = NextStep::RerunChecks {
        checks: vec!["mac".to_owned(), "gate".to_owned()],
        runs: vec![5],
    };
    let again = Move::Rerun { runs: vec![5] };
    run.see_head("a", 10);
    assert_eq!(run.next_move(&lost, "a", true), again);
    assert_eq!(run.next_move(&lost, "a", true), again);
    assert!(asks_a_person(&run.next_move(&lost, "a", true)));
    run.see_head("a", 20);
    assert_eq!(run.head_since, Some(20), "marked as ready, for example");
    assert!(asks_a_person(&run.next_move(&lost, "a", true)));
    run.see_head("b", 30);
    assert_eq!(run.head_since, Some(30));
    assert_eq!(run.next_move(&lost, "b", true), again);

    let elsewhere = NextStep::RerunChecks {
        checks: vec!["other".to_owned()],
        runs: vec![],
    };
    assert!(asks_a_person(&run.next_move(&elsewhere, "b", true)));
}

#[test]
fn the_branch_is_updated_five_times_and_only_when_it_is_its_turn() {
    let mut run = run();
    assert_eq!(
        run.next_move(&NextStep::UpdateBranch, "a", false),
        Move::Wait
    );
    for _ in 0..BRANCH_UPDATES {
        assert_eq!(
            run.next_move(&NextStep::UpdateBranch, "a", true),
            Move::UpdateBranch {
                head: "a".to_owned()
            }
        );
    }
    assert!(asks_a_person(&run.next_move(
        &NextStep::UpdateBranch,
        "a",
        true
    )));
}

#[test]
fn it_merges_the_commit_of_the_step_and_ends_when_that_is_done() {
    let mut run = run();
    let merge = NextStep::Merge {
        head: "a".to_owned(),
        base: "main".to_owned(),
    };
    for _ in 0..MERGE_TRIES {
        assert_eq!(
            run.next_move(&merge, "a", true),
            Move::Merge {
                head: "a".to_owned()
            }
        );
    }
    assert!(asks_a_person(&run.next_move(&merge, "a", true)));
    assert!(matches!(
        run.next_move(&NextStep::Merged, "a", true),
        Move::End {
            state: ShipState::Merged,
            ..
        }
    ));
    let blocked = NextStep::NeedsPerson {
        reason: NeedsPerson::Approval,
    };
    assert_eq!(
        run.next_move(&blocked, "a", true),
        needs_person("Someone has to approve the pull request".to_owned())
    );
}

#[test]
fn waiting_changes_nothing() {
    let mut run = run();
    let before = run.clone();
    for step in [
        NextStep::WaitForChecks { checks: vec![] },
        NextStep::WaitForReview,
        NextStep::WaitForGitHub,
        NextStep::WaitForMerge,
    ] {
        assert_eq!(run.next_move(&step, "a", true), Move::Wait);
    }
    assert_eq!(run, before);
}

fn store(temp: &Path) -> (WorkspaceStore, i64) {
    let root = temp.join("demo");
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(args)
            .status()
            .unwrap()
            .success());
    };
    std::fs::create_dir_all(&root).unwrap();
    git(&["init", "-qb", "main"]);
    git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.test",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--allow-empty",
        "-qm",
        "initial",
    ]);
    let db = temp.join("state.db");
    RepositoryStore::open(&db)
        .unwrap()
        .add(AddRepository {
            name: Some("demo".to_owned()),
            root_path: root,
            default_branch: Some("main".to_owned()),
            remote_name: "origin".to_owned(),
            workspace_parent_path: Some(temp.join("workspaces")),
        })
        .unwrap();
    let store = WorkspaceStore::open(&db).unwrap();
    for name in ["berlin", "oslo"] {
        store
            .create(CreateWorkspace {
                repository_name: "demo".to_owned(),
                name: name.to_owned(),
                branch: format!("lc/{name}"),
                base_ref: Some("main".to_owned()),
            })
            .unwrap();
    }
    let chat = store
        .create_chat_thread("berlin", "claude", "Ship", None)
        .unwrap()
        .id;
    (store, chat)
}

#[test]
fn a_run_is_kept_with_all_it_tried() {
    let temp = tempfile::tempdir().unwrap();
    let (store, chat) = store(temp.path());
    let by = StartedBy::PersonOnCommandLine;
    let mut run = store.start_ship_run("berlin", chat, by, 100).unwrap();
    assert_eq!((run.state, run.thread_id), (ShipState::Working, chat));
    assert_eq!(run.started_by, by);

    run.see_head("a", 110);
    run.next_move(&fix("lint"), "a", true);
    run.step = Some(fix("lint"));
    run.note = "Fixing".to_owned();
    run.base = Some("main".to_owned());
    assert!(store.save_ship_run(&run, 120).unwrap());
    run.updated_at = 120;
    assert_eq!(store.working_ship_runs().unwrap(), vec![run.clone()]);
    // Pressing twice does not start a second one or give new tries.
    let again = store.start_ship_run("berlin", chat, StartedBy::PersonInApp, 130);
    assert_eq!(again.unwrap(), run, "nor another who started it");
}

#[test]
fn stopping_wins_over_what_was_under_way() {
    let temp = tempfile::tempdir().unwrap();
    let (store, chat) = store(temp.path());
    let mut run = store
        .start_ship_run("berlin", chat, StartedBy::Person, 100)
        .unwrap();
    assert!(store.stop_ship_run("berlin", 110).unwrap());
    assert!(!store.stop_ship_run("berlin", 111).unwrap());

    run.state = ShipState::Merged;
    assert!(!store.save_ship_run(&run, 120).unwrap());
    let kept = store.latest_ship_run("berlin").unwrap().unwrap();
    assert_eq!((kept.state, kept.updated_at), (ShipState::Stopped, 110));
    assert!(store.working_ship_runs().unwrap().is_empty());

    let next = store
        .start_ship_run("berlin", chat, StartedBy::Person, 130)
        .unwrap();
    assert_ne!(next.id, run.id);
    assert_eq!(kept.note, "Stopped");
    assert_eq!(next.tried, Tried::default());
}

#[test]
fn stopping_says_when_the_merge_may_be_out_of_its_hands() {
    let temp = tempfile::tempdir().unwrap();
    let (store, chat) = store(temp.path());
    let mut run = store
        .start_ship_run("berlin", chat, StartedBy::Person, 100)
        .unwrap();
    run.step = Some(NextStep::WaitForMerge);
    assert!(store.save_ship_run(&run, 110).unwrap());
    assert!(store.stop_ship_run("berlin", 120).unwrap());
    let note = store.latest_ship_run("berlin").unwrap().unwrap().note;
    assert!(note.contains("can still happen"), "{note}");
}

#[test]
fn only_an_open_chat_of_the_workspace_can_ship_it() {
    let temp = tempfile::tempdir().unwrap();
    let (store, chat) = store(temp.path());
    assert!(store
        .start_ship_run("oslo", chat, StartedBy::Person, 1)
        .is_err());
    assert!(store
        .start_ship_run("berlin", chat + 100, StartedBy::Person, 1)
        .is_err());
    assert!(store.latest_ship_run("berlin").unwrap().is_none());
}

#[test]
fn a_record_that_cannot_be_read_gives_no_new_tries() {
    let temp = tempfile::tempdir().unwrap();
    let (store, chat) = store(temp.path());
    store
        .start_ship_run("berlin", chat, StartedBy::Person, 1)
        .unwrap();
    store
        .conn
        .execute("UPDATE ship_runs SET tried_json = '?'", [])
        .unwrap();
    let mut run = store.working_ship_runs().unwrap().remove(0);
    assert!(asks_a_person(&run.next_move(&fix("lint"), "a", true)));
}

#[test]
fn a_look_under_way_does_not_overrule_going_without_the_review_bot() {
    let temp = tempfile::tempdir().unwrap();
    let (store, chat) = store(temp.path());
    let mut looked_at = store
        .start_ship_run("berlin", chat, StartedBy::Person, 1)
        .unwrap();
    assert!(store.ship_without_review_bot("berlin", 2).is_err());
    let id = store.get_by_name("berlin").unwrap().id;
    store
        .record_pull_request(id, "https://github.com/example/demo/pull/42")
        .unwrap();
    store.ship_without_review_bot("berlin", 3).unwrap();

    looked_at.state = ShipState::NeedsPerson;
    assert!(!store.save_ship_run(&looked_at, 4).unwrap());
    let run = store.latest_ship_run("berlin").unwrap().unwrap();
    assert_eq!((run.state, run.without_bot), (ShipState::Working, Some(42)));
}
