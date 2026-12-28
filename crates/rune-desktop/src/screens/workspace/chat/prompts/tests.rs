//! Permissions, questions and plans, driven through the harness.

mod parity;

use archductor_core::archcar::harness_contract::{
    InteractionAnswer, ProviderInteractionKind, ProviderInteractionResolution,
};
use archductor_core::archcar::protocol::ArchcarEvent;
use archductor_core::provider_interactions::ProviderInteractionRecord;
use rune::{Key, Mods};

use super::super::keys;
use super::super::tests::{THREAD, open};
use super::wizard::Wizard;
use crate::commands::{self, CommandId};
use crate::strings::prompts as copy;
use crate::testing::chat::{FakeChat, interaction, question};
use crate::testing::{Harness, fixtures};

const WORKSPACE: &str = fixtures::FIRST_WORKSPACE;

fn chat() -> FakeChat {
    FakeChat::conversation(WORKSPACE, THREAD, 2)
}

fn permission(id: &str) -> ProviderInteractionRecord {
    interaction(
        id,
        WORKSPACE,
        THREAD,
        ProviderInteractionKind::Permission,
        "Run a shell command",
        "cargo test -p payments --lib retry::\nin crates/payments",
    )
}

fn questions(id: &str) -> ProviderInteractionRecord {
    let mut own = question("store", "Where should the next fire time be kept?", &["Database", "File"]);
    own.allow_other = true;
    let mut several = question("tests", "Which tests should cover it?", &["Unit", "Integration", "Soak"]);
    several.multi_select = true;
    ProviderInteractionRecord {
        questions: vec![
            question("scope", "How far should the fix go?", &["Just the timer", "The whole queue"]),
            own,
            several,
        ],
        ..interaction(
            id,
            WORKSPACE,
            THREAD,
            ProviderInteractionKind::UserQuestion,
            "A few choices before I start",
            "",
        )
    }
}

fn plan(id: &str) -> ProviderInteractionRecord {
    ProviderInteractionRecord {
        plan_path: Some(".context/plans/retry-timer.md".to_owned()),
        ..interaction(
            id,
            WORKSPACE,
            THREAD,
            ProviderInteractionKind::PlanApproval,
            "Plan",
            "# Persist the retry timer\n\n1. Store the next fire time in `retry_state`.\n2. Read it back on start.\n3. Add a test that restarts mid-interval.\n\nNo migration is needed: the table already exists.",
        )
    }
}

/// Open the chat with `record` already waiting.
fn asked(record: ProviderInteractionRecord) -> (FakeChat, Harness) {
    let chat = chat();
    let _ = chat.ask(record);
    let harness = open(&chat);
    (chat, harness)
}

/// Let the grace after a prompt takes focus pass.
fn arm(harness: &mut Harness) {
    harness.advance(1.0);
}

fn key(harness: &mut Harness, text: &str) {
    harness.press(Key::Text(text.to_owned()), Mods::default());
}

fn resolved(chat: &FakeChat, harness: &mut Harness, record: &ProviderInteractionRecord) {
    let _ = chat;
    harness.emit(ArchcarEvent::ProviderInteractionResolved {
        interaction: record.clone(),
    });
}

#[test]
fn renders_each_prompt_kind_dark_and_light() {
    for (mode, light) in [("dark", false), ("light", true)] {
        let start = |record: ProviderInteractionRecord| {
            let chat = chat();
            let _ = chat.ask(record);
            let builder = if light {
                Harness::builder().light()
            } else {
                Harness::builder()
            };
            let name = WORKSPACE.to_owned();
            builder
                .daemon(chat.daemon())
                .route(crate::state::Route::Workspace { name })
                .start()
        };
        let mut harness = start(permission("ask-1"));
        assert!(harness.has(&keys::prompt(THREAD)), "{:?}", harness.keys());
        assert!(harness.snapshot(&format!("prompt-permission-{mode}")).exists());

        let mut harness = start(questions("ask-2"));
        arm(&mut harness);
        key(&mut harness, "1");
        harness.press(Key::Enter, Mods::default());
        key(&mut harness, "2");
        assert!(harness.has_text(&copy::question_count(1, 3)), "{:?}", harness.texts());
        assert!(harness.snapshot(&format!("prompt-question-{mode}")).exists());

        let mut harness = start(plan("ask-3"));
        assert!(harness.has(&keys::plan(THREAD)), "{:?}", harness.keys());
        assert!(harness.snapshot(&format!("prompt-plan-{mode}")).exists());
    }
}

#[test]
fn a_prompt_takes_focus_and_is_announced_when_it_appears() {
    let chat = chat();
    let mut harness = open(&chat);
    assert!(!harness.has(&keys::prompt(THREAD)));
    let _ = harness.announcements();

    harness.emit(chat.ask(permission("ask-1")));
    let tree = harness.dump_tree("prompt-permission");
    let banner = tree.find(&keys::prompt(THREAD)).expect("the banner");
    assert_eq!(banner.role, "alert-dialog");
    assert!(banner.names().iter().any(|name| name.contains(copy::PERMISSION)));
    assert_eq!(harness.focused().as_deref(), Some(keys::prompt(THREAD).as_str()));
    let said = harness.announcements();
    assert!(
        said.iter().any(|line| line.contains("needs your permission") && line.contains("Run a shell command")),
        "{said:?}"
    );
    harness.assert_accessible();
}

#[test]
fn a_permission_is_answered_by_keyboard() {
    let record = permission("ask-1");
    let (chat, mut harness) = asked(record.clone());
    arm(&mut harness);
    key(&mut harness, "2");
    assert_eq!(
        chat.answers(),
        [("ask-1".to_owned(), ProviderInteractionResolution::ApproveForSession)]
    );
    resolved(&chat, &mut harness, &record);
    assert!(!harness.has(&keys::prompt(THREAD)), "the answered ask leaves the screen");
}

#[test]
fn a_key_already_on_its_way_does_not_answer_a_prompt_nobody_has_read() {
    let (chat, mut harness) = asked(permission("ask-1"));
    harness.change(|state| {
        let chat = state.screens.workspace.chat.chats.get_mut(&THREAD).unwrap();
        chat.prompt.armed = false;
    });
    key(&mut harness, "1");
    assert_eq!(chat.answers(), Vec::new());
    arm(&mut harness);
    harness.change(|state| {
        let chat = state.screens.workspace.chat.chats.get_mut(&THREAD).unwrap();
        chat.prompt.armed = true;
    });
    key(&mut harness, "3");
    assert_eq!(
        chat.answers(),
        [("ask-1".to_owned(), ProviderInteractionResolution::Deny { reason: None })]
    );
}

#[test]
fn the_grace_ends_by_itself() {
    let (_chat, mut harness) = asked(permission("ask-1"));
    arm(&mut harness);
    let chats = &harness.state().screens.workspace.chat;
    assert!(chats.chat(THREAD).unwrap().prompt.armed);
}

#[test]
fn permission_buttons_answer_too() {
    let (chat, mut harness) = asked(permission("ask-1"));
    harness.click(&format!("chat-prompt-{THREAD}-allow"));
    assert_eq!(
        chat.answers(),
        [("ask-1".to_owned(), ProviderInteractionResolution::Approve)]
    );
    // The answer is on its way: a second press answers nothing.
    assert!(harness.has(&format!("chat-prompt-{THREAD}-sending")) || !harness.has(&keys::prompt(THREAD)));
}

#[test]
fn return_on_the_back_arrow_goes_back() {
    let (_, mut harness) = asked(questions("ask-back"));
    arm(&mut harness);
    key(&mut harness, "2");
    harness.press(Key::Enter, Mods::default());
    assert!(harness.has_text(&copy::question_count(1, 3)));
    harness.focus(&keys::prompt_previous(THREAD));
    harness.press(Key::Enter, Mods::default());
    assert!(harness.has_text(&copy::question_count(0, 3)));
}

#[test]
fn the_wizard_is_walked_by_keyboard_and_sends_one_answer() {
    let record = questions("ask-2");
    let (chat, mut harness) = asked(record);
    arm(&mut harness);
    let tree = harness.dump_tree("prompt-question");
    assert!(tree.find_role("button", &copy::option(0, "Just the timer")).is_some());

    // Question one: pick, then on.
    key(&mut harness, "2");
    harness.press(Key::Enter, Mods::default());
    assert!(harness.has_text(&copy::question_count(1, 3)));

    // Question two takes the reader's own answer; its field has a name.
    let tree = harness.tree();
    let field = tree.find(&keys::prompt_other(THREAD)).expect("the field");
    assert!(
        field.names().contains(&copy::OTHER_LABEL),
        "the free-text field is labelled"
    );
    harness.type_into(&keys::prompt_other(THREAD), "Redis");
    harness.press(Key::Enter, Mods::default());
    assert!(harness.has_text(&copy::question_count(2, 3)));

    // Return in the field handed the keyboard back to the banner, so the
    // arrows page and the numbers pick.
    assert_eq!(harness.focused().as_deref(), Some(keys::prompt(THREAD).as_str()));
    harness.press(Key::Left, Mods::default());
    assert!(harness.has_text(&copy::question_count(1, 3)));
    harness.press(Key::Right, Mods::default());

    // Question three takes several.
    key(&mut harness, "1");
    key(&mut harness, "3");
    assert!(chat.answers().is_empty(), "nothing is sent until the end");
    harness.press(Key::Enter, Mods::default());

    let answer = |id: &str, values: &[&str]| InteractionAnswer {
        question_id: id.to_owned(),
        values: values.iter().map(|value| (*value).to_owned()).collect(),
    };
    assert_eq!(
        chat.answers(),
        [(
            "ask-2".to_owned(),
            ProviderInteractionResolution::Answer {
                answers: vec![
                    answer("scope", &["The whole queue"]),
                    answer("store", &["Redis"]),
                    answer("tests", &["Unit", "Soak"]),
                ],
            }
        )]
    );
    harness.assert_accessible();
}

#[test]
fn submitting_with_a_gap_goes_to_the_gap() {
    let record = questions("ask-2");
    let all = record.questions.clone();
    let mut wizard = Wizard::new(all.len());
    // Answer one and three, skipping two with the arrows.
    wizard.toggle(&all, 0);
    wizard.go(&all, true);
    wizard.go(&all, true);
    wizard.toggle(&all, 1);
    assert!(wizard.is_last(&all));
    assert_eq!(wizard.first_gap(&all), Some(1));
    assert_eq!(wizard.advance(&all), None);
    assert_eq!(wizard.index(&all), 1, "moved to the unanswered question");
    wizard.toggle(&all, 1);
    wizard.go(&all, true);
    let answers = wizard.advance(&all).expect("every question is answered");
    assert_eq!(answers.len(), 3);
    assert_eq!(answers[1].values, ["File"]);
}

#[test]
fn one_answer_swaps_and_several_add() {
    let all = questions("ask-2").questions;
    let mut wizard = Wizard::new(all.len());
    wizard.toggle(&all, 0);
    wizard.toggle(&all, 1);
    assert_eq!(wizard.values(&all, 0), ["The whole queue"]);
    wizard.toggle(&all, 1);
    assert!(wizard.values(&all, 0).is_empty(), "picking it again lets go");
    wizard.toggle(&all, 9);
    assert!(wizard.values(&all, 0).is_empty(), "no such option");
    wizard.go(&all, true);
    wizard.go(&all, true);
    wizard.toggle(&all, 2);
    wizard.toggle(&all, 0);
    assert_eq!(wizard.values(&all, 2), ["Unit", "Soak"]);
}

#[test]
fn a_plan_is_approved_from_its_card_and_from_the_keyboard() {
    let record = plan("ask-3");
    let (chat, mut harness) = asked(record.clone());
    let tree = harness.dump_tree("prompt-plan");
    let card = tree.find(&keys::plan(THREAD)).expect("the plan card");
    assert_eq!(card.role, "region");
    assert!(harness.has_text(".context/plans/retry-timer.md"));
    assert!(!harness.has(&keys::prompt(THREAD)), "a plan is not a banner");
    harness.assert_accessible();

    harness.click(&format!("chat-plan-{THREAD}-approve"));
    assert_eq!(
        chat.answers(),
        [("ask-3".to_owned(), ProviderInteractionResolution::Approve)]
    );
    resolved(&chat, &mut harness, &record);
    assert!(!harness.has(&keys::plan(THREAD)));

    // And by the command, which is what the shortcut runs.
    let record = plan("ask-4");
    harness.emit(chat.ask(record));
    assert!(harness.has(&keys::plan(THREAD)));
    harness.change_with(|app, tx| {
        assert!(commands::invoke(app, tx, CommandId::ApprovePlan));
    });
    assert_eq!(chat.answers().len(), 2);
    assert_eq!(chat.answers()[1].0, "ask-4");
}

#[test]
fn approve_plan_has_nothing_to_do_without_a_plan() {
    let chat = chat();
    let mut harness = open(&chat);
    harness.change_with(|app, tx| {
        assert!(!commands::invoke(app, tx, CommandId::ApprovePlan));
    });
}

#[test]
fn open_plan_opens_the_plan_file() {
    let (_chat, mut harness) = asked(plan("ask-3"));
    harness.click(&format!("chat-plan-{THREAD}-open"));
    let tab = harness.state().screens.workspace.file_tab.tab(WORKSPACE);
    let open = tab.open.as_ref().expect("a file is open");
    assert_eq!(open.path, ".context/plans/retry-timer.md");
}

#[test]
fn an_answer_the_daemon_refuses_says_so_and_can_be_sent_again() {
    let (chat, mut harness) = asked(permission("ask-1"));
    chat.refuse_answers("the agent session has ended");
    harness.click(&format!("chat-prompt-{THREAD}-deny"));
    assert_eq!(chat.answers(), Vec::new());
    let error = format!("chat-prompt-{THREAD}-error");
    let tree = harness.tree();
    assert_eq!(tree.find(&error).expect("the reason").role, "alert");
    assert!(harness.has_text(&copy::failed("the agent session has ended")), "{:?}", harness.texts());
    // The buttons work again.
    let chats = &harness.state().screens.workspace.chat;
    assert!(chats.chat(THREAD).unwrap().prompt.sending.is_none());
}

#[test]
fn asks_queue_behind_the_one_on_show() {
    let chat = chat();
    let _ = chat.ask(permission("ask-1"));
    let _ = chat.ask(permission("ask-2"));
    let mut harness = open(&chat);
    assert!(harness.has_text(&copy::queued(1)), "{:?}", harness.texts());
    arm(&mut harness);
    key(&mut harness, "1");
    assert_eq!(chat.answers().len(), 1);
    assert_eq!(chat.answers()[0].0, "ask-1");
}

/// Interactions, plan approval (WP-30A sweep): the answer a plan was lifted
/// from is not shown twice. It is out of the list while the card is up and
/// back in it once the plan is answered.
#[test]
fn the_answer_a_plan_came_from_is_hidden_while_its_card_is_up() {
    let record = plan("ask-3");
    let chat = chat();
    chat.agent(&record.detail);
    let source = keys::row(&format!("item-{}", chat.len()));
    let _ = chat.ask(record.clone());
    let mut harness = open(&chat);
    assert!(harness.has(&keys::plan(THREAD)), "{:?}", harness.keys());
    assert!(!harness.has(&source), "the plan is on show once, in its card");

    harness.click(&format!("chat-plan-{THREAD}-approve"));
    resolved(&chat, &mut harness, &record);
    harness.emit(chat.updated());
    harness.advance(0.5);
    assert!(!harness.has(&keys::plan(THREAD)));
    assert!(harness.has(&source), "{:?}", harness.keys());
}

/// The message field, which has the keyboard whenever a button in the chat
/// that had it goes away.
fn message_field() -> String {
    crate::screens::workspace::composer::keys::input(THREAD)
}

#[test]
fn an_answered_permission_gives_the_keyboard_to_the_message_field() {
    let record = permission("ask-1");
    let (chat, mut harness) = asked(record.clone());
    harness.click(&format!("chat-prompt-{THREAD}-allow"));
    resolved(&chat, &mut harness, &record);
    assert!(!harness.has(&keys::prompt(THREAD)));
    assert_eq!(harness.focused(), Some(message_field()));
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(chat.answers().len(), 1);
}

#[test]
fn answered_questions_give_the_keyboard_to_the_message_field() {
    let record = ProviderInteractionRecord {
        questions: vec![question("scope", "How far?", &["The timer", "The queue"])],
        ..questions("ask-2")
    };
    let (chat, mut harness) = asked(record.clone());
    harness.click(&format!("chat-prompt-{THREAD}-option-0"));
    harness.click(&format!("chat-prompt-{THREAD}-advance"));
    assert_eq!(chat.answers().len(), 1);
    resolved(&chat, &mut harness, &record);
    assert!(!harness.has(&keys::prompt(THREAD)));
    assert_eq!(harness.focused(), Some(message_field()));
}

#[test]
fn a_button_switched_off_while_questions_wait_leaves_the_keyboard_with_them() {
    let (_, mut harness) = asked(questions("ask-3"));
    let next = format!("chat-prompt-{THREAD}-next");
    harness.click(&next);
    harness.click(&next);
    assert!(harness.has_text(&copy::question_count(2, 3)));
    assert_eq!(harness.focused(), Some(keys::prompt(THREAD)));
}

#[test]
fn an_approved_plan_gives_the_keyboard_to_the_message_field() {
    let record = plan("ask-4");
    let (chat, mut harness) = asked(record.clone());
    harness.click(&format!("chat-plan-{THREAD}-approve"));
    assert_eq!(chat.answers().len(), 1);
    resolved(&chat, &mut harness, &record);
    assert!(!harness.has(&keys::plan(THREAD)));
    assert_eq!(harness.focused(), Some(message_field()));
}

fn is_folded(harness: &Harness) -> bool {
    let tree = harness.tree();
    let button = tree.find(&keys::prompt_fold(THREAD)).expect("the fold button");
    button.has_state("collapsed")
}

#[test]
fn return_on_the_fold_button_folds_and_never_sends_the_answers() {
    // The last question, answered: Return anywhere else would send.
    let record = ProviderInteractionRecord {
        questions: vec![question("scope", "How far?", &["The timer", "The queue"])],
        ..questions("ask-2")
    };
    let (chat, mut harness) = asked(record);
    arm(&mut harness);
    key(&mut harness, "1");
    harness.focus(&keys::prompt_fold(THREAD));
    harness.press(Key::Enter, Mods::default());
    assert_eq!(chat.answers(), []);
    assert!(is_folded(&harness));
    harness.press(Key::Enter, Mods::default());
    assert!(!is_folded(&harness), "and Return opens it again");
    assert_eq!(chat.answers(), []);
}

#[test]
fn escape_in_the_readers_own_answer_folds_and_keeps_the_words() {
    let (_, mut harness) = asked(questions("ask-2"));
    arm(&mut harness);
    key(&mut harness, "1");
    harness.press(Key::Enter, Mods::default());
    harness.type_into(&keys::prompt_other(THREAD), "In the settings table");
    harness.press(Key::Escape, Mods::default());
    assert!(is_folded(&harness));
    assert_eq!(harness.focused(), Some(keys::prompt(THREAD)));
    harness.press(Key::Escape, Mods::default());
    assert!(!is_folded(&harness));
    let prompt = &harness.state().screens.workspace.chat.chat(THREAD).unwrap().prompt;
    assert_eq!(prompt.wizard.other[1].text, "In the settings table");
}

#[test]
fn a_question_folds_to_one_line_and_keeps_what_was_picked() {
    let (chat, mut harness) = asked(questions("ask-2"));
    arm(&mut harness);
    key(&mut harness, "2");
    let open = harness.rect(&keys::prompt(THREAD)).expect("the banner");
    harness.press(Key::Escape, Mods::default());
    let folded = harness.rect(&keys::prompt(THREAD)).expect("the banner stays");
    assert!(folded[3] < open[3] / 2.0, "{folded:?} makes room for the chat, from {open:?}");
    assert!(harness.has_text("A few choices before I start"), "it still says what is asked");
    assert!(harness.snapshot("prompt-question-folded-dark").exists());
    harness.assert_accessible();

    // Nothing answers what cannot be read, and the keyboard is still there.
    key(&mut harness, "1");
    harness.press(Key::Enter, Mods::default());
    assert!(harness.has_text(&copy::question_count(0, 3)), "Return only opened it");
    assert_eq!(chat.answers(), []);
    let prompt = &harness.state().screens.workspace.chat.chat(THREAD).unwrap().prompt;
    let all = questions("ask-2").questions;
    assert_eq!(prompt.wizard.values(&all, 0), ["The whole queue"]);
}

#[test]
fn the_fold_button_folds_and_the_next_ask_is_open() {
    let chat = chat();
    let record = permission("ask-1");
    let _ = chat.ask(record.clone());
    let mut harness = open(&chat);
    arm(&mut harness);
    let allow = format!("chat-prompt-{THREAD}-allow");
    harness.click(&keys::prompt_fold(THREAD));
    assert!(!harness.has(&allow));
    key(&mut harness, "1");
    assert!(chat.answers().is_empty(), "a folded permission is not given by a key");
    harness.click(&keys::prompt_fold(THREAD));
    assert!(harness.has(&allow));
    harness.click(&keys::prompt_fold(THREAD));
    // Answered elsewhere, such as on a phone, while it is folded here.
    harness.change(|app| {
        let answer = super::Msg::Resolve {
            thread_id: THREAD,
            interaction: "ask-1".to_owned(),
            resolution: ProviderInteractionResolution::Approve,
        };
        super::update(app, answer);
    });
    resolved(&chat, &mut harness, &record);
    harness.emit(chat.ask(permission("ask-2")));
    assert!(harness.has(&allow), "the next ask is read before anything else");
}

#[test]
fn numbers_at_an_ask_never_start_a_message() {
    let (_chat, mut harness) = asked(permission("ask-1"));
    arm(&mut harness);
    key(&mut harness, "7");
    let tree = harness.tree();
    let field = tree.find(&format!("composer-input-{THREAD}")).expect("the message field");
    assert_eq!(field.value.as_deref().unwrap_or_default(), "");
}
