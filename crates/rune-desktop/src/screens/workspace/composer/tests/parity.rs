//! The parity sweep (WP-30A): composer behavior in PARITY.md §1.4 that the
//! package's own tests did not drive. Each test names the row it proves in
//! `docs/rune/WP-30-CHECKLIST.md`.

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarEvent, ArchcarInputDelivery, ArchcarRequest, ArchcarResponse,
};
use archductor_core::session_state::AgentSessionState;
use archductor_core::skills::Skill;
use archductor_core::workspace_start::WorkspacePreparing;
use rune::{Key, Mods, Tx};

use super::desk::{Desk, SESSION, THREAD};
use super::{control, draft, input, placeholder, sent, type_text};
use crate::commands::{self, CommandId};
use crate::domain::chat::Effort;
use crate::domain::{ChatId, WorkspaceId};
use crate::screens::workspace::chat::keys as chat_keys;
use crate::screens::workspace::composer::{keys, model};
use crate::state::{AppState, Route};
use crate::strings::composer as copy;
use crate::testing::chat::FakeChat;
use crate::testing::{Harness, fixtures};

/// The id the fake daemon gives a chat made here.
const MADE: i64 = 41;

fn requests(harness: &Harness, wanted: impl Fn(&ArchcarRequest) -> bool) -> Vec<ArchcarRequest> {
    let all = harness.daemon.requests();
    all.into_iter().filter(|request| wanted(request)).collect()
}

/// Open the agent and model list and press the first row `wanted` picks.
/// Returns the model of that row.
fn pick_model(harness: &mut Harness, wanted: impl Fn(&model::ModelOption) -> bool) -> Option<String> {
    let state = harness.state();
    let target = model::target(state, THREAD).expect("the chat");
    let options = model::model_options(state, &target);
    let index = options.iter().position(wanted).expect("a row to pick");
    let select = control(keys::MODEL);
    harness.click(&format!("{select}-trigger"));
    harness.click(&format!("{select}-option-{index}"));
    options[index].model.clone()
}

fn thread(provider: &str) -> ArchcarChatThread {
    ArchcarChatThread {
        id: THREAD,
        provider: provider.to_owned(),
        title: "Retry queue".to_owned(),
        status: "open".to_owned(),
        model: None,
        effort_mode: None,
        fast_mode: false,
        updated_at: "1766400000".to_owned(),
        archived_at: None,
    }
}

/// Controls: "Agent and model select". A model of the chat's own agent
/// changes the live session.
#[test]
fn a_model_of_the_chats_own_agent_is_told_to_the_session() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::WaitingForInput));
    let mut harness = desk.open();
    let current = model::target(harness.state(), THREAD).expect("the chat").model;
    let picked = pick_model(&mut harness, |option| {
        option.agent.as_str() == "claude" && option.model.is_some() && option.model != current
    });
    let told = requests(&harness, |request| matches!(request, ArchcarRequest::SetSessionModel { .. }));
    let [ArchcarRequest::SetSessionModel { session_id, model }] = told.as_slice() else {
        panic!("one change of model, not {told:?}");
    };
    assert_eq!((*session_id, model), (SESSION, &picked));
    let made = requests(&harness, |request| matches!(request, ArchcarRequest::CreateChatThread { .. }));
    assert!(made.is_empty(), "the chat keeps its agent: {made:?}");
    assert_eq!(model::target(harness.state(), THREAD).expect("the chat").model, picked);
}

/// Controls: the one agent and model list is grouped, as it is in Settings
/// and the new-workspace dialog: each agent's models sit under that agent's
/// name, and the model an agent starts on by itself is marked.
#[test]
fn the_agent_and_model_list_groups_every_model_under_its_agent() {
    let desk = Desk::default();
    let mut harness = desk.open();
    let headings: Vec<String> = {
        let state = harness.state();
        let target = model::target(state, THREAD).expect("the chat");
        let mut names: Vec<String> = model::model_options(state, &target)
            .iter()
            .map(|option| option.agent_name.clone())
            .collect();
        names.sort();
        names.dedup();
        names
    };
    assert!(headings.len() > 1, "more than one agent to group under: {headings:?}");
    harness.click(&format!("{}-trigger", control(keys::MODEL)));
    for name in &headings {
        assert!(
            harness.has_text(name),
            "no heading {name} in the open list: {:?}",
            harness.texts()
        );
    }
    harness.snapshot("composer-agent-and-model-dark");
    let default = crate::domain::models::default_model("claude").expect("claude has a default");
    assert!(
        harness.has_text(&crate::strings::composer::default_model(&default.label)),
        "the agent's own default is not marked: {:?}",
        harness.texts()
    );
}

/// Controls: picking a model of another agent opens a chat of that agent
/// and leaves this one alone.
#[test]
fn a_model_of_another_agent_opens_a_chat_of_its_own() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::WaitingForInput));
    let mut harness = desk.open();
    // The daemon makes the chat and lists it from then on.
    let made = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    harness.daemon.respond(move |request| match request {
        ArchcarRequest::CreateChatThread { provider, .. } => {
            made.store(true, std::sync::atomic::Ordering::SeqCst);
            Some(ArchcarResponse::ChatThreadCreated {
                thread: ArchcarChatThread { id: MADE, ..thread(provider) },
            })
        }
        ArchcarRequest::ListChatThreads { workspace }
            if workspace == fixtures::FIRST_WORKSPACE && made.load(std::sync::atomic::Ordering::SeqCst) =>
        {
            Some(ArchcarResponse::ChatThreads {
                workspace: workspace.clone(),
                threads: vec![thread("claude"), ArchcarChatThread { id: MADE, ..thread("codex") }],
            })
        }
        _ => None,
    });
    let picked = pick_model(&mut harness, |option| option.agent.as_str() == "codex");
    let made = requests(&harness, |request| matches!(request, ArchcarRequest::CreateChatThread { .. }));
    let [ArchcarRequest::CreateChatThread { workspace, provider, .. }] = made.as_slice() else {
        panic!("one new chat, not {made:?}");
    };
    assert_eq!((workspace.as_str(), provider.as_str()), (fixtures::FIRST_WORKSPACE, "codex"));
    let told = requests(&harness, |request| matches!(request, ArchcarRequest::SetSessionModel { .. }));
    assert!(told.is_empty(), "this chat's session is not touched: {told:?}");
    let state = harness.state();
    let remembered = &state.prefs.view(&state.daemon.identity()).last_chats;
    assert_eq!(remembered.get(&WorkspaceId(1)), Some(&ChatId(MADE)), "the new chat is the one on show");
    let owed = state.screens.workspace.composer.chat(MADE).map(|chat| chat.owed.model.clone());
    assert_eq!(owed, Some(picked), "the picked model waits for the new chat's session");
}

/// Controls: "effort".
#[test]
fn effort_is_told_to_the_session() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::WaitingForInput));
    let mut harness = desk.open();
    let current = model::target(harness.state(), THREAD).expect("the chat").effort;
    let other = Effort::ALL.into_iter().find(|effort| *effort != current).expect("another effort");
    let select = control(keys::EFFORT);
    harness.click(&format!("{select}-trigger"));
    harness.click(&format!("{select}-option-{}", other.wire()));
    let told = requests(&harness, |request| matches!(request, ArchcarRequest::SetSessionEffort { .. }));
    let [ArchcarRequest::SetSessionEffort { session_id, effort }] = told.as_slice() else {
        panic!("one change of effort, not {told:?}");
    };
    assert_eq!((*session_id, effort.as_deref()), (SESSION, Some(other.wire())));
    assert_eq!(model::target(harness.state(), THREAD).expect("the chat").effort, other);
}

/// Controls: "ask (Claude only)".
#[test]
fn ask_first_is_offered_only_to_an_agent_that_can_ask() {
    let desk = Desk::default();
    let harness = desk.open();
    assert!(harness.has(&control(keys::ASK)), "{:?}", harness.keys());

    let daemon = desk.daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::ListChatThreads { workspace } if workspace == fixtures::FIRST_WORKSPACE => {
            Some(ArchcarResponse::ChatThreads {
                workspace: workspace.clone(),
                threads: vec![thread("codex")],
            })
        }
        _ => None,
    });
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let route = crate::state::Route::Workspace { name };
    let harness = Harness::builder().daemon(daemon).route(route).start();
    assert!(harness.has(&control(keys::PLAN)), "{:?}", harness.keys());
    assert!(!harness.has(&control(keys::ASK)), "Codex cannot be told to ask first");
}

/// Controls: a chat on a model newer than this build shows that model by
/// a name made from its id, never the raw id.
#[test]
fn a_model_this_build_has_no_name_for_is_shown_by_a_readable_name() {
    let daemon = Desk::default().daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::ListChatThreads { workspace } if workspace == fixtures::FIRST_WORKSPACE => {
            Some(ArchcarResponse::ChatThreads {
                workspace: workspace.clone(),
                threads: vec![ArchcarChatThread {
                    model: Some("claude-fable-5-2".to_owned()),
                    ..thread("claude")
                }],
            })
        }
        _ => None,
    });
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let route = crate::state::Route::Workspace { name };
    let mut harness = Harness::builder().daemon(daemon).route(route).start();
    let texts = harness.texts();
    assert!(
        texts.iter().any(|text| text.contains("Claude Fable 5.2")),
        "the model's name: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("claude-fable-5-2")),
        "no raw id: {texts:?}"
    );
    assert!(harness.snapshot("composer-unlisted-model-dark").exists());
}

/// Sending: the queued list's "send now".
#[test]
fn send_now_puts_a_queued_message_into_the_running_turn() {
    let desk = Desk::default();
    desk.queue(&["First: fix the timer", "Second: add a test"]);
    let waiting = desk.open();
    let tree = waiting.tree();
    let button = tree.find(&keys::queued_action(1, keys::SEND_NOW)).expect("send now");
    assert_eq!(button.name.as_deref(), Some("Send now, queued message 1"));
    assert!(button.has_state("disabled"), "no agent is running to take it: {:?}", button.states);

    desk.set_session(Some(AgentSessionState::Running));
    let mut harness = desk.open();
    harness.click(&keys::queued_action(1, keys::SEND_NOW));
    let requests = requests(&harness, |request| {
        matches!(request, ArchcarRequest::SendInput { .. } | ArchcarRequest::RemoveQueuedChatInput { .. })
    });
    let [ArchcarRequest::SendInput { session_id, input, delivery, .. }, ArchcarRequest::RemoveQueuedChatInput { queue_id }] =
        requests.as_slice()
    else {
        panic!("sent, then taken off the queue; not {requests:?}");
    };
    assert_eq!((*session_id, input.as_str(), *queue_id), (SESSION, "First: fix the timer", 1));
    assert_eq!(*delivery, ArchcarInputDelivery::Immediate);
    assert_eq!(desk.queued(), ["Second: add a test"]);
    assert!(!harness.has(&keys::queued(1)), "{:?}", harness.keys());
}

/// Composer input: Shift+Return is a new line, never a send.
#[test]
fn shift_return_starts_a_new_line_and_does_not_send() {
    let mut harness = Desk::default().open();
    type_text(&mut harness, "First line");
    harness.press(Key::Enter, Mods { shift: true, ..Mods::NONE });
    harness.press(Key::Text("second line".to_owned()), Mods::NONE);
    assert!(sent(&harness).is_empty(), "{:?}", sent(&harness));
    assert_eq!(draft(&harness), "First line\nsecond line");
}

/// Mentions: "`/` skill menu filtered by provider".
#[test]
fn the_command_menu_offers_only_the_chats_agents_own_commands() {
    let skill = |name: &str, agent: &str| Skill {
        name: name.to_owned(),
        description: format!("The {name} command"),
        providers: vec![agent.to_owned()],
        plugin: false,
    };
    let daemon = Desk::default().daemon();
    daemon.respond(move |request| match request {
        ArchcarRequest::ListSkills => Some(ArchcarResponse::Skills {
            skills: vec![skill("review", "claude"), skill("refactor", "codex")],
        }),
        _ => None,
    });
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let route = crate::state::Route::Workspace { name };
    let mut harness = Harness::builder().daemon(daemon).route(route).start();
    type_text(&mut harness, "/re");
    let tree = harness.tree();
    let menu = tree.find(&keys::menu(THREAD)).expect("the menu");
    assert_eq!(menu.name.as_deref(), Some(copy::COMMANDS_MENU));
    let first = tree.find(&keys::menu_row(THREAD, 0)).expect("a row");
    let name = first.name.as_deref().unwrap_or_default();
    assert!(name.contains("review"), "{name}");
    assert!(!harness.has(&keys::menu_row(THREAD, 1)), "Codex's command is not offered: {:?}", menu.names());
}

fn being_prepared(step: WorkspacePreparing) -> Harness {
    let desk = Desk::default();
    desk.queue(&["Fix the sidebar width"]);
    let daemon = desk.daemon();
    let mut inventory = fixtures::inventory();
    inventory.workspaces[0].preparing = Some(step);
    daemon.set_inventory(inventory);
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    Harness::builder().daemon(daemon).route(Route::Workspace { name }).start()
}

/// A new workspace opens at once; its message says what it waits for.
#[test]
fn the_first_message_says_what_it_waits_for() {
    let notice = control(keys::PREPARING);
    let mut harness = being_prepared(WorkspacePreparing::Creating);
    assert!(harness.has(&notice));
    assert!(harness.has_text(copy::CREATING));
    harness.snapshot("workspace-being-created-dark");
    harness.assert_accessible();

    let harness = being_prepared(WorkspacePreparing::SettingUp);
    assert!(harness.has_text(copy::SETTING_UP));

    let mut harness = being_prepared(WorkspacePreparing::Failed {
        reason: Some("The branch does not exist.".to_owned()),
        has_files: false,
    });
    let tree = harness.tree();
    assert_eq!(tree.find(&notice).expect("the notice").role, "alert");
    assert!(harness.has_text(&copy::not_created(Some("The branch does not exist."), false)));
    harness.snapshot("workspace-not-created-dark");

    let harness = being_prepared(WorkspacePreparing::Failed { reason: None, has_files: true });
    assert!(harness.has_text(copy::NOT_FINISHED));
    assert!(harness.has_text(&copy::not_created(None, true)));

    assert!(!Desk::default().open().has(&notice));
}

/// Sending: the error banner when the agent session fails.
#[test]
fn a_failed_agent_session_is_said_in_the_banner_and_can_be_dismissed() {
    let mut harness = Desk::default().open();
    harness.emit(ArchcarEvent::SessionError {
        session_id: Some(SESSION),
        thread_id: Some(THREAD),
        message: "the agent exited with status 1".to_owned(),
        usage_limit: false,
    });
    let tree = harness.tree();
    let banner = tree.find(&control(keys::BANNER)).expect("the banner");
    assert_eq!(banner.role, "alert", "{banner:?}");
    assert!(harness.has(&control(keys::RESTART)));
    harness.assert_accessible();

    harness.click(&control(keys::DISMISS));
    assert!(!harness.has(&control(keys::BANNER)), "{:?}", harness.keys());
}

fn fail(harness: &mut Harness) {
    harness.emit(ArchcarEvent::SessionError {
        session_id: Some(SESSION),
        thread_id: Some(THREAD),
        message: "Not logged in".to_owned(),
        usage_limit: false,
    });
    // The daemon says this straight after a failed turn: the agent can take
    // another message.
    harness.emit(ArchcarEvent::SessionReady { session_id: SESSION, thread_id: THREAD });
}

fn started(replayed: bool) -> ArchcarEvent {
    ArchcarEvent::SessionStarted {
        session_id: SESSION,
        thread_id: THREAD,
        workspace: crate::testing::fixtures::FIRST_WORKSPACE.to_owned(),
        kind: archductor_core::session_kind::SessionKind::CLAUDE,
        pid: 1,
        replayed,
        ready: replayed,
        runtime_state: None,
    }
}

#[test]
fn a_failed_turn_stays_said_until_the_agent_is_restarted() {
    let mut harness = Desk::default().open();
    fail(&mut harness);
    assert!(harness.has_text("Not logged in"), "{:?}", harness.texts());
    harness.emit(started(true));
    assert!(harness.has(&control(keys::BANNER)), "a reconnect is not a restart");
    harness.emit(started(false));
    assert!(!harness.has(&control(keys::BANNER)), "{:?}", harness.texts());
}

#[test]
fn sending_the_next_message_takes_the_failure_down() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::WaitingForInput));
    let mut harness = desk.open();
    fail(&mut harness);
    assert!(harness.has(&control(keys::BANNER)));
    type_text(&mut harness, "Try again");
    harness.click(&control(keys::SEND));
    assert!(!harness.has(&control(keys::BANNER)), "{:?}", harness.texts());
}

/// Composer input: "placeholder varies with plan state", when the daemon
/// changes the mode itself.
#[test]
fn plan_mode_changed_elsewhere_shows_without_asking() {
    let mut harness = Desk::default().open();
    assert_eq!(placeholder(&harness), copy::PLACEHOLDER);
    harness.emit(ArchcarEvent::ChatPlanUpdated {
        thread_id: THREAD,
        plan_mode: true,
        plan_path: None,
    });
    assert_eq!(placeholder(&harness), copy::PLACEHOLDER_PLANNING);
    let tree = harness.tree();
    let plan = tree.find(&control(keys::PLAN)).expect("the plan toggle");
    assert!(plan.has_state("checked"), "{:?}", plan.states);
}

/// Controls: the plan and focus shortcuts.
#[test]
fn the_plan_and_focus_commands_act_on_the_chat_in_front() {
    let mut harness = Desk::default().open();
    harness.change_with(|app, tx| {
        assert!(commands::invoke(app, tx, CommandId::TogglePlanMode));
    });
    let asked = requests(&harness, |request| {
        matches!(request, ArchcarRequest::SetChatPlanMode { thread_id: THREAD, plan_mode: true })
    });
    assert_eq!(asked.len(), 1, "{:?}", harness.daemon.requests());
    assert_eq!(placeholder(&harness), copy::PLACEHOLDER_PLANNING);

    assert_ne!(harness.focused(), Some(input()));
    harness.change_with(|app, tx| {
        assert!(commands::invoke(app, tx, CommandId::FocusComposer));
    });
    assert_eq!(harness.focused(), Some(input()));
}

fn quoting() -> Harness {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    chat.user("Why does it stall?");
    chat.agent("The timer is rebuilt on every deploy.");
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    Harness::builder().daemon(chat.daemon()).route(Route::Workspace { name }).start()
}

fn select_the_chat(harness: &mut Harness) {
    let rows = chat_keys::rows(THREAD);
    harness.change_with(move |_: &mut AppState, tx: &mut Tx| tx.select_all_text(rows));
}

/// The key that goes to the message takes what is selected in the chat
/// with it, one chip per press.
#[test]
fn text_selected_in_the_chat_is_quoted_into_the_message() {
    let mut harness = quoting();
    let command_l = Mods { cmd: true, ..Mods::NONE };
    for _ in 0..2 {
        select_the_chat(&mut harness);
        harness.press(Key::Command('l'), command_l);
        assert_eq!(harness.focused(), Some(input()));
    }
    let written = draft(&harness);
    assert!(written.starts_with("> "), "{written}");
    assert_eq!(written.matches("> The timer is rebuilt on every deploy.").count(), 2, "{written}");
    assert!(harness.snapshot("composer-quote-dark").exists());

    // With nothing selected it only goes to the message.
    harness.press(Key::Command('l'), command_l);
    assert_eq!(draft(&harness), written);
}

/// A table, a list and code are still that in the message they are quoted
/// into.
#[test]
fn a_quote_keeps_tables_lists_and_code() {
    const ANSWER: &str = "Two **ways**:\n\n1. Wait\n   - or `retry`\n2. Stop\n\n\
        | Way | Cost |\n| --- | ---: |\n| Wait | 1 |\n| Stop | 2 |\n\n\
        ```rust\nfn wait() {\n    retry();\n}\n```";
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    chat.user("How do I fix it?");
    chat.agent(ANSWER);
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let mut harness = Harness::builder().daemon(chat.daemon()).route(Route::Workspace { name }).start();
    select_the_chat(&mut harness);
    harness.press(Key::Command('l'), Mods { cmd: true, ..Mods::NONE });
    let quoted: Vec<String> = ANSWER.lines().map(|line| format!("> {line}").trim_end().to_owned()).collect();
    let written = draft(&harness);
    assert!(written.contains(&quoted.join("\n")), "{written}");
}

#[test]
fn the_menu_of_selected_text_quotes_it() {
    let mut harness = quoting();
    select_the_chat(&mut harness);
    let tree = harness.tree();
    let said = |name: &str| name.starts_with("The timer is rebuilt");
    let words = tree.walk().filter(|node| node.name.as_deref().is_some_and(said)).last();
    let [x, y, _, height] = words.expect("the answer").bounds;
    harness.secondary_click_at(x + 20.0, y + height / 2.0);
    let runtime = harness.runtime();
    let menu = runtime.popup_menu().expect("the menu of the text");
    assert!(menu.find("copy").is_some(), "its own items stay");
    assert_eq!(menu.find("quote").map(rune::PopupItem::title), Some(copy::QUOTE));
    runtime.resolve_popup(Some("quote")).expect("picked");
    harness.advance(0.1);
    assert!(draft(&harness).contains("> The timer is rebuilt"), "{}", draft(&harness));
}

/// `@terminal` puts what a terminal shows in the message, as a file.
#[test]
fn a_terminal_is_mentioned_as_a_file_of_what_it_shows() {
    let mut harness = Desk::default().open();
    harness.change(|app| {
        let dock = app.screens.workspace.terminal.dock_mut(fixtures::FIRST_WORKSPACE);
        for screen in ["$ make dev\nready on :3000", "$ cargo test\n2 failed"] {
            let id = dock.open_terminal(1000).expect("room for a terminal");
            dock.terminal_mut(id).expect("it").screen.apply(screen);
        }
    });
    type_text(&mut harness, "Why did @termi");
    assert!(harness.has_text("2 failed"), "{:?}", harness.texts());
    harness.assert_accessible();
    assert!(harness.snapshot("composer-mention-terminal-dark").exists());
    harness.press(Key::Down, Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    let saved = requests(&harness, |request| matches!(request, ArchcarRequest::SaveChatPaste { .. }));
    let [ArchcarRequest::SaveChatPaste { text, .. }] = saved.as_slice() else {
        panic!("one file, not {saved:?}");
    };
    assert_eq!(text, "$ cargo test\n2 failed");
    assert_eq!(draft(&harness), "Why did @.context/archductor/7/paste-1.txt ");
    assert!(sent(&harness).is_empty(), "Return picked the terminal; it did not send");
}

/// `#` puts a workspace's pull request in the message, address and all.
#[test]
fn a_pull_request_is_mentioned_by_its_number() {
    let mut harness = Desk::default().open();
    type_text(&mut harness, "Compare with #31");
    let tree = harness.tree();
    let menu = tree.find(&keys::menu(THREAD)).expect("the menu");
    assert_eq!(menu.name.as_deref(), Some(copy::PULL_REQUESTS_MENU));
    harness.assert_accessible();
    assert!(harness.snapshot("composer-mention-pull-request-dark").exists());
    harness.press(Key::Text("1".to_owned()), Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(draft(&harness), "Compare with #311 (https://example.invalid/pull/311) ");
}

/// A number no pull request has may be an issue's: Return sends it as it
/// was typed, and the arrow keys still reach what is offered.
#[test]
fn a_number_without_a_pull_request_is_sent_as_typed() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::WaitingForInput));
    let mut harness = desk.open();
    type_text(&mut harness, "Fix #31");
    assert!(harness.has(&keys::menu(THREAD)), "it still offers the longer numbers");
    harness.assert_accessible();
    harness.press(Key::Enter, Mods::NONE);
    let messages = sent(&harness);
    let [ArchcarRequest::QueueChatInput { input, .. } | ArchcarRequest::SendInput { input, .. }] =
        messages.as_slice()
    else {
        panic!("one message, not {messages:?}");
    };
    assert_eq!(input, "Fix #31");

    let mut harness = Desk::default().open();
    type_text(&mut harness, "Fix #31");
    harness.press(Key::Down, Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(draft(&harness), "Fix #318 (https://example.invalid/pull/318) ");
    assert!(sent(&harness).is_empty(), "Return picked the pull request; it did not send");
}
