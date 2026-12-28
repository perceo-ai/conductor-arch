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
    stop.resets_at = None;
    assert!(stop
        .describe(RESET)
        .ends_with("the reset time is not known"));
}
