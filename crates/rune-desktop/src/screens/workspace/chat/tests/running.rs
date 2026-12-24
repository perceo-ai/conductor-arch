//! The parity sweep (WP-30A): which cards read as still running (PARITY.md
//! §1.4 "Row types"). An interrupted turn leaves its cards marked running,
//! so the mark follows the agent, not the row.

use archductor_core::archcar::protocol::{ArchcarProjectionItem, ArchcarRequest, ArchcarResponse};
use archductor_core::session_state::AgentSessionState;

use super::{THREAD, keys, open};
use crate::strings::chat as copy;
use crate::state::Route;
use crate::testing::chat::{FakeChat, item};
use crate::testing::{Harness, fixtures};
use crate::theme::{size, typography};

/// A card the daemon still marks as running.
fn running(chat: &FakeChat, class: &str, title: &str) -> String {
    let id = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: title.to_owned(),
        status: "running".to_owned(),
        ..item(&id, class, "")
    });
    id
}

fn says_running(harness: &Harness, id: &str) -> bool {
    let tree = harness.tree();
    let row = tree.find(&keys::row(id)).expect("the row");
    row.walk()
        .any(|node| node.role == "status" && node.name.as_deref() == Some(copy::RUNNING))
}

#[test]
fn a_card_left_running_stops_when_the_agent_does_and_a_background_task_does_not() {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    chat.user("Build it and start the server.");
    let build = running(&chat, "command_card", "cargo build --release");
    let server = running(&chat, "background_card", "npm run dev");
    chat.set_session(Some((AgentSessionState::Running, false)));
    let mut harness = open(&chat);
    assert!(says_running(&harness, &build));
    assert!(says_running(&harness, &server));

    // The turn was interrupted: the agent waits, the rows still say running.
    chat.set_session(Some((AgentSessionState::WaitingForInput, true)));
    harness.emit(chat.updated());
    harness.advance(0.5);
    assert!(!says_running(&harness, &build), "the agent is idle");
    assert!(says_running(&harness, &server), "it outlives the turn");

    // The session is gone, and the background task with it.
    chat.set_session(None);
    harness.emit(chat.updated());
    harness.advance(0.5);
    assert!(!says_running(&harness, &server));
}

/// Every kind of tool call that can be left running.
const KINDS: [&str; 7] = [
    "command_card",
    "background_card",
    "file_card",
    "diff_card",
    "tool_card",
    "skill_card",
    "hook_feedback_card",
];

#[test]
fn a_running_tool_call_spins_its_own_icon_and_shows_nothing_else() {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    chat.user("Build it and start the server.");
    let done = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: "cargo fmt".to_owned(),
        status: "complete".to_owned(),
        ..item(&done, "command_card", "")
    });
    let ids = KINDS.map(|class| running(&chat, class, &format!("step for {class}")));
    chat.set_session(Some((AgentSessionState::Running, false)));
    let mut harness = open(&chat);

    // A finished call leads with its icon. A running one has the spinner
    // exactly there, the size the icon is, and no icon.
    let [icon_x, _, icon_width, icon_height] = harness.rect(&keys::card_glyph(&done)).unwrap();
    assert!(!harness.has(&keys::card_working(&done)));
    for (class, id) in KINDS.iter().zip(&ids) {
        assert!(!harness.has(&keys::card_glyph(id)), "{class} still draws its icon");
        let [x, _, width, height] = harness
            .rect(&keys::card_working(id))
            .unwrap_or_else(|| panic!("{class} has no spinner: {:?}", harness.keys()));
        assert!((x - icon_x).abs() < 0.5, "{class}: {x} {icon_x}");
        assert!((width - icon_width).abs() < 0.5 && (height - icon_height).abs() < 0.5, "{class}");
        assert!((width - size::ICON_SM).abs() < 0.5, "{class}: {width}");
        assert!(says_running(&harness, id), "{class} is not said to be running");
    }
    // Nothing else marks it: the word is spoken, never drawn.
    assert!(!harness.has_text(copy::RUNNING), "{:?}", harness.texts());
    harness.assert_accessible();
    assert!(harness.snapshot("chat-cards-running-dark").exists());

    // The turn ends: each icon is back, except the background task's,
    // which runs on.
    chat.set_session(Some((AgentSessionState::WaitingForInput, true)));
    harness.emit(chat.updated());
    harness.advance(0.5);
    for (class, id) in KINDS.iter().zip(&ids) {
        let background = *class == "background_card";
        assert_eq!(harness.has(&keys::card_working(id)), background, "{class}");
        assert_eq!(harness.has(&keys::card_glyph(id)), !background, "{class}");
    }
}


/// A UI font size away from the default, so text, and what is sized with it,
/// is scaled.
const LARGE_TEXT: f32 = 24.0;

/// Where the card's verb starts: the first words after its mark.
fn words_x(harness: &Harness, id: &str) -> f32 {
    let tree = harness.tree();
    let row = tree.find(&keys::row(id)).expect("the row");
    row.walk()
        .find(|node| node.role == "label" && node.name.as_deref() == Some("Ran"))
        .unwrap_or_else(|| panic!("{id} has no verb"))
        .bounds[0]
}

#[test]
fn a_running_tool_calls_mark_is_its_icons_size_at_any_text_size() {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    chat.user("Build it.");
    let done = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: "cargo fmt".to_owned(),
        status: "complete".to_owned(),
        ..item(&done, "command_card", "")
    });
    let build = running(&chat, "command_card", "cargo build");
    chat.set_session(Some((AgentSessionState::Running, false)));
    // `FakeChat::daemon` makes a new daemon on each call, so this one is
    // handed to the harness itself rather than through `open`.
    let daemon = chat.daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::GetSettingsSource { .. } => Some(ArchcarResponse::SettingsSource {
            scope: "app-shared".to_owned(),
            layer: "global".to_owned(),
            toml: format!("[customization.view]\nui_font_size = {LARGE_TEXT}\n"),
        }),
        _ => None,
    });
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    let mut harness = Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace { name })
        .start();
    assert!((typography::active().ui_size - LARGE_TEXT).abs() < f32::EPSILON);

    // Both marks are the icon size scaled with the text, not the icon size.
    let scaled = size::ICON_SM * LARGE_TEXT / typography::BASE_SIZE;
    let [_, _, icon_width, icon_height] = harness.rect(&keys::card_glyph(&done)).unwrap();
    let [_, _, width, height] = harness.rect(&keys::card_working(&build)).unwrap();
    assert!((width - icon_width).abs() < 0.5, "{width} {icon_width}");
    assert!((height - icon_height).abs() < 0.5, "{height} {icon_height}");
    assert!((width - scaled).abs() < 0.5, "{width} {scaled}");
    let running_x = words_x(&harness, &build);
    assert!((running_x - words_x(&harness, &done)).abs() < 0.5);

    // The call finishes: its icon takes the spinner's place and its words
    // stay where they were.
    chat.set_session(Some((AgentSessionState::WaitingForInput, true)));
    harness.emit(chat.updated());
    harness.advance(0.5);
    let [_, _, width, height] = harness.rect(&keys::card_glyph(&build)).unwrap();
    assert!((width - scaled).abs() < 0.5 && (height - scaled).abs() < 0.5, "{width} {height}");
    let finished_x = words_x(&harness, &build);
    assert!((finished_x - running_x).abs() < 0.5, "{running_x} -> {finished_x}");
}
