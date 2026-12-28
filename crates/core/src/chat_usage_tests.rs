use super::*;
use crate::usage_records::{TokenCounts, UsageFigure, UsageReport};
use serde_json::json;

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

fn used(tokens: i64) -> ContextFill {
    ContextFill {
        used: Some(tokens),
        ..ContextFill::default()
    }
}

fn window(tokens: i64, model: Option<&str>) -> ContextFill {
    ContextFill {
        used: None,
        window: Some(tokens),
        model: model.map(str::to_owned),
    }
}

#[test]
fn claude_states_the_fill_in_its_own_messages_only() {
    let message = |parent: Value, input: i64| {
        json!({"type": "assistant", "parent_tool_use_id": parent, "message": {"usage": {
            "input_tokens": input, "cache_read_input_tokens": input * 10,
            "cache_creation_input_tokens": 0, "output_tokens": input}}})
    };
    assert_eq!(claude_context(&message(Value::Null, 10)), Some(used(120)));
    assert_eq!(claude_context(&message(json!("toolu_1"), 10)), None);
    assert_eq!(claude_context(&message(Value::Null, 0)), None);
    assert_eq!(claude_context(&json!({"type": "assistant"})), None);
    // A turn's `result` adds up every request of the turn: not a fill.
    let result = json!({"type": "result", "usage": {"input_tokens": 500}});
    assert_eq!(claude_context(&result), None);
}

#[test]
fn the_window_is_the_one_of_the_chats_model() {
    let result = json!({"type": "result", "modelUsage": {
        "claude-big[1m]": {"contextWindow": 1_000_000},
        "claude-small": {"contextWindow": 200_000},
    }});
    for name in ["claude-big[1m]", "claude-big"] {
        assert_eq!(
            claude_window(&result, Some(name)),
            Some(window(1_000_000, Some(name)))
        );
    }
    assert_eq!(
        claude_window(&result, Some("claude-small")),
        Some(window(200_000, Some("claude-small")))
    );
    // Two models and no way to tell which: better none than the wrong one.
    assert_eq!(claude_window(&result, Some("opus")), None);
    assert_eq!(claude_window(&result, None), None);
    let one = json!({"modelUsage": {"claude-small": {"contextWindow": 200_000}}});
    assert_eq!(
        claude_window(&one, Some("small")),
        Some(window(200_000, Some("small")))
    );
    assert_eq!(claude_window(&json!({"modelUsage": {}}), None), None);
}

#[test]
fn codex_states_both_for_the_chats_own_thread() {
    let update = |thread: &str| {
        json!({"method": "thread/tokenUsage/updated", "params": {"threadId": thread,
            "tokenUsage": {"total": {"totalTokens": 9_000}, "last": {"totalTokens": 300},
                "modelContextWindow": 1_000}}})
    };
    assert_eq!(
        codex_context(&update("main"), Some("main"), Some("gpt")),
        Some(ContextFill {
            used: Some(300),
            window: Some(1_000),
            model: Some("gpt".to_owned()),
        })
    );
    assert_eq!(codex_context(&update("child"), Some("main"), None), None);
    assert_eq!(
        codex_context(&json!({"method": "error"}), Some("main"), Some("gpt")),
        None
    );
}

#[test]
fn parts_not_known_are_missing_and_an_unknown_chat_is_an_error() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let usage = store.chat_usage(thread).unwrap();
    assert_eq!(
        serde_json::to_value(&usage).unwrap(),
        json!({
            "thread_id": thread, "cost_complete": false,
            "tokens_complete": true, "cache_write_complete": true,
        })
    );
    assert!(store.chat_usage(thread + 1).is_err());
    assert!(!store.record_context_fill(thread + 1, used(1)).unwrap());

    // The window alone says nothing about how full it is.
    assert!(store
        .record_context_fill(thread, window(1_000, None))
        .unwrap());
    assert_eq!(store.chat_usage(thread).unwrap().context, None);
}

#[test]
fn the_fill_goes_up_and_down_and_keeps_its_window() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let read = || {
        let context = store.chat_usage(thread).unwrap().context.unwrap();
        (context.used_tokens, context.window_tokens, context.percent)
    };
    assert!(store.record_context_fill(thread, used(500)).unwrap());
    assert_eq!(read(), (500, None, None));
    assert!(store
        .record_context_fill(thread, window(1_000, None))
        .unwrap());
    assert_eq!(read(), (500, Some(1_000), Some(50)));
    assert!(!store.record_context_fill(thread, used(500)).unwrap());
    assert!(store.record_context_fill(thread, used(90)).unwrap());
    assert_eq!(read(), (90, Some(1_000), Some(9)));
    // More than the window is full, not over full.
    assert!(store.record_context_fill(thread, used(4_000)).unwrap());
    assert_eq!(read(), (4_000, Some(1_000), Some(100)));
}

#[test]
fn another_model_forgets_the_window_at_once() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let record = |fill: ContextFill| {
        store.record_context_fill(thread, fill).unwrap();
        let context = store.chat_usage(thread).unwrap().context;
        context.map(|context| (context.used_tokens, context.percent))
    };
    assert_eq!(record(claude_model("small")), None);
    record(used(150_000));
    let small = window(200_000, Some("small"));
    assert_eq!(record(small), Some((150_000, Some(75))));
    // The next turn, or the next session, on the same model.
    assert_eq!(record(claude_model("small")), Some((150_000, Some(75))));
    // Another model: unknown until it says, not 100 % of the old window.
    assert_eq!(record(claude_model("big")), Some((150_000, None)));
    assert_eq!(record(used(260_000)), Some((260_000, None)));
    let big = window(1_000_000, Some("big"));
    assert_eq!(record(big), Some((260_000, Some(26))));
    // Codex names its window along with the fill.
    let codex = ContextFill {
        used: Some(40),
        window: Some(400),
        model: Some("gpt".to_owned()),
    };
    assert_eq!(record(codex), Some((40, Some(10))));
}

#[test]
fn a_cost_that_misses_a_part_says_so() {
    let temp = tempfile::tempdir().unwrap();
    let (store, thread) = store_with_chat(&temp);
    let record = |conversation: &str, cost_usd: Option<f64>, cache_write: Option<i64>| {
        let figure = UsageFigure {
            counter: String::new(),
            model: None,
            tokens: TokenCounts {
                input: 10,
                cache_read: 100,
                cache_write,
                output: 5,
                thinking: None,
            },
            cost_usd,
        };
        let report = UsageReport {
            conversation: conversation.to_owned(),
            totals: vec![figure.clone()],
            when_unknown: vec![figure],
            at_least: None,
        };
        store.record_usage(thread, &report).unwrap();
        store.chat_usage(thread).unwrap()
    };
    let priced = record("one", Some(0.5), None);
    assert_eq!(priced.estimated_cost_micros, Some(500_000));
    assert!(priced.cost_complete);
    // Not reported is not zero.
    assert_eq!(priced.tokens.unwrap().cache_write, None);
    let mixed = record("two", None, Some(1));
    assert_eq!(mixed.estimated_cost_micros, Some(500_000));
    assert!(!mixed.cost_complete);
    assert_eq!(
        mixed.tokens,
        Some(UsageTokens {
            input: 20,
            cache_read: 200,
            cache_write: Some(1),
            output: 10,
            thinking: None,
        })
    );
}
