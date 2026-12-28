//! Rows and cards: every kind and state drawn, named, opened and copied.

mod sweep;

use archductor_core::archcar::protocol::{
    ArchcarBackgroundTask, ArchcarProjectionImage, ArchcarProjectionItem, ArchcarRequest, ArchcarResponse,
};
use archductor_core::provider_projection::BACKGROUND_AGENT_LAUNCH_BODY;
use archductor_core::session_state::AgentSessionState;
use base64::Engine;
use rune::{Key, Mods, Tx};

use super::super::{links, viewer};
use super::{THREAD, keys, open_in};
use crate::state::AppState;
use crate::strings::chat as copy;
use crate::strings::chat_cards as card_copy;
use crate::strings::copied as copied_copy;
use crate::testing::chat::{FakeChat, item};
use crate::testing::{FakeDaemon, Harness, HarnessBuilder, fixtures};

/// A window tall enough to show a whole fixture at once.
const TALL: (f32, f32) = (1100.0, 1500.0);

const MARKDOWN: &str = include_str!("markdown_fixture.md");

const DIFF: &str = "\
diff --git a/crates/payments/src/retry.rs b/crates/payments/src/retry.rs
--- a/crates/payments/src/retry.rs
+++ b/crates/payments/src/retry.rs
@@ -12,7 +12,8 @@ impl RetryQueue {
     pub fn start(&mut self) {
-        self.next_fire = Instant::now() + self.interval;
+        let saved = self.store.next_fire();
+        self.next_fire = saved.unwrap_or_else(|| Instant::now() + self.interval);
         self.timer.arm(self.next_fire);
     }
";

const OUTPUT: &str = "\
\u{1b}[1m\u{1b}[32m   Compiling\u{1b}[0m payments v0.4.1
\u{1b}[1m\u{1b}[32m    Finished\u{1b}[0m test profile in 4.31s
running 3 tests
test retry::keeps_next_fire ... \u{1b}[32mok\u{1b}[0m
test retry::drains_on_timer ... \u{1b}[32mok\u{1b}[0m
test retry::survives_deploy ... \u{1b}[31mFAILED\u{1b}[0m";

const TODOS: &str = "[x] Find where the timer is rebuilt\n[~] Persist the next fire time\n[ ] Add a test for a deploy";

const WATCH: &str = "[Archductor watch] 2 changes\n- payments-retry · chat \"Retry queue\" (#12) is waiting for input\n- docs-site · chat (#4) finished";

fn chat() -> FakeChat {
    FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD)
}

fn builder(light: bool) -> HarnessBuilder {
    let builder = Harness::builder().size(TALL.0, TALL.1);
    if light { builder.light() } else { builder }
}

/// A card: `class`, `title`, `body`, and how it stands.
fn card(chat: &FakeChat, class: &str, title: &str, body: &str, status: &str) -> String {
    let id = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: title.to_owned(),
        status: status.to_owned(),
        ..item(&id, class, body)
    });
    id
}

/// A row under `parent`.
fn nested(chat: &FakeChat, parent: &str, class: &str, title: &str, body: &str) -> String {
    let id = format!("item-{}", chat.len() + 1);
    chat.push_item(ArchcarProjectionItem {
        title: title.to_owned(),
        parent_id: Some(parent.to_owned()),
        ..item(&id, class, body)
    });
    id
}

#[test]
fn a_failed_command_shows_its_exit_code() {
    let chat = chat();
    chat.user("Run them.");
    for (id, code) in [("made", Some(2)), ("quiet", None), ("ended", Some(0))] {
        chat.push_item(ArchcarProjectionItem {
            title: format!("make {id}"),
            status: "failed".to_owned(),
            exit_code: code,
            ..item(id, "command_card", "")
        });
    }
    let mut harness = open_in(&chat, builder(false));
    assert!(harness.has_text("Exit code 2"), "{:?}", harness.texts());
    let failed = harness.texts().iter().filter(|text| *text == copy::FAILED).count();
    assert_eq!(failed, 2, "{:?}", harness.texts());
    harness.assert_accessible();
    assert!(harness.snapshot("chat-exit-code-dark").exists());
}

fn toggle(harness: &mut Harness, id: &str) {
    harness.click(&keys::card_toggle(id));
}

fn messages() -> FakeChat {
    let chat = chat();
    chat.user("Why does the retry queue stall after a deploy? See {notes.md} and {deploy-log-1a2b3c4d.txt}.");
    chat.push(
        "reasoning_card",
        "",
        "**Looking at the timer**\nThe queue drains on a timer, so a deploy that resets the timer would look like a stall.",
    );
    chat.agent("The timer is rebuilt on every deploy.\nIt starts from **zero**, so anything queued waits a full interval. See `retry.rs` or [the runbook](https://example.com/runbook).");
    chat.user(WATCH);
    chat
}

/// One card of each kind, closed. Returns the chat and the ids in order.
fn kinds() -> (FakeChat, Vec<String>) {
    let chat = chat();
    chat.user("Fix it.");
    let ids = vec![
        card(&chat, "command_card", "cargo test -p payments", OUTPUT, "complete"),
        card(&chat, "command_card", "cat crates/payments/src/retry.rs", "", "complete"),
        card(&chat, "command_card", "cargo build --release", "", "running"),
        card(&chat, "command_card", "cargo clippy", "error: unused variable", "failed"),
        card(&chat, "file_card", "crates/payments/src/retry.rs", "", "complete"),
        card(&chat, "diff_card", "crates/payments/src/retry.rs", DIFF, "complete"),
        card(&chat, "tool_card", "WebFetch https://example.com/runbook", "The runbook says to drain the queue before a deploy.", "complete"),
        card(&chat, "tool_card", "TodoWrite", TODOS, "complete"),
        card(&chat, "skill_card", "Used the release skill", "", "complete"),
        card(&chat, "hook_feedback_card", "PostToolUse", "cargo fmt changed 1 file", "complete"),
        card(&chat, "error_card", "The provider stopped answering", "429 Too Many Requests", "failed"),
        card(&chat, "background_card", "npm run dev", "ready on :5173", "running"),
    ];
    chat.set_session(Some((AgentSessionState::Running, false)));
    (chat, ids)
}

/// A card that hands work to a subagent which took `actions` actions.
fn delegation(actions: usize) -> (FakeChat, String) {
    let chat = chat();
    chat.user("Audit the retry path.");
    let parent = card(
        &chat,
        "tool_card",
        "Agent Audit the retry path",
        "[Subagent hand-back] The subagent finished. The report follows:\n\n## Findings\n- The timer is rebuilt on deploy.\n- Nothing persists `next_fire`.\n\nagentId: a1b2c3",
        "complete",
    );
    nested(&chat, &parent, "subagent_card", "Asked subagent", "Audit the retry path and report.");
    for action in 1..=actions {
        nested(&chat, &parent, "command_card", &format!("rg -n step_{action} crates/"), "");
    }
    nested(&chat, &parent, "nested_transcript_card", "", "The timer is the cause. **Two** call sites rebuild it.");
    (chat, parent)
}

/// A small picture as PNG bytes.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let shade = u8::try_from((x * 255) / width.max(1)).unwrap_or(u8::MAX);
            let lift = u8::try_from((y * 255) / height.max(1)).unwrap_or(u8::MAX);
            pixels.extend_from_slice(&[shade, lift, 160, 255]);
        }
    }
    let path = std::env::temp_dir().join(format!("archductor-wp10-{width}x{height}-{}.png", std::process::id()));
    rune::render::write_png(&path, width, height, &pixels).expect("a png");
    let bytes = std::fs::read(&path).expect("the png back");
    let _ = std::fs::remove_file(&path);
    bytes
}

/// Serve `bytes` for every picture of `daemon`'s chats, or a refusal for
/// index 2.
fn serve_pictures(daemon: &FakeDaemon, bytes: Vec<u8>) {
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    daemon.respond(move |request| {
        let ArchcarRequest::GetChatImage { thread_id, item_id, index } = request else {
            return None;
        };
        Some(ArchcarResponse::ChatImage {
            thread_id: *thread_id,
            item_id: item_id.clone(),
            index: *index,
            media_type: "image/png".to_owned(),
            data: if *index == 2 { "not base64!".to_owned() } else { data.clone() },
        })
    });
}

fn pictures() -> (FakeChat, String) {
    let chat = chat();
    chat.user("What does the dashboard look like?");
    let id = format!("item-{}", chat.len() + 1);
    let image = |bytes| ArchcarProjectionImage { media_type: "image/png".to_owned(), bytes };
    chat.push_item(ArchcarProjectionItem {
        title: "Read dashboard.png".to_owned(),
        images: vec![image(48_000), image(5 * 1024 * 1024), image(900)],
        ..item(&id, "file_card", "")
    });
    (chat, id)
}

fn start(daemon: &FakeDaemon, light: bool) -> Harness {
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    builder(light)
        .daemon(daemon.clone())
        .route(crate::state::Route::Workspace { name })
        .start()
}

#[test]
fn every_row_kind_and_state_renders_dark_and_light() {
    for (mode, light) in [("dark", false), ("light", true)] {
        let mut harness = open_in(&messages(), builder(light));
        assert!(harness.snapshot(&format!("chat-rows-messages-{mode}")).exists());

        let (chat, ids) = kinds();
        let mut harness = open_in(&chat, builder(light));
        assert!(harness.snapshot(&format!("chat-cards-closed-{mode}")).exists());
        for id in &ids {
            if harness.has(&keys::card_toggle(id)) {
                toggle(&mut harness, id);
            }
        }
        assert!(harness.snapshot(&format!("chat-cards-open-{mode}")).exists());

        let (chat, parent) = delegation(3);
        let mut harness = open_in(&chat, builder(light));
        assert!(harness.snapshot(&format!("chat-delegation-open-{mode}")).exists());
        toggle(&mut harness, &parent);
        assert!(harness.snapshot(&format!("chat-delegation-closed-{mode}")).exists());

        let (chat, id) = pictures();
        let daemon = chat.daemon();
        serve_pictures(&daemon, png(640, 360));
        let mut harness = start(&daemon, light);
        wait_for_pictures(&mut harness);
        assert!(harness.snapshot(&format!("chat-pictures-{mode}")).exists());
        harness.click(&keys::picture(&id, 0));
        assert!(harness.snapshot(&format!("chat-picture-viewer-{mode}")).exists());

        let chat = self::chat();
        chat.user("Show me everything markdown can do.");
        chat.agent(MARKDOWN);
        let mut harness = open_in(&chat, builder(light));
        assert!(harness.snapshot(&format!("chat-markdown-{mode}")).exists());
    }
}

/// Pictures decode off the UI thread; give them real time to.
fn wait_for_pictures(harness: &mut Harness) {
    for _ in 0..200 {
        harness.advance(0.06);
        if !harness.has_text(card_copy::IMAGE_LOADING) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn the_markdown_fixture_draws_every_construct() {
    let chat = chat();
    chat.user("Show me everything markdown can do.");
    chat.agent(MARKDOWN);
    let harness = open_in(&chat, builder(false));
    let tree = harness.dump_tree("chat-markdown");
    let texts = harness.texts().join("\n");
    for expected in [
        "Heading one",
        "Heading two",
        "Heading three",
        "bold",
        "struck",
        "First bullet",
        "Second step",
        "A task that is done",
        "A quoted line",
        "Column A",
        "inline_code()",
        "fn main()",
        "line one",
        "line two",
        "<b>not bold</b>",
        "A diagram of the queue",
    ] {
        assert!(texts.contains(expected), "missing {expected:?} in:\n{texts}");
    }
    let links: Vec<&str> = tree
        .walk()
        .filter(|node| node.role == "link")
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert!(links.contains(&"the runbook"), "{links:?}");
    assert!(links.iter().any(|link| link.contains("example.com/auto")), "{links:?}");
    // A task box cannot be ticked here, and says so.
    let boxes: Vec<_> = tree.walk().filter(|node| node.role == "check-box").collect();
    assert_eq!(boxes.len(), 2, "{boxes:?}");
    assert!(boxes.iter().all(|node| !node.can("click")), "{boxes:?}");

    // Rune's audit calls its own read-only task box an interactive
    // check-box that cannot be focused (CLEANUP.md), so the audit runs on
    // the fixture without the two task lines.
    let rest = MARKDOWN
        .lines()
        .filter(|line| !line.starts_with("- ["))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let chat = self::chat();
    chat.agent(&rest);
    open_in(&chat, builder(false)).assert_accessible();
}

#[test]
fn a_card_names_its_expander_says_its_status_and_keeps_the_readers_choice() {
    let (chat, ids) = kinds();
    let mut harness = open_in(&chat, builder(false));
    let tree = harness.dump_tree("chat-cards");
    let [tested, read, building, linted, ..] = ids.as_slice() else {
        panic!("the fixture has fewer cards than this test reads");
    };

    let expander = tree.find(&keys::card_toggle(tested)).expect("the expander");
    assert_eq!(expander.role, "button");
    assert_eq!(expander.name.as_deref(), Some("Ran cargo test -p payments"));
    assert!(expander.has_state("collapsed"), "{:?}", expander.states);
    assert!(!harness.has(&keys::card_body(tested)));

    // A card with nothing to open has no button at all.
    assert!(tree.find(&keys::card_toggle(read)).is_none());
    let rows: Vec<&str> = tree
        .walk()
        .filter(|node| node.role == "article")
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert!(rows.contains(&"Agent, read: retry.rs"), "{rows:?}");
    assert!(rows.contains(&"Agent, to-dos"), "{rows:?}");

    // Status is said in words, not only in colour.
    let said = |row: &str| {
        let row = tree.find(&keys::row(row)).expect("the row");
        row.walk()
            .filter(|node| node.role == "status")
            .filter_map(|node| node.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(said(building), [copy::RUNNING]);
    assert_eq!(said(linted), [copy::FAILED]);
    assert_eq!(said(tested), Vec::<String>::new());

    toggle(&mut harness, tested);
    assert!(harness.has(&keys::card_body(tested)));
    let tree = harness.tree();
    let expander = tree.find(&keys::card_toggle(tested)).expect("the expander");
    assert!(expander.has_state("expanded"), "{:?}", expander.states);
    let texts = harness.texts().join("\n");
    assert!(texts.contains("running 3 tests"), "{texts}");

    // The choice outlives a fresh read of the chat.
    chat.agent("Done.");
    harness.emit(chat.updated());
    harness.advance(0.3);
    assert!(harness.has(&keys::card_body(tested)));
    harness.assert_accessible();
}

#[test]
fn a_to_do_card_reads_as_a_list_with_each_items_state() {
    let (chat, ids) = kinds();
    let mut harness = open_in(&chat, builder(false));
    let todos = ids.get(7).expect("the to-do card");
    toggle(&mut harness, todos);
    let tree = harness.tree();
    let card = tree.find(&keys::row(todos)).expect("the to-do card");
    let items: Vec<&str> = card
        .walk()
        .filter(|node| node.role == "list-item")
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert_eq!(
        items,
        [
            "Done: Find where the timer is rebuilt",
            "In progress: Persist the next fire time",
            "Not started: Add a test for a deploy",
        ]
    );
    assert!(harness.has_text("1 of 3 done"));
}

#[test]
fn a_subagents_rows_show_fifty_at_a_time() {
    let (chat, parent) = delegation(70);
    let mut harness = open_in(&chat, builder(false));
    // Open without being asked, and named for the task.
    let tree = harness.tree();
    let expander = tree.find(&keys::card_toggle(&parent)).expect("the expander");
    assert_eq!(expander.name.as_deref(), Some("Subagent Audit the retry path"));
    assert!(expander.has_state("expanded"), "{:?}", expander.states);
    assert!(harness.has_text("70 actions"), "{:?}", harness.texts());

    let more = keys::earlier_actions(&parent);
    assert!(harness.has_text(&card_copy::show_earlier_actions(22)), "{:?}", harness.texts());
    assert!(!harness.has_text("rg -n step_1 crates/"));
    // The card is taller than the window and the list opens at its end.
    harness.wheel(&keys::scroll(THREAD), -100_000.0);
    harness.click(&more);
    assert!(!harness.has(&more), "all 72 rows are shown");
    // The report has lost its frame and its plumbing.
    assert!(harness.has_text("Findings"));
    let texts = harness.texts().join("\n");
    assert!(!texts.contains("agentId"), "{texts}");
    assert!(!texts.contains("hand-back"), "{texts}");
}

#[test]
fn the_line_beside_a_subagents_rows_closes_the_card() {
    let (chat, parent) = delegation(3);
    let mut harness = open_in(&chat, builder(false));
    let line = keys::nested_line(&parent);
    let [_, _, _, height] = harness.rect(&line).expect("the line");
    let [_, _, _, body] = harness.rect(&keys::card_body(&parent)).expect("the open card");
    assert!(height > 60.0 && height <= body, "as tall as the rows: {height} of {body}");
    harness.click(&line);
    assert!(!harness.has(&keys::card_body(&parent)));
    assert!(harness.has(&keys::card_toggle(&parent)), "the card itself stays");
}

#[test]
fn a_subagents_work_opens_in_a_tab_of_its_own() {
    let (chat, parent) = delegation(3);
    chat.agent("The audit is done.");
    let mut harness = open_in(&chat, builder(false));
    harness.click(&keys::open_in_tab(&parent));
    harness.settle();
    assert!(harness.has(&keys::subagent(&parent)), "{:?}", harness.keys());
    let texts = harness.texts().join("\n");
    assert!(texts.contains("rg -n step_2 crates/") && texts.contains("Findings"), "{texts}");
    assert!(!texts.contains("The audit is done."), "only the subagent's work: {texts}");
    let tree = harness.tree();
    let tab = tree.find_role("tab", "Subagent Audit the retry path").expect("the tab");
    assert!(tab.has_state("selected"), "{:?}", tab.states);
    harness.assert_accessible();
    assert!(harness.snapshot("chat-subagent-tab-dark").exists());

    // Closing the tab brings the chat back; the chat itself stays open.
    harness.click(&format!("chat-tab-subagent-close-{parent}"));
    harness.settle();
    assert!(!harness.has(&keys::subagent(&parent)));
    assert!(harness.texts().join("\n").contains("The audit is done."));

    let mut light = open_in(&chat, builder(true));
    light.click(&keys::open_in_tab(&parent));
    light.settle();
    assert!(light.snapshot("chat-subagent-tab-light").exists());
}

/// The timeline is not drawn behind a subagent's tab, so the tab has to draw
/// the viewer itself.
#[test]
fn a_picture_in_a_subagents_tab_opens_there_and_closes_with_escape() {
    let (chat, parent) = delegation(1);
    chat.push_item(ArchcarProjectionItem {
        title: "Read dashboard.png".to_owned(),
        parent_id: Some(parent.clone()),
        images: vec![ArchcarProjectionImage { media_type: "image/png".to_owned(), bytes: 900 }],
        ..item("nested-picture", "file_card", "")
    });
    let daemon = chat.daemon();
    serve_pictures(&daemon, png(640, 360));
    let mut harness = start(&daemon, false);
    harness.click(&keys::open_in_tab(&parent));
    harness.settle();
    wait_for_pictures(&mut harness);

    let key = keys::picture("nested-picture", 0);
    harness.click(&key);
    assert!(shown_large(&harness).is_some(), "{:?}", harness.keys());
    assert!(harness.has(&keys::subagent(&parent)), "the tab stays under it");
    harness.assert_accessible();
    harness.press(Key::Escape, Mods::NONE);
    assert_eq!(shown_large(&harness), None);
    assert_eq!(harness.focused(), Some(key), "back where it was opened");

    // Nothing is left open for the chat to show.
    harness.click(&format!("chat-tab-subagent-close-{parent}"));
    harness.settle();
    assert!(!harness.has(&keys::subagent(&parent)));
    assert_eq!(shown_large(&harness), None);
}

#[test]
fn a_subagent_whose_agent_died_is_not_said_to_be_working() {
    let chat = chat();
    let ready = Some((AgentSessionState::WaitingForInput, true));
    chat.set_session(ready);
    chat.push_item(ArchcarProjectionItem {
        title: "Agent Audit the retry path".to_owned(),
        status: "running".to_owned(),
        background_agent: true,
        background_task: Some(ArchcarBackgroundTask {
            id: "audit".to_owned(),
            started_at_ms: 0,
            session_id: Some(chat.session_id()),
        }),
        ..item("audit", "tool_card", BACKGROUND_AGENT_LAUNCH_BODY)
    });
    nested(&chat, "audit", "command_card", "rg -n retry crates/", "");
    nested(&chat, "audit", "nested_transcript_card", "", "Reading the timer first.");
    let shown = |chat: &FakeChat| {
        let mut harness = open_in(chat, builder(false));
        harness.click(&keys::open_in_tab("audit"));
        harness.settle();
        harness.texts().join("\n")
    };
    let texts = shown(&chat);
    assert!(texts.contains(BACKGROUND_AGENT_LAUNCH_BODY), "{texts}");

    chat.set_session_as(chat.session_id() + 1, ready);
    let texts = shown(&chat);
    assert!(texts.contains(card_copy::SUBAGENT_CUT_OFF), "{texts}");
    assert!(!texts.contains(BACKGROUND_AGENT_LAUNCH_BODY), "{texts}");

    // One that ended without a report was not cut off.
    chat.set_status("audit", "complete");
    let texts = shown(&chat);
    assert!(!texts.contains(card_copy::SUBAGENT_CUT_OFF), "{texts}");
}

#[test]
fn a_file_name_in_a_message_is_a_link_that_opens_the_file() {
    let chat = messages();
    let daemon = chat.daemon();
    daemon.respond(|request| {
        let ArchcarRequest::ListWorkspaceFiles { workspace } = request else {
            return None;
        };
        Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: false,
            files: vec!["docs/notes.md".to_owned(), "src/main.rs".to_owned()],
        })
    });
    let mut harness = start(&daemon, false);
    let tree = harness.dump_tree("chat-messages");
    let link = tree.find_role("link", "notes.md").expect("the file's link");
    assert!(link.can("focus") || link.has_state("focusable"), "{link:?}");
    // The reader's words are drawn without the braces.
    assert!(!harness.texts().join("\n").contains("{notes.md}"));

    harness.click_role("link", "notes.md");
    harness.settle();
    let open = |harness: &Harness| {
        let tabs = &harness.state().screens.workspace.file_tab;
        let tab = tabs.tab(fixtures::FIRST_WORKSPACE);
        tab.open.as_ref().map(|file| file.path.clone())
    };
    assert_eq!(open(&harness).as_deref(), Some("docs/notes.md"));

    // A saved attachment is opened where attachments are kept, unasked.
    // (The file took the chat's place, so this is a fresh window.)
    let mut harness = start(&daemon, false);
    harness.click_role("link", "deploy-log-1a2b3c4d.txt");
    harness.settle();
    let expected = format!(".context/archductor/{THREAD}/deploy-log-1a2b3c4d.txt");
    assert_eq!(open(&harness).as_deref(), Some(expected.as_str()));
}

#[test]
fn pictures_load_by_size_have_real_descriptions_and_enlarge() {
    let (chat, id) = pictures();
    let daemon = chat.daemon();
    serve_pictures(&daemon, png(640, 360));
    let mut harness = start(&daemon, false);
    wait_for_pictures(&mut harness);
    let asked: Vec<usize> = daemon
        .requests()
        .iter()
        .filter_map(|request| match request {
            ArchcarRequest::GetChatImage { index, .. } => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [0, 2], "the large picture waits to be asked for");

    let tree = harness.dump_tree("chat-pictures");
    // The picture is a button named by what it shows, then what a press does.
    let alt = "Image 1 of 3 from “Read dashboard.png”";
    let key = keys::picture(&id, 0);
    let picture = tree.find(&key).expect("the picture");
    assert_eq!(picture.role, "button");
    assert_eq!(picture.name, Some(card_copy::image_action(alt, card_copy::IMAGE_ENLARGE)));
    let thumb = picture.bounds;
    assert!(harness.has_text(&card_copy::show_image(5 * 1024 * 1024)), "{:?}", harness.texts());
    assert!(
        harness.texts().iter().any(|text| text.starts_with("This image could not be shown.")),
        "{:?}",
        harness.texts()
    );

    harness.click(&key);
    let large = shown_large(&harness).expect("the picture, large");
    assert_eq!(large.0, alt);
    assert!(large.1[2] > thumb[2], "{thumb:?} -> {:?}", large.1);
    assert!(!harness.has(&keys::viewer_part(THREAD, viewer::NEXT)), "it is the only one");
    harness.assert_accessible();
    harness.press(Key::Escape, Mods::NONE);
    assert_eq!(shown_large(&harness), None);
    assert_eq!(harness.focused(), Some(key), "back where it was opened");
}

/// The description and the bounds of the picture in the viewer.
fn shown_large(harness: &Harness) -> Option<(String, [f32; 4])> {
    let tree = harness.tree();
    let picture = tree.find(&keys::viewer_part(THREAD, viewer::PICTURE))?;
    Some((picture.name.clone()?, picture.bounds))
}

/// The arrows go through every picture of the chat and around its ends,
/// and the one on show can be copied and saved as the file it was.
#[test]
fn the_viewer_steps_through_the_chat_and_copies_and_saves() {
    let chat = chat();
    let image = || ArchcarProjectionImage { media_type: "image/jpeg".to_owned(), bytes: 900 };
    for (id, title, count) in [("item-1", "Read before.png", 1), ("item-2", "Read after.png", 2)] {
        chat.push_item(ArchcarProjectionItem {
            title: title.to_owned(),
            images: (0..count).map(|_| image()).collect(),
            ..item(id, "file_card", "")
        });
    }
    let daemon = chat.daemon();
    let bytes = png(320, 200);
    serve_pictures(&daemon, bytes.clone());
    let mut harness = start(&daemon, false);
    wait_for_pictures(&mut harness);
    harness.click(&keys::picture("item-1", 0));
    let mut seen = Vec::new();
    for _ in 0..3 {
        seen.push(shown_large(&harness).expect("a picture").0);
        harness.press(Key::Right, Mods::NONE);
    }
    let named = |place: &str, file: &str| format!("Image {place}from “Read {file}.png”");
    assert_eq!(seen, [named("", "before"), named("1 of 2 ", "after"), named("2 of 2 ", "after")]);
    assert_eq!(shown_large(&harness).expect("around the end").0, seen[0]);
    harness.press(Key::Left, Mods::NONE);
    assert_eq!(shown_large(&harness).expect("and back").0, seen[2]);
    harness.click(&keys::viewer_part(THREAD, viewer::PREVIOUS));
    assert_eq!(shown_large(&harness).expect("by the button").0, seen[1]);
    assert!(harness.snapshot("chat-picture-viewer-several-dark").exists());

    harness.click(&keys::viewer_part(THREAD, viewer::COPY));
    assert!(harness.runtime().take_copy_request().is_some(), "the picture is copied");

    harness.click(&keys::viewer_part(THREAD, viewer::SAVE));
    let path = std::path::PathBuf::from("/pictures/after.jpg");
    let runtime = harness.runtime();
    let name = runtime.file_dialog().and_then(|(_, options)| options.file_name.clone());
    assert_eq!(name.as_deref(), Some("image.jpg"));
    runtime.resolve_file_dialog(Some(path.clone())).expect("a place to save it");
    harness.advance(0.1);
    let host = harness.state().os.host.clone();
    assert_eq!(host.read_file(&path, u64::MAX), Ok(bytes));
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(card_copy::IMAGE_SAVED), "{toasts}");
}

#[test]
fn copying_across_rows_copies_what_they_say() {
    let chat = messages();
    let mut harness = open_in(&chat, builder(false));
    let rows = keys::rows(THREAD);
    harness.change_with(move |_: &mut AppState, tx: &mut Tx| tx.select_all_text(rows));
    harness.press(Key::Command('c'), Mods { cmd: true, ..Mods::NONE });
    let copied = harness.take_copied().expect("something was copied");
    let question = copied.find("Why does the retry queue stall").expect(&copied);
    let thought = copied.find("The queue drains on a timer").expect(&copied);
    let answer = copied.find("The timer is rebuilt on every deploy.").expect(&copied);
    assert!(question < thought && thought < answer, "{copied}");
    assert!(copied.contains("notes.md"), "{copied}");
    assert!(!copied.contains("**"), "{copied}");
}

/// The name of the element under `key`.
fn name_of(harness: &Harness, key: &str) -> Option<String> {
    harness.tree().find(key).and_then(|node| node.name.clone())
}

#[test]
fn code_changes_and_tables_in_an_answer_can_be_copied() {
    let chat = chat();
    chat.user("Compare them.");
    let table = "| Run | Time |\n| --- | ---: |\n| `cold` | 4 s |\n| warm | 1 s |";
    chat.agent(&format!(
        "Here:\n\n```sh\ncargo test\ncargo run\n```\n\n{table}\n\n```diff\n-old\n+new\n```\n\nDone."
    ));
    let mut harness = open_in(&chat, builder(false));
    let code = keys::copy("item-2", "code-0");
    harness.click(&code);
    let copied = harness.take_copied();
    assert_eq!(copied.as_deref().map(str::trim_end), Some("cargo test\ncargo run"));
    assert_eq!(name_of(&harness, &code).as_deref(), Some(copied_copy::COPIED));
    assert!(harness.snapshot("chat-copied-dark").exists());

    let grid = keys::copy("item-2", "table-2-0");
    assert!(harness.has(&grid), "{:?}", harness.keys());
    let tree = harness.tree();
    let cell = tree.walk().find(|node| node.name.as_deref() == Some("1 s")).unwrap();
    let [_, top, _, height] = cell.bounds;
    let [_, button, ..] = harness.rect(&grid).unwrap();
    assert!(top + height <= button, "the button hides nothing of the table");
    harness.click(&grid);
    assert_eq!(harness.take_copied().as_deref(), Some(table), "as it was written");
    // One check mark at a time: it says what is on the clipboard.
    assert_eq!(name_of(&harness, &grid).as_deref(), Some(copied_copy::COPIED));
    assert_eq!(name_of(&harness, &code).as_deref(), Some(copied_copy::COPY_CODE));

    harness.click(&keys::copy("item-2", "diff-0"));
    let copied = harness.take_copied();
    assert_eq!(copied.as_deref().map(str::trim_end), Some("-old\n+new"));
    harness.advance(3.0);
    assert_eq!(name_of(&harness, &grid).as_deref(), Some(copied_copy::COPY_TABLE));
    harness.assert_accessible();
}

#[test]
fn the_output_of_a_command_and_an_error_can_be_copied() {
    let chat = chat();
    chat.user("Fix it.");
    let command = card(&chat, "command_card", "cargo test", "\u{1b}[31mfailed\u{1b}[0m: 1 test", "failed");
    let title = "The provider stopped answering";
    let error = card(&chat, "error_card", title, "429 Too Many Requests", "failed");
    let mut harness = open_in(&chat, builder(false));
    harness.click(&keys::card_toggle(&command));
    harness.click(&keys::copy(&command, "output"));
    assert_eq!(harness.take_copied().as_deref(), Some("failed: 1 test"), "without colour codes");
    harness.click(&keys::card_toggle(&error));
    harness.click(&keys::copy(&error, "result"));
    let copied = harness.take_copied();
    assert_eq!(copied, Some(format!("{title}\n429 Too Many Requests")));
}

/// File chips (WP-30A sweep): a name that no file in the workspace has
/// opens nothing and says so.
#[test]
fn a_file_name_nothing_in_the_workspace_has_says_so() {
    let chat = messages();
    let daemon = chat.daemon();
    daemon.respond(|request| {
        let ArchcarRequest::ListWorkspaceFiles { workspace } = request else {
            return None;
        };
        Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: false,
            files: vec!["src/main.rs".to_owned()],
        })
    });
    let mut harness = start(&daemon, false);
    harness.click_role("link", "notes.md");
    harness.settle();
    let tabs = &harness.state().screens.workspace.file_tab;
    assert!(tabs.tab(fixtures::FIRST_WORKSPACE).open.is_none());
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(&card_copy::file_not_found("notes.md")), "{toasts}");
}

/// A link to a pull request of one of the workspaces says how it is doing.
#[test]
fn a_link_to_a_known_pull_request_is_a_pill_with_its_standing() {
    let chat = chat();
    chat.user("Which are left?");
    chat.agent(
        "[The log change](https://example.invalid/pull/311) fails, \
         [the sync fix](https://example.invalid/pull/318) is ready, \
         [the experiment](https://example.invalid/pull/290) is in. \
         [Another one](https://example.invalid/pull/9) is not ours.",
    );
    let mut harness = open_in(&chat, builder(false));
    let known = harness.state().inventory.pull_requests();
    let help = |number: i64| links::help(&format!("https://example.invalid/pull/{number}"), known);
    assert_eq!(help(311).as_deref(), Some("#311 \u{b7} checks failed"));
    assert_eq!(help(318).as_deref(), Some("#318 \u{b7} checks passed"));
    assert_eq!(help(290).as_deref(), Some("#290 \u{b7} merged"));
    assert_eq!(help(9), None);
    let tree = harness.tree();
    let shown = tree.walk().filter(|node| node.role == "link").count();
    assert_eq!(shown, 4, "a pill is still a link");
    assert!(harness.snapshot("chat-pull-request-links-dark").exists());
}

/// A message sent while the agent works is faded until the agent has read
/// it, and says so to a screen reader.
#[test]
fn a_message_the_agent_has_not_read_is_faded_until_it_has() {
    let send = |unread| {
        let chat = chat();
        chat.user("Fix the retry timer.");
        card(&chat, "command_card", "cargo test -p payments", "", "running");
        chat.push_item(ArchcarProjectionItem {
            unread,
            ..item("late", "user_chat", "And add a test for a deploy.")
        });
        chat.set_session(Some((AgentSessionState::Running, false)));
        chat
    };
    let said = |harness: &Harness| {
        let tree = harness.tree();
        let rows = tree.walk().filter(|node| node.role == "article");
        rows.filter_map(|row| row.name.clone())
            .filter(|name| name.contains(copy::UNREAD))
            .collect::<Vec<_>>()
    };
    let mut harness = open_in(&send(true), builder(false));
    let unread = said(&harness);
    assert_eq!(unread.len(), 1, "{unread:?}");
    assert!(unread[0].contains("And add a test for a deploy."), "{unread:?}");
    harness.assert_accessible();
    assert!(harness.snapshot("chat-message-unread-dark").exists());
    let harness = open_in(&send(false), builder(false));
    assert_eq!(said(&harness), Vec::<String>::new());
}
