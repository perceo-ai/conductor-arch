//! The composer in the running app, against a fake daemon.

mod cut_off;
mod desk;
mod editing;
mod limit;
mod parity;
mod saved;
mod signed_out;
mod tasks;

use std::path::Path;

use archductor_core::archcar::harness_contract::ProviderInteractionResolution;
use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarInputDelivery, ArchcarRequest};
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;
use rune::{ClipboardContent, Key, Mods};

use self::desk::{Desk, OTHER_THREAD, SESSION, THREAD};
use super::keys;
use super::limits::PASTE_AS_FILE_OVER;
use super::model;
use crate::daemon::DaemonId;
use crate::domain::ChatId;
use crate::screens::workspace::chats;
use crate::strings::composer as copy;
use crate::testing::Harness;
use crate::theme::{size, space};
use crate::update::Msg as ShellMsg;

/// The platform's main shortcut modifier.
const PRIMARY: Mods = Mods {
    #[cfg(target_os = "macos")]
    cmd: true,
    #[cfg(not(target_os = "macos"))]
    ctrl: true,
    ..Mods::NONE
};

fn input() -> String {
    keys::input(THREAD)
}

fn control(control: &str) -> String {
    keys::control(THREAD, control)
}

fn type_text(harness: &mut Harness, text: &str) {
    harness.type_into(&input(), text);
}

/// What chat `THREAD`'s draft would send the agent.
fn draft(harness: &Harness) -> String {
    let state = harness.state();
    let key = model::draft_key(state, THREAD);
    state.screens.workspace.composer.draft(&key).document().for_agent()
}

fn placeholder(harness: &Harness) -> &'static str {
    super::input::placeholder(harness.state(), THREAD)
}

fn refresh(harness: &mut Harness) {
    harness.emit(ArchcarEvent::ChatQueueUpdated { thread_id: THREAD });
}

fn sent(harness: &Harness) -> Vec<ArchcarRequest> {
    let changes = |request: &ArchcarRequest| {
        matches!(
            request,
            ArchcarRequest::QueueChatInput { .. }
                | ArchcarRequest::SendInput { .. }
                | ArchcarRequest::InterruptTurn { .. }
                | ArchcarRequest::ResolveProviderInteraction { .. }
        )
    };
    harness.daemon.requests().into_iter().filter(changes).collect()
}

#[test]
fn an_empty_composer_names_its_parts() {
    let desk = Desk::default();
    desk.set_context_used(84_000, Some(200_000));
    let mut harness = desk.open();
    assert!(harness.snapshot("composer-empty-dark").exists());
    let tree = harness.dump_tree("composer");
    let field = tree.find(&input()).expect("the input");
    assert_eq!(field.name.as_deref(), Some(copy::INPUT_LABEL));
    let send = tree.find(&control(keys::SEND)).expect("the send button");
    assert_eq!(send.name.as_deref(), Some(copy::SEND));
    assert!(send.states.iter().any(|state| state == "disabled"), "{:?}", send.states);
    for toggle in [keys::FAST, keys::PLAN, keys::ASK] {
        let node = tree.find(&control(toggle)).expect("a toggle");
        assert_eq!(node.role, "button");
        assert!(!node.states.iter().any(|state| state == "checked"), "{toggle}: {:?}", node.states);
    }
    assert!(harness.has_text("42%"), "{:?}", harness.texts());
    harness.assert_accessible();

    let mut light = desk.open_in(Harness::builder().light());
    assert!(light.snapshot("composer-empty-light").exists());
}

#[test]
fn the_ring_opens_what_the_chat_has_used() {
    let desk = Desk::default();
    desk.set_context_used(84_000, Some(200_000));
    let mut harness = desk.open();
    let ring = control(keys::CONTEXT);
    let spoken = |harness: &Harness| {
        let tree = harness.dump_tree("composer-context");
        tree.find(&ring).and_then(|node| node.name.clone()).unwrap_or_default()
    };
    assert_eq!(spoken(&harness), copy::context_used_label(42));
    harness.hover(&ring);
    harness.advance(1.0);
    for text in [
        "84,000 of 200,000 tokens used",
        "Estimated cost: $1.84",
        "1,200 input, 640,000 cache read, cache write not reported, 9,300 output",
    ] {
        assert!(harness.has_text(text), "{text}: {:?}", harness.texts());
    }
    harness.snapshot("composer-context-dark");
    harness.assert_accessible();

    // The agent moved to a model whose window it has not stated.
    desk.set_context_used(260_000, None);
    harness.emit(ArchcarEvent::ChatUsageChanged { thread_id: THREAD });
    assert!(harness.has_text("260K"), "{:?}", harness.texts());
    assert!(spoken(&harness).contains("has not said yet"));

    let light = Harness::builder().light();
    desk.set_context_used(182_000, Some(200_000));
    let mut light = desk.open_in(light);
    light.hover(&ring);
    light.advance(1.0);
    light.snapshot("composer-context-light");
}

/// The ring stands directly left of the main button, on the last line of the
/// controls, however many lines those need.
#[test]
fn the_ring_stays_beside_the_main_button() {
    const LONG_MODEL: &str = "claude-opus-experimental-with-a-very-long-model-name";
    let mut wrapped = Vec::new();
    for (width, height) in [(1600.0, 900.0), (1280.0, 800.0), size::WINDOW_MIN] {
        for long_model in [false, true] {
            for (session, main) in [
                (AgentSessionState::WaitingForInput, keys::SEND),
                (AgentSessionState::Running, keys::STOP),
            ] {
                let desk = Desk::default();
                desk.set_context_used(84_000, Some(200_000));
                desk.set_session(Some(session));
                let mut harness = desk.open_in(Harness::builder().size(width, height));
                if long_model {
                    harness.change(|app| {
                        chats::changed(app, ChatId(THREAD), |chat| {
                            chat.model = Some(LONG_MODEL.to_owned());
                        });
                    });
                }
                let case = format!("{main} at {width}, long model: {long_model}");
                let rect = |name: &str| harness.rect(&control(name)).expect(&case);
                let ([left, top, ring_width, ring_height], main) = (rect(keys::CONTEXT), rect(main));
                assert!((main[0] - (left + ring_width) - space::SM).abs() < 0.5, "{case}: beside");
                assert!((top - main[1]).abs() < 0.5, "{case}: on one line");
                assert!((ring_height - main[3]).abs() < 0.5, "{case}: as tall");
                let ask = rect(keys::ASK);
                assert!((ask[1] - top).abs() < 0.5, "{case}: on the last line of the controls");
                assert!(ask[0] + ask[2] <= left, "{case}: clear of the controls");
                let model = format!("{}-trigger", control(keys::MODEL));
                let one_line = harness.rect(&model).expect(&case)[1] >= top;
                assert!(one_line || long_model || width < 1280.0, "{case}: one line is enough");
                wrapped.push(!one_line);

                harness.click(&control(keys::CONTEXT));
                assert!(harness.has_text("84,000 of 200,000 tokens used"), "{case}");
            }
        }
    }
    assert!(wrapped.contains(&true) && wrapped.contains(&false), "one line and several");
}

/// The two selects and the three modes read as one set: the main
/// button's height, and the same gap between each two.
#[test]
fn the_controls_are_one_size_and_evenly_spaced() {
    let desk = Desk::default();
    let harness = desk.open_in(Harness::builder().size(1280.0, 800.0));
    let select = |name: &str| format!("{}-trigger", control(name));
    let controls = [
        select(keys::MODEL),
        select(keys::EFFORT),
        control(keys::FAST),
        control(keys::PLAN),
        control(keys::ASK),
    ]
    .map(|key| harness.rect(&key).expect(&key));
    for [_, top, _, height] in controls {
        assert!((height - size::ICON_BUTTON).abs() < 0.5, "one height: {controls:?}");
        assert!((top - controls[0][1]).abs() < 0.5, "one line: {controls:?}");
    }
    for pair in controls.windows(2) {
        let gap = pair[1][0] - (pair[0][0] + pair[0][2]);
        assert!((gap - space::SM).abs() < 0.5, "even gaps: {controls:?}");
    }
}

#[test]
fn pressing_the_ring_opens_its_card_at_once() {
    let desk = Desk::default();
    desk.set_context_used(84_000, Some(200_000));
    let mut harness = desk.open();
    let full = "84,000 of 200,000 tokens used";
    assert!(!harness.has_text(full));
    harness.click(&control(keys::CONTEXT));
    assert!(harness.has_text(full), "{:?}", harness.texts());
}

#[test]
fn opening_the_card_reads_the_plan_limits_again_when_they_are_old() {
    let desk = Desk::default();
    desk.set_context_used(84_000, Some(200_000));
    desk.set_plan_used(20);
    let mut harness = desk.open();
    let ring = control(keys::CONTEXT);
    let reads = |harness: &Harness| {
        let requests = harness.daemon.requests();
        requests.iter().filter(|request| matches!(request, ArchcarRequest::GetProviderUsage { .. })).count()
    };
    let before = reads(&harness);
    desk.set_plan_used(65);
    harness.click(&ring);
    assert!(harness.has_text("Session: 20% used"), "{:?}", harness.texts());
    assert_eq!(reads(&harness), before, "they were just read");

    harness.press(Key::Escape, Mods::NONE);
    harness.change(|app| app.screens.host_setup.usage.now -= 10 * 60);
    harness.advance(1.0);
    assert_eq!(reads(&harness), before, "nothing shows them");
    harness.click(&ring);
    harness.advance(1.0);
    assert!(harness.has_text("Session: 65% used"), "{:?}", harness.texts());
    assert_eq!(reads(&harness), before + 1, "once, not on every frame");
}

#[test]
fn a_chat_whose_agent_has_said_nothing_shows_no_ring() {
    let harness = Desk::default().open();
    assert!(!harness.has(&control(keys::CONTEXT)));
}

#[test]
fn enter_queues_the_message_and_empties_the_input() {
    let desk = Desk::default();
    let mut harness = desk.open();
    type_text(&mut harness, "Fix the retry timer");
    harness.press(Key::Enter, Mods::NONE);
    let requests = sent(&harness);
    let [ArchcarRequest::QueueChatInput { thread_id, input, visible_input, session_kind, .. }] =
        requests.as_slice()
    else {
        panic!("one queued message, not {requests:?}");
    };
    assert_eq!((*thread_id, input.as_str()), (THREAD, "Fix the retry timer"));
    assert_eq!(visible_input.as_deref(), Some("Fix the retry timer"));
    assert_eq!(*session_kind, SessionKind::CLAUDE);
    assert_eq!(draft(&harness), "");
    assert_eq!(desk.queued(), ["Fix the retry timer"]);
    assert!(harness.has(&keys::queued(1)), "the queue shows it: {:?}", harness.keys());
}

#[test]
fn a_blank_message_is_not_sent() {
    let mut harness = Desk::default().open();
    type_text(&mut harness, "   ");
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(sent(&harness), Vec::new());
}

#[test]
fn the_send_now_shortcut_goes_into_the_running_turn() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::Running));
    let mut harness = desk.open();
    type_text(&mut harness, "Also check the tests");
    harness.press(Key::Enter, PRIMARY);
    let requests = sent(&harness);
    let [ArchcarRequest::SendInput { session_id, input, delivery, .. }] = requests.as_slice() else {
        panic!("one message sent now, not {requests:?}");
    };
    assert_eq!((*session_id, input.as_str()), (SESSION, "Also check the tests"));
    assert_eq!(*delivery, ArchcarInputDelivery::Immediate);
    assert_eq!(draft(&harness), "");
}

#[test]
fn send_now_with_no_agent_running_queues() {
    let mut harness = Desk::default().open();
    type_text(&mut harness, "Start here");
    harness.press(Key::Enter, PRIMARY);
    assert!(matches!(sent(&harness).as_slice(), [ArchcarRequest::QueueChatInput { .. }]));
}

#[test]
fn a_refused_message_comes_back_with_the_reason() {
    let desk = Desk::default();
    desk.refuse(true);
    let mut harness = desk.open();
    type_text(&mut harness, "Fix the retry timer");
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(draft(&harness), "Fix the retry timer");
    assert!(harness.has(&control(keys::BANNER)), "{:?}", harness.keys());
    assert!(harness.has_text(copy::SEND_FAILED), "{:?}", harness.texts());
    assert!(harness.snapshot("composer-error-dark").exists());
    harness.assert_accessible();
    harness.click(&control(keys::COPY_PROBLEM));
    let copied = harness.take_copied().unwrap_or_default();
    assert!(copied.starts_with(copy::SEND_FAILED), "{copied}");

    desk.refuse(false);
    harness.click(&control(keys::RESTART));
    assert!(!harness.has(&control(keys::BANNER)), "restarting clears the banner");
    let restarted = harness.daemon.requests().into_iter().any(|request| {
        matches!(request, ArchcarRequest::EnsureChatThreadSession { thread_id: THREAD, .. })
    });
    assert!(restarted);
}

#[test]
fn a_long_paste_becomes_a_file_chip() {
    let mut harness = Desk::default().open();
    harness.click(&input());
    harness.runtime().paste("short");
    harness.settle();
    assert_eq!(draft(&harness), "short");
    harness.runtime().paste("x".repeat(PASTE_AS_FILE_OVER + 1));
    harness.settle();
    assert_eq!(draft(&harness), "short@.context/archductor/7/paste-1.txt ");
    assert!(harness.snapshot("composer-chips-dark").exists());
}

#[test]
fn pasted_files_are_attached_and_big_ones_are_named() {
    let mut harness = Desk::default().open();
    let (shot, missing) = (Path::new("/tmp/shot.png"), Path::new("/tmp/missing.zip"));
    harness.state().os.host.write(shot, b"png bytes");
    harness.click(&input());
    let content = ClipboardContent::new("shot.png").with_files([shot.to_path_buf(), missing.to_path_buf()]);
    harness.runtime().paste_content(content);
    harness.settle();
    assert_eq!(draft(&harness), "@.context/archductor/7/shot.png ");
    let saved = harness.daemon.requests().into_iter().find_map(|request| match request {
        ArchcarRequest::SaveChatAttachment { kind, data_base64, .. } => Some((kind, data_base64)),
        _ => None,
    });
    assert_eq!(saved, Some(("image".to_owned(), "cG5nIGJ5dGVz".to_owned())));
    let toasts = harness.state().overlays.toasts.messages().join(" ");
    assert!(toasts.contains(copy::PASTE_FAILED), "{toasts}");
}

#[test]
fn a_file_mention_filters_as_it_is_typed_and_enter_inserts_it() {
    let mut harness = Desk::default().open();
    type_text(&mut harness, "See @retq");
    let tree = harness.dump_tree("composer-mention");
    let menu = tree.find(&keys::menu(THREAD)).expect("the menu");
    assert_eq!((menu.role.as_str(), menu.name.as_deref()), ("list-box", Some(copy::FILES_MENU)));
    let first = tree.find(&keys::menu_row(THREAD, 0)).expect("a row");
    assert_eq!(first.name.as_deref(), Some("retry_queue.rs, crates/payments/src/retry_queue.rs"));
    assert!(first.states.iter().any(|state| state == "selected"), "{:?}", first.states);
    let field = tree.find(&input()).expect("the input");
    assert!(field.states.iter().any(|state| state == "expanded"), "{:?}", field.states);
    assert!(harness.snapshot("composer-mention-dark").exists());
    harness.assert_accessible();

    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(draft(&harness), "See @crates/payments/src/retry_queue.rs ");
    assert!(sent(&harness).is_empty(), "Enter picked the file; it did not send");
    assert!(!harness.has(&keys::menu(THREAD)));
}

#[test]
fn the_menu_moves_with_the_arrows_and_closes_on_escape() {
    let mut harness = Desk::default().open();
    type_text(&mut harness, "/re");
    assert!(harness.has(&keys::menu_row(THREAD, 1)), "{:?}", harness.keys());
    harness.press(Key::Down, Mods::NONE);
    harness.press(Key::Tab, Mods::NONE);
    assert_eq!(draft(&harness), "/release-notes ");

    type_text(&mut harness, "/re");
    harness.press(Key::Escape, Mods::NONE);
    assert!(!harness.has(&keys::menu(THREAD)));
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(sent(&harness).len(), 1, "with the menu closed, Enter sends");
}

#[test]
fn the_queue_reorders_from_the_keyboard() {
    let desk = Desk::default();
    desk.queue(&["First: fix the timer", "Second: add a test", "Third: update the notes"]);
    let mut harness = desk.open();
    assert!(harness.snapshot("composer-queue-dark").exists());
    let tree = harness.dump_tree("composer-queue");
    let up = tree.find(&keys::queued_action(3, keys::MOVE_UP)).expect("a move button");
    assert_eq!(up.name.as_deref(), Some("Move up, queued message 3"));
    harness.assert_accessible();

    harness.focus_by_role("button", "Move up, queued message 3");
    assert_eq!(harness.focused(), Some(keys::queued_action(3, keys::MOVE_UP)));
    harness.press(Key::Text(" ".to_owned()), Mods::NONE);
    refresh(&mut harness);
    assert_eq!(
        desk.queued(),
        ["First: fix the timer", "Third: update the notes", "Second: add a test"]
    );
    harness.click(&keys::queued_action(1, keys::REMOVE));
    refresh(&mut harness);
    assert_eq!(desk.queued().len(), 2);
    assert!(!harness.has(&keys::queued(1)));
}

#[test]
fn stop_interrupts_the_turn_and_leaves_the_session() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::Running));
    let mut harness = desk.open();
    let tree = harness.tree();
    let stop = tree.find(&control(keys::STOP)).expect("stop, with nothing typed");
    assert_eq!(stop.name.as_deref(), Some(copy::STOP));
    harness.click(&control(keys::STOP));
    let requests = sent(&harness);
    assert!(
        matches!(requests.as_slice(), [ArchcarRequest::InterruptTurn { session_id: SESSION }]),
        "{requests:?}"
    );
    let killed = harness.daemon.requests().into_iter().any(|request| {
        matches!(request, ArchcarRequest::KillSession { .. })
    });
    assert!(!killed);
}

#[test]
fn one_button_is_stop_only_while_a_turn_runs_and_nothing_is_typed() {
    let desk = Desk::default();
    let mut harness = desk.open();
    let shows = |harness: &Harness| {
        (harness.has(&control(keys::SEND)), harness.has(&control(keys::STOP)))
    };
    assert_eq!(shows(&harness), (true, false), "idle and empty: Send");
    let place = harness.rect(&control(keys::SEND)).unwrap();
    type_text(&mut harness, "a thought");
    assert_eq!(shows(&harness), (true, false), "idle with text: Send");

    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::Running));
    let mut harness = desk.open();
    assert_eq!(shows(&harness), (false, true), "running and empty: Stop");
    // Stop stands exactly where Send stood.
    assert_eq!(harness.rect(&control(keys::STOP)).unwrap(), place);
    harness.assert_accessible();
    assert!(harness.snapshot("composer-stop-dark").exists());

    type_text(&mut harness, "one more thing");
    assert_eq!(shows(&harness), (true, false), "running with text: Send");
    assert_eq!(harness.rect(&control(keys::SEND)).unwrap(), place);
    // It queues what is typed and leaves the turn alone, and with the
    // input empty again the button is Stop.
    harness.click(&control(keys::SEND));
    let requests = sent(&harness);
    assert!(
        matches!(
            requests.as_slice(),
            [ArchcarRequest::QueueChatInput { input, .. }] if input == "one more thing"
        ),
        "{requests:?}"
    );
    assert_eq!(shows(&harness), (false, true), "sent: Stop again");
}

#[test]
fn toggles_ask_the_daemon_and_show_what_it_says() {
    let desk = Desk::default();
    let mut harness = desk.open();
    harness.click(&control(keys::PLAN));
    harness.click(&control(keys::ASK));
    harness.click(&control(keys::FAST));
    let tree = harness.tree();
    for toggle in [keys::PLAN, keys::ASK, keys::FAST] {
        let node = tree.find(&control(toggle)).expect("a toggle");
        assert!(node.states.iter().any(|state| state == "checked"), "{toggle}: {:?}", node.states);
    }
    assert_eq!(placeholder(&harness), copy::PLACEHOLDER_PLANNING);
    assert!(harness.snapshot("composer-toggles-dark").exists());

    desk.refuse(true);
    harness.click(&control(keys::PLAN));
    assert!(harness.has_text(copy::CHANGE_FAILED), "{:?}", harness.texts());
    let tree = harness.tree();
    let plan = tree.find(&control(keys::PLAN)).expect("the plan toggle");
    assert!(plan.states.iter().any(|state| state == "checked"), "a refused change changes nothing");
}

#[test]
fn choices_made_before_the_agent_starts_are_sent_when_it_does() {
    let mut harness = Desk::default().open();
    harness.click(&control(keys::FAST));
    let asked = |harness: &Harness| {
        harness.daemon.requests().into_iter().any(|request| {
            matches!(request, ArchcarRequest::SetSessionFastMode { session_id: SESSION, fast_mode: true })
        })
    };
    assert!(!asked(&harness), "there is no session to tell yet");
    harness.emit(ArchcarEvent::SessionReady { session_id: SESSION, thread_id: THREAD });
    assert!(asked(&harness));
}

#[test]
fn with_a_plan_waiting_the_message_is_what_to_change() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::WaitingForInput));
    desk.set_pending_plan(true);
    let mut harness = desk.open();
    assert_eq!(placeholder(&harness), copy::PLACEHOLDER_REVISING);
    assert!(harness.has_text(copy::WAITING));
    type_text(&mut harness, "Keep the old timer too");
    harness.click(&control(keys::SEND));
    let requests = sent(&harness);
    let [ArchcarRequest::ResolveProviderInteraction { interaction_id, resolution }] = requests.as_slice()
    else {
        panic!("one plan revision, not {requests:?}");
    };
    assert_eq!(interaction_id, "plan-1");
    let reason = Some("Keep the old timer too".to_owned());
    assert_eq!(*resolution, ProviderInteractionResolution::Deny { reason });
}

#[test]
fn a_draft_stays_with_its_chat_and_its_machine() {
    let desk = Desk::default();
    let mut harness = desk.open();
    type_text(&mut harness, "Half a thought");
    let devbox = DaemonId::Saved("devbox".into());
    harness.daemon.set_identity(devbox.clone());
    harness.dispatch(ShellMsg::SwitchMachine(devbox));
    let composer = |harness: &Harness| {
        let state = harness.state();
        let key = model::draft_key(state, THREAD);
        state.screens.workspace.composer.draft(&key).edit.text.clone()
    };
    assert_eq!(composer(&harness), "", "chat 7 on the other machine is another chat");
    harness.daemon.set_identity(DaemonId::Local);
    harness.dispatch(ShellMsg::SwitchMachine(DaemonId::Local));
    assert_eq!(composer(&harness), "Half a thought");
    let other = (DaemonId::Local, OTHER_THREAD, None);
    assert!(harness.state().screens.workspace.composer.draft(&other).is_blank());
}

/// Paste attachments (WP-30A sweep): text at the limit stays text, and a
/// longer paste the daemon will not keep goes in as text too. A paste is
/// never lost.
#[test]
fn a_long_paste_that_cannot_be_saved_goes_in_as_text() {
    let desk = Desk::default();
    let mut harness = desk.open();
    let saves = |harness: &Harness| {
        let asked = harness.daemon.requests().into_iter();
        asked.filter(|request| matches!(request, ArchcarRequest::SaveChatPaste { .. })).count()
    };
    harness.click(&input());
    let at_limit = "x".repeat(PASTE_AS_FILE_OVER);
    harness.runtime().paste(at_limit.clone());
    harness.settle();
    assert_eq!(draft(&harness), at_limit);
    assert_eq!(saves(&harness), 0, "text at the limit is not made a file");

    desk.refuse(true);
    let long = "y".repeat(PASTE_AS_FILE_OVER + 1);
    harness.runtime().paste(long.clone());
    harness.settle();
    assert_eq!(saves(&harness), 1);
    assert_eq!(draft(&harness), format!("{at_limit}{long}"));
}

/// Mentions (WP-30A sweep): "hidden when there are no options", and a
/// click on a row picks it as Enter does.
#[test]
fn a_mention_says_when_some_files_were_not_searched() {
    let mut harness = Desk::default().open();
    type_text(&mut harness, "See @retq");
    assert!(!harness.has(&keys::menu_cut(THREAD)), "every file was searched");

    harness.change(|state| {
        for files in state.screens.workspace.composer.files.values_mut() {
            let mut cut = files.value().expect("the list was read").clone();
            cut.files.truncated = true;
            assert!(files.begin());
            assert!(!files.finish(Ok(cut)));
        }
    });
    assert!(harness.has(&keys::menu_cut(THREAD)));
    assert!(harness.has(&keys::menu_row(THREAD, 0)));
    harness.assert_accessible();
    assert!(harness.snapshot("composer-mention-cut-dark").exists());
}

#[test]
fn a_mention_nothing_matches_has_no_menu_and_a_click_picks_a_row() {
    let mut harness = Desk::default().open();
    type_text(&mut harness, "See @zzqqzzqq");
    assert!(!harness.has(&keys::menu(THREAD)), "{:?}", harness.keys());

    let mut harness = Desk::default().open();
    type_text(&mut harness, "See @retq");
    harness.click(&keys::menu_row(THREAD, 0));
    assert_eq!(draft(&harness), "See @crates/payments/src/retry_queue.rs ");
    assert!(!harness.has(&keys::menu(THREAD)));
    assert!(sent(&harness).is_empty(), "a click picked the file; it did not send");
}

fn modes_set(harness: &Harness) -> usize {
    let set = |request: &ArchcarRequest| {
        matches!(
            request,
            ArchcarRequest::SetChatApprovalMode { .. } | ArchcarRequest::SetChatPlanMode { .. }
        )
    };
    harness.daemon.requests().into_iter().filter(set).count()
}

#[test]
fn after_send_is_clicked_the_message_field_has_the_keyboard() {
    for session in [None, Some(AgentSessionState::Running)] {
        let desk = Desk::default();
        desk.set_session(session);
        let mut harness = desk.open();
        harness.click(&control(keys::ASK));
        let before = modes_set(&harness);
        type_text(&mut harness, "Fix the retry timer");
        harness.click(&control(keys::SEND));
        assert_eq!(sent(&harness).len(), 1);
        assert_eq!(harness.focused(), Some(input()), "session {session:?}");
        harness.press(Key::Enter, Mods::NONE);
        assert_eq!(modes_set(&harness), before, "Return changed no mode");
        assert_eq!(sent(&harness).len(), 1, "and sent nothing more");
    }
}

#[test]
fn return_never_presses_a_mode() {
    for toggle in [keys::FAST, keys::PLAN, keys::ASK] {
        let mut harness = Desk::default().open();
        type_text(&mut harness, "Fix the retry timer");
        let on = |harness: &Harness| harness.tree().find(&control(toggle)).unwrap().has_state("checked");
        let before = on(&harness);
        harness.click(&control(toggle));
        assert_ne!(on(&harness), before, "{toggle}: a click presses it");
        harness.press(Key::Enter, Mods::NONE);
        assert_ne!(on(&harness), before, "{toggle}: Return leaves it as it was put");
        harness.press(Key::Text(" ".to_owned()), Mods::NONE);
        assert_eq!(on(&harness), before, "{toggle}: Space still does");
    }
}

#[test]
fn stopping_a_turn_gives_the_keyboard_to_the_message_field() {
    let desk = Desk::default();
    desk.set_session(Some(AgentSessionState::Running));
    let mut harness = desk.open();
    harness.click(&control(keys::STOP));
    desk.set_session(Some(AgentSessionState::WaitingForInput));
    refresh(&mut harness);
    assert!(harness.has(&control(keys::SEND)));
    assert_eq!(harness.focused(), Some(input()));
}

#[test]
fn a_queue_button_that_goes_away_gives_the_keyboard_to_the_message_field() {
    let desk = Desk::default();
    desk.queue(&["First", "Second", "Third"]);
    let mut harness = desk.open();
    harness.click(&keys::queued_action(1, keys::REMOVE));
    refresh(&mut harness);
    assert_eq!(harness.focused(), Some(input()), "the message is gone");
    harness.press(Key::Enter, Mods::NONE);
    refresh(&mut harness);
    assert_eq!(desk.queued(), ["Second", "Third"], "Return moved nothing");

    harness.click(&keys::queued_action(3, keys::MOVE_UP));
    refresh(&mut harness);
    assert_eq!(desk.queued(), ["Third", "Second"]);
    assert_eq!(harness.focused(), Some(input()), "Move up is switched off at the top");
    harness.press(Key::Enter, Mods::NONE);
    refresh(&mut harness);
    assert_eq!(desk.queued(), ["Third", "Second"]);
}

#[test]
fn a_notice_that_is_dismissed_gives_the_keyboard_to_the_message_field() {
    let desk = Desk::default();
    desk.refuse(true);
    let mut harness = desk.open();
    harness.click(&control(keys::FAST));
    harness.click(&control(keys::PLAN));
    harness.click(&control(keys::DISMISS));
    assert!(!harness.has(&control(keys::BANNER)));
    assert_eq!(harness.focused(), Some(input()));
}

const UP: Key = Key::Up;
const DOWN: Key = Key::Down;

/// Type `texts` one by one, sending each.
fn send_each(harness: &mut Harness, texts: &[&str]) {
    for text in texts {
        type_text(harness, text);
        harness.press(Key::Enter, Mods::NONE);
    }
    harness.focus(&input());
}

#[test]
fn up_and_down_in_an_empty_input_step_through_sent_messages() {
    let desk = Desk::default();
    let mut harness = desk.open();
    harness.focus(&input());
    harness.press(UP, Mods::NONE);
    assert_eq!(draft(&harness), "", "nothing has been sent");
    send_each(&mut harness, &["First", "Second\nwith two lines", "Third", "Third"]);
    let mut step = |key: Key, shows: &str| {
        harness.press(key, Mods::NONE);
        assert_eq!(draft(&harness), shows);
    };
    step(DOWN, "");
    step(UP, "Third");
    step(UP, "Second\nwith two lines");
    step(UP, "First");
    step(UP, "First");
    step(DOWN, "Second\nwith two lines");
    step(DOWN, "Third");
    step(DOWN, "");
    step(UP, "Third");
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(desk.queued().last().map(String::as_str), Some("Third"));
    assert_eq!(desk.queued().len(), 5, "a message brought back is sent like any other");
}

#[test]
fn a_message_brought_back_and_changed_is_a_draft() {
    let mut harness = Desk::default().open();
    send_each(&mut harness, &["First", "Second"]);
    harness.press(UP, Mods::NONE);
    type_text(&mut harness, " again");
    harness.press(UP, Mods::NONE);
    assert_eq!(draft(&harness), "Second again", "Up is the editor's again");
    harness.press(DOWN, Mods::NONE);
    assert_eq!(draft(&harness), "Second again");
}

#[test]
fn up_leaves_typed_text_alone() {
    let mut harness = Desk::default().open();
    send_each(&mut harness, &["First"]);
    type_text(&mut harness, "Not sent yet");
    harness.press(UP, Mods::NONE);
    assert_eq!(draft(&harness), "Not sent yet");
}

#[test]
fn a_mention_comes_back_as_the_file_it_was() {
    let desk = Desk::default();
    let mut harness = desk.open();
    type_text(&mut harness, "See @retq");
    harness.press(Key::Enter, Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(sent(&harness).len(), 1);
    harness.press(UP, Mods::NONE);
    assert_eq!(draft(&harness), "See @crates/payments/src/retry_queue.rs ");
    // What ends in a mention does not open the mention menu.
    send_each(&mut harness, &["Older"]);
    harness.press(UP, Mods::NONE);
    harness.press(UP, Mods::NONE);
    assert!(!harness.has(&keys::menu(THREAD)));
}

/// Move the keyboard to a control that is no text field.
fn leave_the_input(harness: &mut Harness) {
    harness.focus(&control(keys::PLAN));
}

fn press_text(harness: &mut Harness, text: &str) {
    harness.press(Key::Text(text.to_owned()), Mods::NONE);
}

#[test]
fn typing_anywhere_writes_the_message() {
    let mut harness = Desk::default().open();
    leave_the_input(&mut harness);
    press_text(&mut harness, "F");
    assert_eq!(harness.focused(), Some(input()));
    press_text(&mut harness, "ix it");
    assert_eq!(draft(&harness), "Fix it", "nothing typed is lost or doubled");
}

#[test]
fn keys_that_are_not_typing_stay_where_they_are() {
    let mut harness = Desk::default().open();
    leave_the_input(&mut harness);
    press_text(&mut harness, " ");
    harness.press(Key::Text("j".to_owned()), PRIMARY);
    harness.press(Key::Down, Mods::NONE);
    assert_eq!(draft(&harness), "");
    assert_ne!(harness.focused(), Some(input()));
}

#[test]
fn typing_with_a_menu_open_does_not_write_a_message() {
    let mut harness = Desk::default().open();
    leave_the_input(&mut harness);
    harness.change(|app| {
        use crate::ui::overlay::{Msg, update};
        update(app, Msg::OpenDialog("some-dialog".to_owned()));
    });
    press_text(&mut harness, "F");
    assert_eq!(draft(&harness), "");
}
