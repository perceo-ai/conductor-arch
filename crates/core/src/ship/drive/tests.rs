use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;
use crate::repository::{AddRepository, RepositoryStore};
use crate::ship::run::StartedBy;
use crate::test_support::EnvGuard;
use crate::workspace::{tests::install_fake_gh, CreateWorkspace};

/// The branch of workspace `berlin` with pull request #42, a bare repository
/// in GitHub's place, and a `gh` that answers from files.
struct Bench {
    temp: tempfile::TempDir,
    store: WorkspaceStore,
    path: PathBuf,
    agent: RefCell<Agent>,
    asked: RefCell<Vec<(String, String)>>,
    now: i64,
    _env: EnvGuard,
}

impl Host for Bench {
    fn agent(&self, _: &ShipRun) -> Result<Agent> {
        Ok(*self.agent.borrow())
    }
    fn ask(&self, _: &ShipRun, label: &str, prompt: String) -> Result<()> {
        self.asked.borrow_mut().push((label.to_owned(), prompt));
        Ok(())
    }
}

const GH: &str = r#"#!/bin/sh
cd "@TEMP@" || exit 1
[ -f offline ] && { echo "error connecting to api.github.com" >&2; exit 1; }
head=$(git -C github.git rev-parse refs/heads/lc/berlin)
case "$1 $2" in
  "api graphql")
    printf '{"data":{"repository":{"pullRequest":{"state":"%s","isDraft":%s,"isInMergeQueue":%s,"headRefOid":"%s","mergeable":"MERGEABLE","mergeStateStatus":"%s","updatedAt":"%s","baseRefName":"%s","timelineItems":{"nodes":[%s]},"reviewThreads":{"nodes":[%s]},"reviews":{"nodes":[%s]},"comments":{"nodes":[]},"commits":{"nodes":[{"commit":{"oid":"%s","committedDate":"1970-01-01T00:00:00Z","checkSuites":{"nodes":[%s]},"statusCheckRollup":{"contexts":{"nodes":[%s]}}}}]}},"pullRequests":{"nodes":[]}}}}\n' \
      "$(cat state)" "$(cat draft)" "$(cat queued)" "$head" "$(cat merge-state)" "$(cat updated)" "$(cat base)" "$(cat events)" "$(cat threads)" "$(cat reviews)" "$head" "$(cat suites)" "$(cat checks)"
    exit 0 ;;
  "pr view") printf '{"headRefOid":"%s","state":"%s"}\n' "$head" "$(cat state)"; exit 0 ;;
  "api repos/{owner}/{repo}/deployments"*) echo '[]'; exit 0 ;;
  "api repos/{owner}/{repo}/commits/"*) echo '{"statuses":[]}'; exit 0 ;;
esac
echo "$*" >> done
case "$1 $2" in
  "pr merge") [ -f refuse ] && { echo "Head branch was modified" >&2; exit 1; }
              [ -f queue ] && printf true > queued || printf MERGED > state ;;
  "pr ready") printf false > draft; date -u '+{"createdAt":"%Y-%m-%dT%H:%M:%SZ"}' > events ;;
esac
"#;

const LONG_AGO: &str = "1970-01-01T00:00:00Z";
const PASSED: &str = r#"{"name":"build","status":"COMPLETED","conclusion":"SUCCESS"}"#;

fn git(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.test",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

impl Bench {
    fn new() -> Self {
        let mut env = EnvGuard::lock();
        let temp = tempfile::tempdir().unwrap();
        let at = |name: &str| temp.path().join(name);
        let root = at("demo");
        fs::create_dir_all(&root).unwrap();
        git(&root, &["init", "-qb", "main"]);
        git(&root, &["commit", "--allow-empty", "-qm", "initial"]);
        git(
            temp.path(),
            &["clone", "-q", "--bare", "demo", "github.git"],
        );
        git(
            &root,
            &[
                "remote",
                "add",
                "origin",
                at("github.git").to_str().unwrap(),
            ],
        );
        let db = at("state.db");
        RepositoryStore::open(&db)
            .unwrap()
            .add(AddRepository {
                name: Some("demo".to_owned()),
                root_path: root,
                default_branch: Some("main".to_owned()),
                remote_name: "origin".to_owned(),
                workspace_parent_path: Some(at("workspaces")),
            })
            .unwrap();
        let store = WorkspaceStore::open(&db).unwrap();
        let workspace = store
            .create(CreateWorkspace {
                repository_name: "demo".to_owned(),
                name: "berlin".to_owned(),
                branch: "lc/berlin".to_owned(),
                base_ref: Some("main".to_owned()),
            })
            .unwrap();
        let chat = store
            .create_chat_thread("berlin", "claude", "Ship", None)
            .unwrap();
        store
            .record_pull_request(workspace.id, "https://github.com/example/demo/pull/42")
            .unwrap();
        install_fake_gh(
            &mut env,
            temp.path(),
            &GH.replace("@TEMP@", temp.path().to_str().unwrap()),
        );
        store
            .start_ship_run("berlin", chat.id, StartedBy::Person, 1_000)
            .unwrap();
        let bench = Self {
            path: workspace.path,
            store,
            temp,
            agent: RefCell::new(Agent::Idle),
            asked: RefCell::default(),
            now: 2_000,
            _env: env,
        };
        for (file, text) in [
            ("state", "OPEN"),
            ("draft", "false"),
            ("queued", "false"),
            ("merge-state", "CLEAN"),
            ("updated", LONG_AGO),
            ("base", "main"),
            ("events", ""),
            ("suites", ""),
            ("threads", ""),
            ("reviews", ""),
            ("checks", PASSED),
            ("done", ""),
        ] {
            bench.set(file, text);
        }
        bench.commit("work");
        bench.push();
        bench
    }

    fn set(&self, file: &str, text: &str) {
        fs::write(self.temp.path().join(file), text).unwrap();
    }

    fn commit(&self, message: &str) -> String {
        git(&self.path, &["commit", "--allow-empty", "-qm", message]);
        git(&self.path, &["rev-parse", "HEAD"])
    }

    fn push(&self) {
        git(
            &self.path,
            &["push", "-q", "origin", "HEAD:refs/heads/lc/berlin"],
        );
    }

    /// What was done on GitHub so far.
    fn done(&self) -> Vec<String> {
        fs::read_to_string(self.temp.path().join("done"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn step(&mut self) -> ShipRun {
        self.now += 30;
        if let Some(run) = self.store.working_ship_runs().unwrap().pop() {
            advance(&self.store, self, run, self.now).unwrap();
        }
        self.store.latest_ship_run("berlin").unwrap().unwrap()
    }
}

#[test]
fn a_green_draft_is_marked_ready_and_merged_at_its_commit() {
    let mut bench = Bench::new();
    bench.set("draft", "true");
    let head = git(&bench.path, &["rev-parse", "HEAD"]);
    assert_eq!(bench.step().step, Some(NextStep::MarkReady));
    // Checks that leave drafts alone start only now, and GitHub needs a
    // moment to list them. The run knows that without GitHub's word for it.
    bench.set("events", "");
    let run = bench.step();
    assert_eq!(run.step, Some(NextStep::WaitForChecks { checks: vec![] }));
    assert_eq!(bench.done().len(), 1);
    bench.now += 180;
    let run = bench.step();
    assert_eq!(run.state, ShipState::Merged);
    assert_eq!(
        bench.done(),
        [
            "pr ready 42".to_owned(),
            format!("pr merge 42 --squash --match-head-commit {head}"),
        ]
    );
    assert_eq!(
        bench.store.pull_request("berlin").unwrap().unwrap().state,
        "merged"
    );
    bench.step();
    assert_eq!(bench.done().len(), 2, "a finished run does nothing more");
}

#[test]
fn a_failed_check_goes_to_the_agent_once_and_its_fix_is_merged() {
    let mut bench = Bench::new();
    bench.set(
        "checks",
        r#"{"name":"lint","status":"COMPLETED","conclusion":"FAILURE"}"#,
    );
    bench.step();
    {
        let asked = bench.asked.borrow();
        assert_eq!(asked[0].0, "Fix the failed checks: lint");
        assert!(
            asked[0].1.contains("Do not merge or close"),
            "{}",
            asked[0].1
        );
    }
    *bench.agent.borrow_mut() = Agent::Busy;
    assert_eq!(bench.step().note, "The agent is working");
    *bench.agent.borrow_mut() = Agent::Asking;
    assert_eq!(bench.step().note, "The agent has a question for you");

    let fixed = bench.commit("fix");
    bench.push();
    bench.set("checks", PASSED);
    *bench.agent.borrow_mut() = Agent::Idle;
    assert_eq!(
        bench.step().step,
        Some(NextStep::WaitForChecks { checks: vec![] }),
        "one green check right after the push is not all of them"
    );
    bench.now += 180;
    assert_eq!(bench.step().state, ShipState::Merged);
    assert!(bench.done()[0].ends_with(&fixed), "{:?}", bench.done());
    assert_eq!(bench.asked.borrow().len(), 1);
}

#[test]
fn a_comment_left_open_is_handed_to_the_person() {
    let mut bench = Bench::new();
    bench.set("threads", r#"{"isResolved":false}"#);
    bench.step();
    let run = bench.step();
    assert_eq!(run.state, ShipState::NeedsPerson);
    assert!(
        run.note.contains("Resolve the open review comment"),
        "{}",
        run.note
    );
    assert!(bench.done().is_empty());
}

#[test]
fn a_lost_check_is_run_again() {
    let mut bench = Bench::new();
    bench.set(
        "checks",
        r#"{"name":"mac","status":"COMPLETED","conclusion":"CANCELLED","checkSuite":{"workflowRun":{"databaseId":77}}}"#,
    );
    bench.step();
    assert_eq!(bench.done(), ["run rerun 77 --failed"]);
    assert!(bench.asked.borrow().is_empty());
}

#[test]
fn an_old_branch_takes_the_update_github_made() {
    let mut bench = Bench::new();
    let old = git(&bench.path, &["rev-parse", "HEAD"]);
    bench.set("merge-state", "BEHIND");
    bench.step();
    assert!(bench.done()[0].contains(&format!(
        "pulls/42/update-branch -f expected_head_sha={old}"
    )));
    assert_eq!(bench.step().note, "Bringing the branch up to date");
    assert_eq!(bench.done().len(), 1, "it is asked for once");

    // GitHub merges the moved base into the branch.
    let elsewhere = bench.temp.path().join("elsewhere");
    git(
        bench.temp.path(),
        &["clone", "-q", "github.git", "elsewhere"],
    );
    git(
        &elsewhere,
        &["commit", "--allow-empty", "-qm", "base moved"],
    );
    git(&elsewhere, &["push", "-q", "origin", "main"]);
    git(&elsewhere, &["checkout", "-q", "lc/berlin"]);
    git(
        &elsewhere,
        &["merge", "-q", "--no-ff", "-m", "update", "main"],
    );
    git(&elsewhere, &["push", "-q", "origin", "lc/berlin"]);
    bench.set("merge-state", "CLEAN");
    let new = git(&elsewhere, &["rev-parse", "HEAD"]);
    bench.step();
    bench.now += 180;
    assert_eq!(bench.step().state, ShipState::Merged);
    assert_eq!(git(&bench.path, &["rev-parse", "HEAD"]), new);
    assert!(bench.done()[1].ends_with(&new));
}

#[test]
fn someone_elses_commit_is_neither_taken_nor_merged() {
    let mut bench = Bench::new();
    bench.set("merge-state", "BEHIND");
    bench.step();
    let old = git(&bench.path, &["rev-parse", "HEAD"]);
    git(
        bench.temp.path(),
        &["clone", "-q", "-b", "lc/berlin", "github.git", "other"],
    );
    let other = bench.temp.path().join("other");
    git(&other, &["commit", "--allow-empty", "-qm", "surprise"]);
    git(&other, &["push", "-q", "origin", "lc/berlin"]);
    bench.set("merge-state", "CLEAN");
    let run = bench.step();
    assert_eq!(run.state, ShipState::NeedsPerson);
    assert!(run.note.contains("GitHub has commits"), "{}", run.note);
    assert_eq!(git(&bench.path, &["rev-parse", "HEAD"]), old);
    assert_eq!(bench.done().len(), 1);
}

/// A merge commit alone does not make it GitHub's update: this one brings in
/// a branch that is not the base.
#[test]
fn a_merge_of_something_else_than_the_base_is_not_taken() {
    let mut bench = Bench::new();
    bench.set("merge-state", "BEHIND");
    bench.step();
    let old = git(&bench.path, &["rev-parse", "HEAD"]);
    git(
        bench.temp.path(),
        &["clone", "-q", "-b", "lc/berlin", "github.git", "other"],
    );
    let other = bench.temp.path().join("other");
    git(&other, &["checkout", "-qb", "side", "origin/main"]);
    git(&other, &["commit", "--allow-empty", "-qm", "not in main"]);
    git(&other, &["checkout", "-q", "lc/berlin"]);
    git(&other, &["merge", "-q", "--no-ff", "-m", "update", "side"]);
    git(&other, &["push", "-q", "origin", "lc/berlin"]);
    bench.set("merge-state", "CLEAN");
    let run = bench.step();
    assert_eq!(run.state, ShipState::NeedsPerson);
    assert!(run.note.contains("GitHub has commits"), "{}", run.note);
    assert_eq!(git(&bench.path, &["rev-parse", "HEAD"]), old);
}

#[test]
fn another_base_than_the_approved_one_is_asked_about() {
    let mut bench = Bench::new();
    bench.set("suites", RUNNING);
    let run = bench.step();
    assert_eq!(run.step, Some(NextStep::WaitForChecks { checks: vec![] }));
    assert_eq!(run.base.as_deref(), Some("main"));
    bench.set("suites", "");
    bench.set("base", "release");
    let run = bench.step();
    assert_eq!(run.state, ShipState::NeedsPerson);
    assert!(
        run.note.contains("into release") && run.note.contains("into main"),
        "{}",
        run.note
    );
    assert!(bench.done().is_empty());

    // Shipping it again is the person's word for the new one.
    bench
        .store
        .start_ship_run("berlin", run.thread_id, StartedBy::Person, bench.now)
        .unwrap();
    assert_eq!(bench.step().state, ShipState::Merged);
}

#[test]
fn a_queued_merge_is_waited_for() {
    let mut bench = Bench::new();
    bench.set("queue", "");
    let run = bench.step();
    assert_eq!(run.state, ShipState::Working);
    assert!(bench.step().note.contains("queued"));
    bench.set("state", "MERGED");
    assert_eq!(bench.step().state, ShipState::Merged);
    assert_eq!(bench.done().len(), 1);
}

#[test]
fn a_refused_merge_is_tried_once_more_and_then_asked_about() {
    let mut bench = Bench::new();
    bench.set("refuse", "");
    let run = bench.step();
    assert!(run.note.contains("did not work"), "{}", run.note);
    bench.step();
    let run = bench.step();
    assert_eq!(run.state, ShipState::NeedsPerson);
    assert!(
        run.note.contains("Head branch was modified"),
        "{}",
        run.note
    );
    assert_eq!(bench.done().len(), 2);
}

#[test]
fn nothing_happens_while_github_cannot_be_reached() {
    let mut bench = Bench::new();
    bench.set("offline", "");
    let run = bench.step();
    assert_eq!(run.state, ShipState::Working);
    assert!(
        run.note.starts_with("Could not look at the branch"),
        "{}",
        run.note
    );
    fs::remove_file(bench.temp.path().join("offline")).unwrap();
    assert_eq!(bench.step().state, ShipState::Merged);
}

/// Stopped while its pull request was being read: the answer comes too late.
#[test]
fn a_stop_in_the_middle_of_a_look_prevents_the_merge() {
    struct StopsWhileLooking<'a>(&'a Bench);
    impl Host for StopsWhileLooking<'_> {
        fn agent(&self, run: &ShipRun) -> Result<Agent> {
            assert!(self.0.store.stop_ship_run(&run.workspace, 5)?);
            Ok(Agent::Idle)
        }
        fn ask(&self, _: &ShipRun, _: &str, _: String) -> Result<()> {
            unreachable!()
        }
    }
    let bench = Bench::new();
    let run = bench.store.working_ship_runs().unwrap().remove(0);
    let after = advance(&bench.store, &StopsWhileLooking(&bench), run, bench.now).unwrap();
    assert_eq!(after, None);
    assert!(bench.done().is_empty());
    let run = bench.store.latest_ship_run("berlin").unwrap().unwrap();
    assert_eq!(run.state, ShipState::Stopped);
}

const RUNNING: &str = r#"{"status":"IN_PROGRESS","conclusion":null,"workflowRun":{"databaseId":7,"event":"push","workflow":{"databaseId":1,"name":"CI"}}}"#;

/// A bot that reviewed an earlier commit of the pull request.
const REVIEWED_BEFORE: &str =
    r#"{"author":{"__typename":"Bot","login":"bot"},"commit":{"oid":"older"}}"#;

#[test]
fn a_late_review_bot_is_left_out_once_the_person_says_so() {
    let mut bench = Bench::new();
    bench.set("reviews", REVIEWED_BEFORE);
    bench.set("updated", "1970-01-01T00:30:00Z");
    assert_eq!(bench.step().step, Some(NextStep::WaitForReview));
    bench.now += 1_000;
    let run = bench.step();
    assert_eq!(run.state, ShipState::NeedsPerson);
    assert_eq!(
        run.step,
        Some(NextStep::NeedsPerson {
            reason: crate::ship::NeedsPerson::ReviewBotLate
        })
    );

    let store = &bench.store;
    store
        .start_ship_run("berlin", run.thread_id, StartedBy::Person, bench.now)
        .unwrap();
    let told = store.ship_without_review_bot("berlin", bench.now).unwrap();
    assert_eq!(told.without_bot, Some(42));
    // What the button and `pr next` say agrees with the run.
    assert!(matches!(
        store.next_ship_step("berlin").unwrap(),
        NextStep::Merge { .. }
    ));
    let run = bench.step();
    assert_eq!((run.state, run.without_bot), (ShipState::Merged, Some(42)));
}

#[test]
fn going_without_the_review_bot_skips_no_open_comment() {
    let mut bench = Bench::new();
    bench.set("reviews", REVIEWED_BEFORE);
    bench.set("threads", r#"{"isResolved":false}"#);
    bench
        .store
        .ship_without_review_bot("berlin", bench.now)
        .unwrap();
    assert_eq!(
        bench.step().step,
        Some(NextStep::AnswerReview { threads: 1 })
    );
    assert!(bench.done().is_empty());
}

#[test]
fn going_without_the_review_bot_is_for_one_pull_request() {
    let bench = Bench::new();
    let store = &bench.store;
    let first = store.ship_without_review_bot("berlin", 2_000).unwrap();
    store.stop_ship_run("berlin", 2_001).unwrap();
    let again = store
        .start_ship_run("berlin", first.thread_id, StartedBy::Person, 2_002)
        .unwrap();
    assert_eq!(again.without_bot, Some(42), "the same pull request");

    store.stop_ship_run("berlin", 2_003).unwrap();
    let id = store.get_by_name("berlin").unwrap().id;
    store
        .record_pull_request(id, "https://github.com/example/demo/pull/43")
        .unwrap();
    let other = store
        .start_ship_run("berlin", first.thread_id, StartedBy::Person, 2_004)
        .unwrap();
    assert_eq!(other.without_bot, None);
}

#[test]
fn a_step_taken_by_hand_is_the_one_that_was_seen() {
    let bench = Bench::new();
    let store = &bench.store;
    let seen = store.next_ship_step("berlin").unwrap();
    let NextStep::Merge { head, .. } = seen.clone() else {
        panic!("{seen:?}");
    };
    assert!(
        store.take_ship_step("berlin", &seen).is_err(),
        "a run is at it"
    );
    store.stop_ship_run("berlin", 2_000).unwrap();

    bench.set("threads", r#"{"isResolved":false}"#);
    let refused = store.take_ship_step("berlin", &seen).unwrap_err();
    assert!(
        refused.to_string().contains("open review comment"),
        "{refused}"
    );
    let comment = store.next_ship_step("berlin").unwrap();
    assert!(store.take_ship_step("berlin", &comment).is_err());
    assert!(bench.done().is_empty());

    bench.set("threads", "");
    bench.set("draft", "true");
    assert_eq!(
        store
            .take_ship_step("berlin", &NextStep::MarkReady)
            .unwrap(),
        NextStep::WaitForChecks { checks: vec![] },
        "its checks may start only now"
    );
    assert!(store.take_ship_step("berlin", &seen).is_err());
    bench.set("events", "");
    assert_eq!(
        store.take_ship_step("berlin", &seen).unwrap(),
        NextStep::Merged
    );
    assert_eq!(
        bench.done(),
        [
            "pr ready 42".to_owned(),
            format!("pr merge 42 --squash --match-head-commit {head}"),
        ]
    );
}
