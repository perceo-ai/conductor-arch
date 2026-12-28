use super::*;
use crate::repository::{AddRepository, RepositoryStore};
use serde_json::json;
use std::process::Command;

const RESET: i64 = 1_795_406_400;

fn refusal(info: Value) -> TurnStop {
    claude_refusal(&json!({"type": "rate_limit_event", "rate_limit_info": info}))
}

#[test]
fn a_refused_plan_window_is_a_usage_limit_with_its_reset_time() {
    for window in [
        "five_hour",
        "seven_day",
        "seven_day_opus",
        "seven_day_sonnet",
    ] {
        // `out_of_credits` only says credits could not cover for the plan; the
        // plan window itself still opens again.
        let stop = refusal(json!({
            "status": "rejected", "rateLimitType": window, "resetsAt": RESET,
            "overageStatus": "rejected", "overageDisabledReason": "out_of_credits",
            "isUsingOverage": false,
        }));
        assert_eq!(stop.cause, TurnStopCause::UsageLimit);
        assert_eq!(stop.window.as_deref(), Some(window));
        assert_eq!(stop.resets_at, Some(RESET));
    }
}

#[test]
fn a_refusal_not_understood_is_unclear() {
    for info in [
        json!({"status": "blocked", "rateLimitType": "five_hour", "resetsAt": RESET}),
        json!({"status": "rejected", "rateLimitType": "lunar_month", "resetsAt": RESET}),
        json!({"status": "rejected", "resetsAt": RESET}),
        json!({"rateLimitType": "five_hour", "resetsAt": RESET}),
        json!({"status": "rejected", "rateLimitType": "five_hour", "isUsingOverage": true}),
    ] {
        let stop = refusal(info.clone());
        assert_eq!(stop.cause, TurnStopCause::Unclear, "{info}");
        assert_eq!(stop.resets_at, None, "{info}");
    }
    let bare = claude_refusal(&json!({"type": "rate_limit_event"}));
    assert_eq!(bare.cause, TurnStopCause::Unclear);
}

#[test]
fn a_reset_time_in_another_unit_is_not_believed() {
    let stop = refusal(json!({
        "status": "rejected", "rateLimitType": "five_hour", "resetsAt": RESET * 1000,
    }));
    assert_eq!(stop.cause, TurnStopCause::UsageLimit);
    assert_eq!(stop.resets_at, None);
}

#[test]
fn overage_sign_in_and_billing_are_not_usage_limits() {
    let overage = refusal(json!({"status": "rejected", "rateLimitType": "overage"}));
    assert_eq!(overage.cause, TurnStopCause::SpendCap);
    let cause = |result: Value| claude_failed_result(&result).cause;
    assert_eq!(
        cause(json!({"error": "authentication_failed"})),
        TurnStopCause::SignIn
    );
    assert_eq!(
        cause(json!({"api_error_status": 401})),
        TurnStopCause::SignIn
    );
    assert_eq!(
        cause(json!({"error": "billing_error"})),
        TurnStopCause::SpendCap
    );
    // Plan limits and short rate limits share this one.
    assert_eq!(
        cause(json!({"error": "rate_limit", "api_error_status": 429})),
        TurnStopCause::Unclear
    );
    // Wording alone never decides.
    assert_eq!(
        cause(json!({"result": "You've hit your usage limit"})),
        TurnStopCause::Unclear
    );
}

fn codex_failed(info: Value) -> Value {
    json!({"method": "turn/completed", "params": {"threadId": "own", "turn": {
        "id": "t1", "status": "failed",
        "error": {"message": "secret words", "codexErrorInfo": info},
    }}})
}

fn codex_limits(limits: Value) -> Value {
    json!({"method": "account/rateLimits/updated", "params": {"rateLimits": limits}})
}

fn codex_stop(messages: &[Value]) -> TurnStop {
    let mut tracker = CodexStopTracker::default();
    let last = messages
        .iter()
        .filter_map(|message| tracker.observe(message, Some("own")))
        .last();
    match last {
        Some(CodexStopSignal::Stopped(stop)) => stop,
        other => panic!("no stop: {other:?}"),
    }
}

#[test]
fn codex_usage_limit_takes_the_reset_of_the_last_used_up_window() {
    let stop = codex_stop(&[
        codex_limits(json!({
            "primary": {"usedPercent": 100, "windowDurationMins": 300, "resetsAt": RESET},
            "secondary": {"usedPercent": 100, "windowDurationMins": 10080, "resetsAt": RESET + 900},
        })),
        // Sparse update: the nulls do not erase what was known.
        codex_limits(json!({"primary": null, "secondary": null, "spendControlReached": false})),
        codex_failed(json!("usageLimitExceeded")),
    ]);
    assert_eq!(stop.cause, TurnStopCause::UsageLimit);
    assert_eq!(stop.window.as_deref(), Some("seven_day"));
    assert_eq!(stop.resets_at, Some(RESET + 900));
}

#[test]
fn codex_usage_limit_without_a_used_up_window_has_no_reset_time() {
    let stop = codex_stop(&[
        codex_limits(json!({"primary": {"usedPercent": 40, "resetsAt": RESET}})),
        codex_failed(json!("usageLimitExceeded")),
    ]);
    assert_eq!(stop.cause, TurnStopCause::UsageLimit);
    assert_eq!((stop.window, stop.resets_at), (None, None));
}

#[test]
fn codex_causes_are_told_apart() {
    for (info, cause) in [
        (json!("rateLimitExceeded"), TurnStopCause::RateLimit),
        (json!("unauthorized"), TurnStopCause::SignIn),
        (json!("sessionBudgetExceeded"), TurnStopCause::SpendCap),
        (json!("serverOverloaded"), TurnStopCause::Unclear),
        (
            json!({"httpConnectionFailed": {"httpStatusCode": 429}}),
            TurnStopCause::Unclear,
        ),
        (Value::Null, TurnStopCause::Unclear),
    ] {
        assert_eq!(
            codex_stop(&[codex_failed(info.clone())]).cause,
            cause,
            "{info}"
        );
    }
    for limits in [
        json!({"spendControlReached": true}),
        json!({"rateLimitReachedType": "workspace_member_credits_depleted"}),
    ] {
        let stop = codex_stop(&[
            codex_limits(limits.clone()),
            codex_failed(json!("usageLimitExceeded")),
        ]);
        assert_eq!(stop.cause, TurnStopCause::SpendCap, "{limits}");
    }
}

#[test]
fn codex_retries_sub_agents_and_stopped_turns_are_not_stops() {
    let mut tracker = CodexStopTracker::default();
    let error = |retry: bool, thread: &str| {
        json!({"method": "error", "params": {"threadId": thread, "turnId": "t1",
            "willRetry": retry, "error": {"message": "m", "codexErrorInfo": "usageLimitExceeded"}}})
    };
    let completed = |status: &str| {
        json!({"method": "turn/completed",
            "params": {"threadId": "own", "turn": {"id": "t1", "status": status}}})
    };
    assert_eq!(tracker.observe(&error(true, "own"), Some("own")), None);
    assert_eq!(tracker.observe(&completed("completed"), Some("own")), None);
    let mut child = codex_failed(json!("usageLimitExceeded"));
    child["params"]["threadId"] = json!("child");
    assert_eq!(tracker.observe(&child, Some("own")), None);
    assert_eq!(tracker.observe(&error(false, "own"), Some("own")), None);
    assert_eq!(
        tracker.observe(&completed("interrupted"), Some("own")),
        None
    );

    // The reason may come only in the error before the failed turn.
    tracker.observe(&error(false, "own"), Some("own"));
    let Some(CodexStopSignal::Stopped(stop)) = tracker.observe(&completed("failed"), Some("own"))
    else {
        panic!("the failed turn is a stop");
    };
    assert_eq!(stop.cause, TurnStopCause::UsageLimit);

    // When the turn itself names another reason, that one counts.
    tracker.observe(&error(false, "own"), Some("own"));
    let Some(CodexStopSignal::Stopped(stop)) =
        tracker.observe(&codex_failed(json!("serverOverloaded")), Some("own"))
    else {
        panic!("the failed turn is a stop");
    };
    assert_eq!(stop.cause, TurnStopCause::Unclear);
    assert_eq!(stop.resets_at, None);
}

#[test]
fn a_shape_keeps_codes_and_drops_every_text() {
    let shape = redacted_shape(&json!({
        "type": "result", "subtype": "success", "is_error": true, "api_error_status": 429,
        "error": "You have hit the limit, Alex",
        "result": "secret words",
        "session_id": "0b7c",
        "status": "secret words",
        "/Users/alex/project": 1,
        "list": ["secret words"],
        "rate_limit_info": {"status": "rejected", "resetsAt": RESET, "newField": "brand_new"},
    }));
    let printed = shape.to_string();
    for private in ["secret", "Alex", "alex", "0b7c", "brand_new"] {
        assert!(!printed.contains(private), "{private} in {printed}");
    }
    assert_eq!(shape["type"], "result");
    assert_eq!(shape["error"], "<text>");
    assert_eq!(shape["rate_limit_info"]["status"], "rejected");
    assert_eq!(shape["rate_limit_info"]["newField"], "<text>");
    let method = redacted_shape(&codex_limits(json!({"limitId": "codex"})));
    assert_eq!(method["method"], "account/rateLimits/updated");
}

fn store_with_chat(temp: &tempfile::TempDir) -> (WorkspaceStore, i64) {
    let repo = temp.path().join("demo");
    std::fs::create_dir_all(&repo).unwrap();
    for args in [
        &["init", "--initial-branch", "main"][..],
        &[
            "-c",
            "user.name=Archductor",
            "-c",
            "user.email=archductor@example.test",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-m",
            "initial",
        ][..],
    ] {
        let run = Command::new("git").arg("-C").arg(&repo).args(args).output();
        assert!(run.unwrap().status.success());
    }
    let db_path = temp.path().join("state.db");
    RepositoryStore::open(&db_path)
        .unwrap()
        .add(AddRepository {
            name: Some("demo".to_owned()),
            root_path: repo,
            default_branch: Some("main".to_owned()),
            remote_name: "origin".to_owned(),
            workspace_parent_path: Some(temp.path().join("workspaces")),
        })
        .unwrap();
    let store = WorkspaceStore::open(&db_path).unwrap();
    store
        .create(crate::workspace::CreateWorkspace {
            repository_name: "demo".to_owned(),
            name: "helix".to_owned(),
            branch: "archductor/helix".to_owned(),
            base_ref: None,
        })
        .unwrap();
    let thread = store
        .create_chat_thread("helix", "claude", "Chat", None)
        .unwrap();
    (store, thread.id)
}

#[test]
fn a_stop_outlives_a_reopen_and_ends_when_the_chat_goes_on() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    assert!(!store.clear_turn_stop(thread_id).unwrap());

    store
        .record_turn_stop(
            thread_id,
            &claude_failed_result(&json!({"error": "unknown"})),
        )
        .unwrap();
    let limit = refusal(json!({
        "status": "rejected", "rateLimitType": "five_hour", "resetsAt": RESET,
    }));
    store.record_turn_stop(thread_id, &limit).unwrap();
    drop(store);

    let store = WorkspaceStore::open(temp.path().join("state.db")).unwrap();
    let current = store.list_chat_stops(false).unwrap();
    assert_eq!(current.len(), 1, "a chat has one current stop");
    assert_eq!(current[0].cause, TurnStopCause::UsageLimit);
    assert_eq!(current[0].resets_at, Some(RESET));
    assert_eq!(current[0].workspace, "helix");
    assert_eq!(current[0].shapes, limit.shapes);

    assert!(store.clear_turn_stop(thread_id).unwrap());
    assert!(store.list_chat_stops(false).unwrap().is_empty());
    let past = store.list_chat_stops(true).unwrap();
    assert_eq!(past.len(), 1, "both reports were about one stop");
    assert!(past[0].cleared_at.is_some());
}

#[test]
fn past_stops_are_bounded_and_the_current_one_is_kept() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let stop = claude_failed_result(&json!({"error": "unknown"}));
    for _ in 0..KEPT_CLEARED_STOPS + 5 {
        store.clear_turn_stop(thread_id).unwrap();
        store.record_turn_stop(thread_id, &stop).unwrap();
    }
    let all = store.list_chat_stops(true).unwrap();
    assert_eq!(all.len() as i64, KEPT_CLEARED_STOPS + 1);
    assert_eq!(all[0].cleared_at, None);
}

#[test]
fn a_stop_reads_as_one_sentence() {
    let mut stop = ChatStop {
        id: 1,
        thread_id: 1,
        workspace: "helix".to_owned(),
        chat_title: "Chat".to_owned(),
        provider: "claude".to_owned(),
        cause: TurnStopCause::UsageLimit,
        window: Some("five_hour".to_owned()),
        resets_at: Some(RESET),
        stopped_at: RESET - 9000,
        cleared_at: None,
        waiting_messages: 2,
        holds_queue: true,
        sends_at: Some(RESET + 60),
        parked: false,
        continuing: false,
        can_continue: true,
        cut_off_again: false,
        continues_at: None,
        shapes: Vec::new(),
    };
    assert_eq!(
        stop.describe(RESET - 7801),
        "5-hour usage limit reached; resets in 2h 11m"
    );
    assert_eq!(
        stop.describe(RESET),
        "5-hour usage limit reached; it has reset since"
    );
    let waiting = |stop: &ChatStop| stop.describe_waiting(RESET);
    assert_eq!(
        waiting(&stop).as_deref(),
        Some("2 messages wait and will be sent by themselves")
    );
    // Another chat's weekly limit counts for this one too.
    stop.sends_at = Some(RESET + 7200);
    assert_eq!(
        waiting(&stop).as_deref(),
        Some("2 messages wait and will be sent by themselves in 2h 0m")
    );
    stop.continuing = true;
    assert_eq!(
        waiting(&stop).as_deref(),
        Some("continues by itself in 2h 0m")
    );
    stop.continuing = false;
    stop.sends_at = None;
    stop.waiting_messages = 1;
    assert_eq!(
        waiting(&stop).as_deref(),
        Some("1 message waits until you send another")
    );
    stop.holds_queue = false;
    assert_eq!(waiting(&stop), None);
    stop.resets_at = None;
    assert!(stop
        .describe(RESET)
        .ends_with("the reset time is not known"));
}

fn limit_until(resets_at: Option<i64>) -> TurnStop {
    refusal(json!({
        "status": "rejected", "rateLimitType": "five_hour", "resetsAt": resets_at,
    }))
}

#[test]
fn only_messages_that_can_go_out_are_due() {
    let temp = tempfile::tempdir().unwrap();
    let (store, first) = store_with_chat(&temp);
    let reset = epoch_now() + 1000;
    let due = |now: i64| -> Vec<i64> {
        let due = store.held_queues_due(now).unwrap();
        due.into_iter().map(|(thread, _)| thread).collect()
    };
    let queue = |thread: i64| {
        store
            .enqueue_chat_input(
                thread,
                "next",
                None,
                crate::archcar::protocol::ArchcarInputKind::User,
                crate::workspace::SessionKind::CLAUDE,
            )
            .unwrap();
    };
    store
        .record_turn_stop(first, &limit_until(Some(reset)))
        .unwrap();
    assert!(due(reset + 60).is_empty(), "nothing waits");
    queue(first);
    assert!(due(reset + 59).is_empty());
    assert_eq!(due(reset + 60), [first]);
    // The machine slept through the reset.
    assert_eq!(due(reset + 12 * 3600), [first]);
    assert!(due(reset + 12 * 3600 + 1).is_empty());

    // Unknown, or over already when the provider refused.
    for useless in [None, Some(epoch_now() - 10)] {
        store
            .record_turn_stop(first, &limit_until(useless))
            .unwrap();
        assert!(store.chat_queue_is_held(first).unwrap());
        assert!(due(reset + 60).is_empty(), "{useless:?}");
    }

    // Another chat ran into the same window again after the reset.
    store
        .record_turn_stop(first, &limit_until(Some(reset)))
        .unwrap();
    let second = store
        .create_chat_thread("helix", "claude", "Second", None)
        .unwrap()
        .id;
    store
        .record_turn_stop(second, &limit_until(Some(reset + 18_000)))
        .unwrap();
    store
        .conn
        .execute(
            "UPDATE turn_stops SET stopped_at = ?1 WHERE thread_id = ?2",
            [reset + 60, second],
        )
        .unwrap();
    assert!(due(reset + 90).is_empty());
    assert_eq!(due(reset + 18_060), [first]);
}

#[test]
fn a_refusal_after_the_release_holds_the_queue_again() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let limit = limit_until(Some(RESET));
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(store.release_held_queue(thread_id).unwrap());
    assert!(!store.release_held_queue(thread_id).unwrap(), "only once");
    assert!(!store.chat_queue_is_held(thread_id).unwrap());
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(store.chat_queue_is_held(thread_id).unwrap());
}

/// Failure this guards: a provider that keeps naming a reset that has passed
/// would get the waiting messages one after another, each refused.
#[test]
fn a_reset_that_changed_nothing_does_not_release_twice() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let now = epoch_now();
    let limit = limit_until(Some(now - 100));
    store.record_turn_stop(thread_id, &limit).unwrap();
    store
        .conn
        .execute("UPDATE turn_stops SET stopped_at = ?1", [now - 9000])
        .unwrap();
    store
        .enqueue_chat_input(
            thread_id,
            "next",
            None,
            crate::archcar::protocol::ArchcarInputKind::User,
            crate::workspace::SessionKind::CLAUDE,
        )
        .unwrap();
    assert_eq!(store.held_queues_due(now).unwrap().len(), 1);
    store.release_held_queue(thread_id).unwrap();
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(store.chat_queue_is_held(thread_id).unwrap());
    assert!(store.held_queues_due(now + 1000).unwrap().is_empty());
}

#[test]
fn sending_ends_what_stopping_the_chat_began() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let limit = limit_until(Some(RESET));
    store.record_turn_stop(thread_id, &limit).unwrap();
    store
        .conn
        .execute("UPDATE turn_stops SET parked_at = 1", [])
        .unwrap();
    // Refused again without the person having sent anything: still parked.
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(store.list_chat_stops(false).unwrap()[0].parked);
    store.resume_held_queue(thread_id).unwrap();
    store.record_turn_stop(thread_id, &limit).unwrap();
    let stop = &store.list_chat_stops(false).unwrap()[0];
    assert!(stop.holds_queue && !stop.parked);
}

/// A service update: the stop was written by the version before messages were
/// held, and the new one opens that database.
#[test]
fn a_limit_from_before_the_update_holds_the_queue_after_it() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let reset = epoch_now() + 1000;
    store
        .record_turn_stop(thread_id, &limit_until(Some(reset)))
        .unwrap();
    store
        .enqueue_chat_input(
            thread_id,
            "next",
            None,
            crate::archcar::protocol::ArchcarInputKind::User,
            crate::workspace::SessionKind::CLAUDE,
        )
        .unwrap();
    store
        .conn
        .execute_batch(
            "ALTER TABLE turn_stops DROP COLUMN released_at;
             ALTER TABLE turn_stops DROP COLUMN parked_at;",
        )
        .unwrap();
    drop(store);
    // A process adds columns to a database once; another path stands in for
    // the new process.
    let updated = temp.path().join("updated.db");
    std::fs::rename(temp.path().join("state.db"), &updated).unwrap();

    let store = WorkspaceStore::open(updated).unwrap();
    assert!(store.chat_queue_is_held(thread_id).unwrap());
    assert_eq!(store.held_queues_due(reset + 60).unwrap().len(), 1);
}

/// Two chats of one provider with a message each; the first one's 5-hour limit
/// opens at the returned time.
fn two_waiting_chats(temp: &tempfile::TempDir) -> (WorkspaceStore, i64, i64, i64) {
    let (store, first) = store_with_chat(temp);
    let second = store
        .create_chat_thread("helix", "claude", "Second", None)
        .unwrap()
        .id;
    for thread in [first, second] {
        queue_follow_up(&store, thread);
    }
    let reset = epoch_now() + 1000;
    store
        .record_turn_stop(first, &limit_until(Some(reset)))
        .unwrap();
    (store, first, second, reset)
}

fn queue_follow_up(store: &WorkspaceStore, thread_id: i64) {
    store
        .enqueue_chat_input(
            thread_id,
            "next",
            None,
            crate::archcar::protocol::ArchcarInputKind::User,
            crate::workspace::SessionKind::CLAUDE,
        )
        .unwrap();
}

fn due(store: &WorkspaceStore, now: i64) -> Vec<i64> {
    let due = store.held_queues_due(now).unwrap();
    due.into_iter().map(|(thread, _)| thread).collect()
}

fn stop_of(store: &WorkspaceStore, thread_id: i64) -> ChatStop {
    let stops = store.list_chat_stops(false).unwrap();
    stops
        .into_iter()
        .find(|stop| stop.thread_id == thread_id)
        .unwrap()
}

/// Failure this guards: the 5-hour window opened, and its chats sent their
/// messages into the weekly limit another chat had already run into.
#[test]
fn a_used_up_weekly_limit_holds_the_chats_of_the_five_hour_limit() {
    let temp = tempfile::tempdir().unwrap();
    let (store, first, second, reset) = two_waiting_chats(&temp);
    let weekly = reset + 300_000;
    let mut limit = limit_until(Some(weekly));
    limit.window = Some("seven_day_opus".to_owned());
    store.record_turn_stop(second, &limit).unwrap();
    assert_eq!(due(&store, reset + 60), [first], "one model's own limit");

    limit.window = Some("seven_day".to_owned());
    store.record_turn_stop(second, &limit).unwrap();
    assert!(due(&store, reset + 60).is_empty());
    let stop = stop_of(&store, first);
    assert_eq!(stop.sends_at, Some(weekly + 60));
    assert!(stop
        .describe_waiting(reset + 60)
        .unwrap()
        .contains("by itself in 3d"));

    // Days later the first chat is not too late: it was the limit that lasted.
    assert_eq!(due(&store, weekly + 60), [first, second]);
    store.clear_turn_stop(second).unwrap();
    assert_eq!(due(&store, weekly + 60), [first]);
    assert!(due(&store, weekly + 60 + 12 * 3600 + 1).is_empty());
}

/// Failure this guards: the provider refused the first chat after the reset,
/// naming the same old time or none, and the others still tried one by one.
#[test]
fn a_refusal_after_the_reset_pauses_the_other_chats() {
    for named in [true, false] {
        let temp = tempfile::tempdir().unwrap();
        let (store, first, second, reset) = two_waiting_chats(&temp);
        store
            .record_turn_stop(second, &limit_until(named.then_some(reset)))
            .unwrap();
        store
            .conn
            .execute(
                "UPDATE turn_stops SET stopped_at = ?1 WHERE thread_id = ?2",
                [reset + 70, second],
            )
            .unwrap();
        assert!(due(&store, reset + 90).is_empty(), "{named}");
        // Not for ever, though: `stops` says that they go by themselves.
        let again = stop_of(&store, first).sends_at.unwrap();
        assert_eq!(again, reset + 70 + 3600);
        assert_eq!(due(&store, again), [first]);
        assert_eq!(stop_of(&store, second).sends_at, None);
    }
}

/// Failure this guards: the person stopped a chat whose messages had just been
/// released, and they still went out once its agent was ready.
#[test]
fn a_chat_the_person_stopped_is_held_even_after_its_release() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    queue_follow_up(&store, thread_id);
    store
        .record_turn_stop(thread_id, &limit_until(Some(epoch_now() + 1000)))
        .unwrap();
    store.release_held_queue(thread_id).unwrap();
    store
        .conn
        .execute("UPDATE turn_stops SET parked_at = 1", [])
        .unwrap();
    assert!(store.chat_queue_is_held(thread_id).unwrap());
    let stop = stop_of(&store, thread_id);
    assert!(stop.holds_queue && stop.parked && stop.sends_at.is_none());
    assert!(store.resume_held_queue(thread_id).unwrap());
    assert!(!store.chat_queue_is_held(thread_id).unwrap());
}

/// Failure this guards: a chat that was closed over its limit and opened again
/// later sent what had waited, unasked.
#[test]
fn a_chat_that_was_closed_waits_for_the_person() {
    let temp = tempfile::tempdir().unwrap();
    let (store, first, second, reset) = two_waiting_chats(&temp);
    store
        .record_turn_stop(second, &limit_until(Some(reset)))
        .unwrap();
    store.close_chat_thread(first).unwrap();
    store.reopen_chat_thread(first).unwrap();
    let other = stop_of(&store, second);
    assert!(!other.parked);
    // The same for a workspace that is archived and restored.
    store.archive("helix").unwrap();
    store.restore("helix").unwrap();
    assert!(store.chat_queue_is_held(second).unwrap());
    assert!(due(&store, reset + 60).is_empty());
    assert!(store.chat_queue_is_held(first).unwrap());
    assert!(due(&store, reset + 60).is_empty());
    store.resume_held_queue(first).unwrap();
    assert!(!store.chat_queue_is_held(first).unwrap());
}

/// The person presses stop in the chat.
fn press_stop(store: &WorkspaceStore, thread_id: i64) {
    session_of(store, thread_id);
    store.park_held_queue(9).unwrap();
}

fn session_of(store: &WorkspaceStore, thread_id: i64) {
    store
        .conn
        .execute(
            "INSERT OR IGNORE INTO processes (id, workspace_id, chat_thread_id, kind, command, pid, log_path, status, started_at)
             SELECT 9, workspace_id, id, 'claude', 'claude', 1, '', 'running', '0'
               FROM chat_threads WHERE id = ?1",
            [thread_id],
        )
        .unwrap();
}

fn written_input(store: &WorkspaceStore, thread_id: i64, id: &str, text: &str) {
    session_of(store, thread_id);
    store
        .conn
        .execute(
            "INSERT INTO provider_inputs (id, provider, thread_id, process_id, input_kind, delivery,
               provider_input, visible_input, state, created_at, updated_at)
             VALUES (?1, 'claude', ?2, 9, 'user', 'auto', ?4, ?1, 'terminal', ?3, ?3)",
            params![id, thread_id, timestamp(), text],
        )
        .unwrap();
}

/// Failure this guards: the released message met a limit that still held, and
/// was gone from the queue although the agent had never seen it.
#[test]
fn a_released_message_that_is_refused_goes_back_to_the_front() {
    let refused = TurnStop {
        nothing_done: true,
        ..limit_until(Some(epoch_now() + 5000))
    };
    // (released, the agent did something first, goes back)
    for (released, worked, back) in [
        (true, false, true),
        (true, true, false),
        (false, false, false),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread_id) = store_with_chat(&temp);
        queue_follow_up(&store, thread_id);
        store.record_turn_stop(thread_id, &refused).unwrap();
        if released {
            store.release_held_queue(thread_id).unwrap();
        }
        written_input(&store, thread_id, "refused", "refused in full");
        // As in the daemon: the turn starts, then the provider refuses, and
        // Claude says so twice.
        store.clear_turn_stop(thread_id).unwrap();
        let first = TurnStop {
            nothing_done: false,
            ..refused.clone()
        };
        store.record_turn_stop(thread_id, &first).unwrap();
        let second = TurnStop {
            nothing_done: !worked,
            ..refused.clone()
        };
        store.record_turn_stop(thread_id, &second).unwrap();
        let queued = store.list_queued_chat_inputs(thread_id).unwrap();
        let texts: Vec<_> = queued.iter().map(|row| row.input.as_str()).collect();
        if back {
            assert_eq!(texts, ["refused in full", "next"]);
            assert_eq!(queued[0].visible_input.as_deref(), Some("refused"));
        } else {
            assert_eq!(texts, ["next"], "{released} {worked}");
        }
        assert!(store.chat_queue_is_held(thread_id).unwrap());
    }
}

/// Failure this guards: the limit was reported and nothing after it, so
/// nobody put the refused message back and it was gone.
#[test]
fn a_message_refused_without_a_result_goes_back_after_a_moment() {
    let alone = TurnStop {
        not_begun: true,
        ..limit_until(Some(epoch_now() + 5000))
    };
    let confirmed = TurnStop {
        not_begun: false,
        nothing_done: true,
        ..alone.clone()
    };
    let refused_chat = |temp: &tempfile::TempDir| {
        let (store, thread_id) = store_with_chat(temp);
        store.record_turn_stop(thread_id, &confirmed).unwrap();
        store.release_held_queue(thread_id).unwrap();
        written_input(&store, thread_id, "refused", "refused in full");
        store.clear_turn_stop(thread_id).unwrap();
        store.record_turn_stop(thread_id, &alone).unwrap();
        assert!(queued(&store, thread_id).is_empty(), "not certain yet");
        (store, thread_id)
    };
    let later = epoch_now() + 60;

    // Meanwhile a decision in another chat can be answered: that is written
    // in one transaction, which this must join.
    let temp = tempfile::tempdir().unwrap();
    let (store, _) = refused_chat(&temp);
    let captain = store.create_archductor("Captain", None).unwrap();
    let asked = store
        .ask_archductor_decision(captain.id, "Merge now?", None, &[])
        .unwrap();
    let yes = crate::archductor_decisions::DecisionReply::Answer {
        text: "Yes".to_owned(),
    };
    store.reply_to_archductor_decision(asked.id, &yes).unwrap();
    assert_eq!(queued(&store, captain.thread_id).len(), 1);

    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = refused_chat(&temp);
    assert!(store
        .put_back_refused_messages(epoch_now())
        .unwrap()
        .is_empty());
    // "Continue" keeps its place in front.
    accept(&store, thread_id, epoch_now()).unwrap();
    let put_back = store.put_back_refused_messages(later).unwrap();
    assert_eq!(put_back, [thread_id]);
    let both = [CONTINUE_INPUT, "refused in full"];
    assert_eq!(queued(&store, thread_id), both);
    assert!(store.chat_queue_is_held(thread_id).unwrap());
    // Once only, also when the turn's end is reported after all.
    assert!(store.put_back_refused_messages(later).unwrap().is_empty());
    store.record_turn_stop(thread_id, &confirmed).unwrap();
    assert_eq!(queued(&store, thread_id), both);

    // The turn went on, or its end came as usual: nothing more to do.
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = refused_chat(&temp);
    store.clear_turn_stop(thread_id).unwrap();
    assert!(store.put_back_refused_messages(later).unwrap().is_empty());
    assert!(queued(&store, thread_id).is_empty());
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = refused_chat(&temp);
    store.record_turn_stop(thread_id, &confirmed).unwrap();
    assert!(store.put_back_refused_messages(later).unwrap().is_empty());
    assert_eq!(queued(&store, thread_id), ["refused in full"]);

    // The person does not wait that long: it goes out before what they send.
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = refused_chat(&temp);
    store.resume_held_queue(thread_id).unwrap();
    assert_eq!(queued(&store, thread_id), ["refused in full"]);
}

/// Failure this guards: recording the stop read first and asked for the write
/// lock later. Another write in between made it fail, and the refused message
/// was in neither the queue nor the agent's hands.
#[test]
fn a_write_in_between_does_not_lose_the_refused_message() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let refused = TurnStop {
        nothing_done: true,
        ..limit_until(Some(epoch_now() + 5000))
    };
    store.record_turn_stop(thread_id, &refused).unwrap();
    store.release_held_queue(thread_id).unwrap();
    written_input(&store, thread_id, "refused", "refused in full");
    store.clear_turn_stop(thread_id).unwrap();

    let other = rusqlite::Connection::open(temp.path().join("state.db")).unwrap();
    other
        .execute_batch("BEGIN IMMEDIATE; UPDATE chat_threads SET title = 'Other';")
        .unwrap();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        other.execute_batch("COMMIT").unwrap();
    });
    let recorded = store.record_turn_stop(thread_id, &refused);
    writer.join().unwrap();

    assert!(recorded.unwrap(), "the message was not put back");
    assert_eq!(queued(&store, thread_id), ["refused in full"]);
}

#[test]
fn codex_tells_a_turn_that_did_nothing_from_one_that_worked() {
    let started = json!({"method": "turn/started", "params": {"threadId": "own"}});
    let item = |kind: &str| {
        json!({"method": "item/started",
            "params": {"threadId": "own", "item": {"id": "i", "type": kind}}})
    };
    let failed = codex_failed(json!("usageLimitExceeded"));
    let own_words = [started.clone(), item("userMessage"), failed.clone()];
    assert!(codex_stop(&own_words).nothing_done);
    let worked = [started.clone(), item("commandExecution"), failed.clone()];
    assert!(!codex_stop(&worked).nothing_done);
    let next_turn = [started.clone(), item("commandExecution"), started, failed];
    assert!(codex_stop(&next_turn).nothing_done);
}

#[test]
fn a_turn_that_was_cut_off_can_be_resumed_once() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    written_input(&store, thread_id, "last", "do it");
    let cut_off = |unread| store.record_interrupted_turn(9, unread).unwrap();
    let last_is = |state: &str| {
        let update = "UPDATE provider_inputs SET state = ?1";
        store.conn.execute(update, [state]).unwrap();
    };
    assert_eq!(cut_off(true), None, "the turn had ended");
    last_is("written");
    assert_eq!(cut_off(false), None, "goes back to the queue");
    last_is("acknowledged");
    assert_eq!(cut_off(false), Some(thread_id));
    assert_eq!(cut_off(false), None, "known already");

    let stop = stop_of(&store, thread_id);
    assert_eq!(stop.cause, TurnStopCause::Interrupted);
    assert!(stop.can_continue && !stop.holds_queue && stop.sends_at.is_none());
    assert!(accept(&store, thread_id, epoch_now()).unwrap(), "at once");
    assert_eq!(queued(&store, thread_id), [CONTINUE_INPUT]);
    let stop = stop_of(&store, thread_id);
    assert!(stop.continuing && !stop.can_continue);
    assert!(
        accept(&store, thread_id, epoch_now()).is_ok(),
        "pressed twice"
    );
    assert_eq!(queued(&store, thread_id).len(), 1);
    // The person takes it back, or its agent does not start.
    cancel(&store, thread_id).unwrap();
    assert!(cancel(&store, thread_id).is_err(), "nothing to take back");
    assert!(!store.withdraw_continue(thread_id).unwrap());
    assert!(stop_of(&store, thread_id).can_continue);
    accept(&store, thread_id, epoch_now()).unwrap();
    assert!(store.withdraw_continue(thread_id).unwrap());
    assert!(queued(&store, thread_id).is_empty());
    assert!(stop_of(&store, thread_id).can_continue, "asked again");
    accept(&store, thread_id, epoch_now()).unwrap();
    // The turn that starts ends it.
    store.clear_turn_stop(thread_id).unwrap();
    assert!(store.list_chat_stops(false).unwrap().is_empty());

    // A usage limit the chat waits for says more.
    let limit = limit_until(Some(epoch_now() + 1000));
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert_eq!(cut_off(false), None);
    assert_eq!(stop_of(&store, thread_id).cause, TurnStopCause::UsageLimit);
}

/// Failure this guards: resuming all chats also started the one that had
/// brought the daemon down, each time anew.
#[test]
fn a_chat_cut_off_soon_after_it_was_resumed_is_marked() {
    // Whether its turn had begun when it was cut off again.
    for begun in [true, false] {
        for (minutes, again) in [(9, true), (11, false)] {
            let temp = tempfile::tempdir().unwrap();
            let (store, thread_id) = store_with_chat(&temp);
            written_input(&store, thread_id, "last", "do it");
            let update = "UPDATE provider_inputs SET state = 'acknowledged'";
            store.conn.execute(update, []).unwrap();
            let cut_off = || store.record_interrupted_turn(9, true).unwrap();
            assert_eq!(cut_off(), Some(thread_id));
            assert!(!stop_of(&store, thread_id).cut_off_again);

            accept(&store, thread_id, epoch_now()).unwrap();
            assert!(!stop_of(&store, thread_id).cut_off_again, "goes on");
            if begun {
                store.clear_turn_stop(thread_id).unwrap();
            } else {
                store.drop_acceptance(thread_id).unwrap();
            }
            let earlier = "UPDATE turn_stops SET resumed_at = resumed_at - ?1 * 60,
                           stopped_at = stopped_at - 3600";
            store.conn.execute(earlier, [minutes]).unwrap();
            assert_eq!(cut_off(), Some(thread_id), "news, begun: {begun}");
            assert_eq!(cut_off(), None, "once");
            let stop = stop_of(&store, thread_id);
            assert_eq!(stop.cut_off_again, again, "{minutes} min, begun: {begun}");
            assert!(stop.can_continue, "by itself it still can");
        }
    }
}

/// An older client must be able to read what a newer daemon reports.
#[test]
fn a_cause_from_a_newer_version_reads_as_unclear() {
    let read = |word: &str| serde_json::from_value::<TurnStopCause>(json!(word)).unwrap();
    assert_eq!(read("interrupted"), TurnStopCause::Interrupted);
    assert_eq!(read("something_new"), TurnStopCause::Unclear);
}

fn accept(store: &WorkspaceStore, thread_id: i64, now: i64) -> Result<bool> {
    store.accept_continue(thread_id, stop_of(store, thread_id).id, now)
}

fn cancel(store: &WorkspaceStore, thread_id: i64) -> Result<()> {
    store.cancel_continue(thread_id, stop_of(store, thread_id).id)
}

fn queued(store: &WorkspaceStore, thread_id: i64) -> Vec<String> {
    let rows = store.list_queued_chat_inputs(thread_id).unwrap();
    rows.into_iter().map(|row| row.input).collect()
}

#[test]
fn the_offer_to_continue_is_made_for_every_recognised_limit() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let now = epoch_now();
    let stop = || stop_of(&store, thread_id);

    // Never for a stop that was not recognised, or for other reasons.
    for error in ["rate_limit", "billing_error", "authentication_failed"] {
        store
            .record_turn_stop(thread_id, &claude_failed_result(&json!({"error": error})))
            .unwrap();
        assert!(!stop().can_continue, "{error}");
        assert!(accept(&store, thread_id, now).is_err(), "{error}");
        store.clear_turn_stop(thread_id).unwrap();
    }

    store
        .record_turn_stop(thread_id, &limit_until(Some(now + 1000)))
        .unwrap();
    assert!(stop().can_continue);
    assert!(!accept(&store, thread_id, now).unwrap());
    assert!(!accept(&store, thread_id, now).unwrap());
    let accepted = stop();
    assert!(accepted.continuing && !accepted.can_continue);
    assert_eq!(accepted.waiting_messages, 1, "accepting twice is once");
    assert_eq!(
        accepted.describe_waiting(now).as_deref(),
        Some("continues by itself after the reset")
    );

    cancel(&store, thread_id).unwrap();
    assert!(stop().can_continue);
    assert_eq!(stop().waiting_messages, 0);
    assert!(cancel(&store, thread_id).is_err());
}

/// Failure this guards: the person accepted, then stopped the chat, and the
/// request to continue stayed in the queue for the next message to set off.
#[test]
fn stopping_or_closing_the_chat_ends_an_accepted_offer() {
    for close in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let (store, thread_id) = store_with_chat(&temp);
        let reset = epoch_now() + 1000;
        store
            .record_turn_stop(thread_id, &limit_until(Some(reset)))
            .unwrap();
        queue_follow_up(&store, thread_id);
        accept(&store, thread_id, epoch_now()).unwrap();
        if close {
            store.close_chat_thread(thread_id).unwrap();
            store.reopen_chat_thread(thread_id).unwrap();
        } else {
            press_stop(&store, thread_id);
        }
        assert_eq!(queued(&store, thread_id), ["next"], "closed: {close}");
        let stop = stop_of(&store, thread_id);
        assert!(stop.parked && stop.can_continue && !stop.continuing);
        assert!(due(&store, reset + 60).is_empty());
    }
}

/// Failure this guards: accepting ended the person's stop for good, so taking
/// it back left the other messages to go out by themselves.
#[test]
fn taking_an_acceptance_back_leaves_a_stopped_chat_stopped() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let reset = epoch_now() + 1000;
    store
        .record_turn_stop(thread_id, &limit_until(Some(reset)))
        .unwrap();
    queue_follow_up(&store, thread_id);
    press_stop(&store, thread_id);
    assert!(!accept(&store, thread_id, epoch_now()).unwrap());
    let accepted = stop_of(&store, thread_id);
    assert!(accepted.continuing && !accepted.can_continue);
    assert_eq!(accepted.sends_at, Some(reset + 60));
    assert_eq!(due(&store, reset + 60), [thread_id]);

    cancel(&store, thread_id).unwrap();
    assert!(stop_of(&store, thread_id).parked);
    // The offer says when, although nothing goes out by itself.
    let offer = stop_of(&store, thread_id);
    assert_eq!(
        (offer.sends_at, offer.continues_at),
        (None, Some(reset + 60))
    );
    assert!(due(&store, reset + 60).is_empty());

    // Accepted again, it really goes: nothing holds the chat after that.
    accept(&store, thread_id, epoch_now()).unwrap();
    assert!(store.release_held_queue(thread_id).unwrap());
    assert!(!store.chat_queue_is_held(thread_id).unwrap());
}

/// More than twelve hours late, only the person can say go, and it goes now.
#[test]
fn accepting_long_after_the_reset_continues_at_once() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let reset = epoch_now() + 1000;
    store
        .record_turn_stop(thread_id, &limit_until(Some(reset)))
        .unwrap();
    press_stop(&store, thread_id);
    assert!(accept(&store, thread_id, reset + 13 * 3600).unwrap());
    assert!(!store.chat_queue_is_held(thread_id).unwrap());
    assert!(cancel(&store, thread_id).is_err(), "it is on its way");
}

/// Failure this guards: a request to continue that was left over from one
/// limit counted as the person's answer to the next.
#[test]
fn an_acceptance_counts_for_one_limit_only() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let now = epoch_now();
    let limit = limit_until(Some(now + 1000));
    // Whether a turn had started before the provider refused again.
    for turn_started in [true, false] {
        store.record_turn_stop(thread_id, &limit).unwrap();
        let old = stop_of(&store, thread_id).id;
        accept(&store, thread_id, now).unwrap();
        store.release_held_queue(thread_id).unwrap();
        if turn_started {
            store.clear_turn_stop(thread_id).unwrap();
        }
        store.record_turn_stop(thread_id, &limit).unwrap();

        let stop = stop_of(&store, thread_id);
        assert!(stop.can_continue && !stop.continuing, "{turn_started}");
        assert!(queued(&store, thread_id).is_empty());
        // An answer to the offer that was on the screen before.
        assert_ne!(stop.id, old);
        assert!(store.accept_continue(thread_id, old, now).is_err());
        accept(&store, thread_id, now).unwrap();
        assert!(store.cancel_continue(thread_id, old).is_err());
        cancel(&store, thread_id).unwrap();
        store.clear_turn_stop(thread_id).unwrap();
    }
}

/// A refused request to continue is not put back: the offer is made again.
#[test]
fn a_refused_request_to_continue_is_offered_again() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let limit = TurnStop {
        nothing_done: true,
        ..limit_until(Some(epoch_now() + 1000))
    };
    store.record_turn_stop(thread_id, &limit).unwrap();
    accept(&store, thread_id, epoch_now()).unwrap();
    store.release_held_queue(thread_id).unwrap();
    store.claim_next_queued_chat_input(thread_id).unwrap();
    written_input(&store, thread_id, "continue", CONTINUE_INPUT);
    store.clear_turn_stop(thread_id).unwrap();
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(queued(&store, thread_id).is_empty());
    assert!(stop_of(&store, thread_id).can_continue);
}

#[test]
fn a_chat_in_an_archived_workspace_cannot_be_continued() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    store
        .record_turn_stop(thread_id, &limit_until(Some(epoch_now() + 1000)))
        .unwrap();
    store.archive("helix").unwrap();
    assert!(!stop_of(&store, thread_id).can_continue);
    assert!(accept(&store, thread_id, epoch_now()).is_err());
    assert!(queued(&store, thread_id).is_empty());
}

/// The first turn after the limit ends the acceptance, so an Archductor's
/// watch update must not be that turn.
#[test]
fn a_watch_update_waits_behind_the_request_to_continue() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    store
        .record_turn_stop(thread_id, &limit_until(Some(epoch_now() + 1000)))
        .unwrap();
    accept(&store, thread_id, epoch_now()).unwrap();
    let update = format!("{} finished", crate::archductors::WATCH_PREFIX);
    store
        .enqueue_watch_message(thread_id, &update, crate::workspace::SessionKind::CLAUDE)
        .unwrap();
    assert_eq!(
        queued(&store, thread_id),
        [CONTINUE_INPUT.to_owned(), update]
    );
}

fn waits_to_continue(store: &WorkspaceStore, thread_id: i64) -> bool {
    queued(store, thread_id)
        .iter()
        .any(|input| input == CONTINUE_INPUT)
}

#[test]
fn always_continue_is_off_until_turned_on() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    let limit = limit_until(Some(epoch_now() + 5000));
    assert!(!store.always_continue());
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(!waits_to_continue(&store, thread_id));
    assert!(stop_of(&store, thread_id).can_continue);

    // A chat that is stopped already keeps asking.
    store.set_always_continue(true).unwrap();
    assert!(store.always_continue());
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(!waits_to_continue(&store, thread_id));

    store.set_always_continue(false).unwrap();
    assert!(!store.always_continue());
    // A file nobody can read does not start agents.
    std::fs::write(temp.path().join("always-continue.json"), "on").unwrap();
    assert!(!store.always_continue());
}

#[test]
fn with_always_continue_every_limit_is_answered_and_can_be_taken_back() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    queue_follow_up(&store, thread_id);
    store.set_always_continue(true).unwrap();
    let reset = epoch_now() + 5000;
    // The provider tells the reset time only the second time it refuses.
    store
        .record_turn_stop(thread_id, &limit_until(None))
        .unwrap();
    assert!(!waits_to_continue(&store, thread_id));
    let limit = limit_until(Some(reset));
    assert!(store.record_turn_stop(thread_id, &limit).unwrap());
    assert_eq!(queued(&store, thread_id), [CONTINUE_INPUT, "next"]);
    let stop = stop_of(&store, thread_id);
    assert!(stop.continuing && !stop.can_continue);
    assert_eq!(due(&store, reset + 60), [thread_id]);

    // Told again, it is neither answered twice nor against the person.
    assert!(!store.record_turn_stop(thread_id, &limit).unwrap());
    assert_eq!(queued(&store, thread_id), [CONTINUE_INPUT, "next"]);
    cancel(&store, thread_id).unwrap();
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert_eq!(queued(&store, thread_id), ["next"]);

    // The next limit is a new one, whether or not the chat went on between.
    store.release_held_queue(thread_id).unwrap();
    let later = limit_until(Some(reset + 9000));
    store.record_turn_stop(thread_id, &later).unwrap();
    assert_eq!(queued(&store, thread_id), [CONTINUE_INPUT, "next"]);
    store.clear_turn_stop(thread_id).unwrap();
    store.record_turn_stop(thread_id, &later).unwrap();
    assert_eq!(queued(&store, thread_id), [CONTINUE_INPUT, "next"]);
}

/// Failure this guards: with nothing to wait for, "Continue" would go out at
/// once, be refused and go out again.
#[test]
fn always_continue_asks_when_the_reset_time_is_not_usable() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    store.set_always_continue(true).unwrap();
    let unclear = TurnStop {
        cause: TurnStopCause::Unclear,
        ..limit_until(Some(epoch_now() + 5000))
    };
    for stop in [
        limit_until(None),
        limit_until(Some(epoch_now() - 10)),
        unclear,
    ] {
        store.record_turn_stop(thread_id, &stop).unwrap();
        assert!(!waits_to_continue(&store, thread_id), "{stop:?}");
        store.clear_turn_stop(thread_id).unwrap();
    }
}

#[test]
fn always_continue_leaves_a_chat_alone_that_the_person_stopped_or_put_away() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    store.set_always_continue(true).unwrap();
    let limit = limit_until(Some(epoch_now() + 5000));
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(waits_to_continue(&store, thread_id));
    press_stop(&store, thread_id);
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(!waits_to_continue(&store, thread_id));
    assert!(stop_of(&store, thread_id).parked);

    store.clear_turn_stop(thread_id).unwrap();
    store
        .conn
        .execute("UPDATE workspaces SET status = 'archived'", [])
        .unwrap();
    store.record_turn_stop(thread_id, &limit).unwrap();
    assert!(!waits_to_continue(&store, thread_id));
}

/// More than twelve hours after the reset it only offers.
#[test]
fn always_continue_does_not_start_an_agent_long_after_the_reset() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread_id) = store_with_chat(&temp);
    store.set_always_continue(true).unwrap();
    let now = epoch_now();
    store
        .record_turn_stop(thread_id, &limit_until(Some(now + 5000)))
        .unwrap();
    assert_eq!(due(&store, now + 5060), [thread_id]);
    assert!(due(&store, now + 5000 + LATEST_RELEASE_SECONDS + 1).is_empty());
    store
        .conn
        .execute(
            "UPDATE turn_stops SET resets_at = ?1, stopped_at = ?1 - 5000",
            [now - LATEST_RELEASE_SECONDS - 1],
        )
        .unwrap();
    let stop = stop_of(&store, thread_id);
    assert!(stop.can_continue && stop.sends_at.is_none());
}
