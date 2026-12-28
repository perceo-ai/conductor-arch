//! The palette, driven through the harness the way a person drives it.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{Key, Mods};

use super::{INPUT, LIST, Model, Target, option_key};
use crate::commands::CommandId;
use crate::screens::settings::Section;
use crate::state::Route;
use crate::strings::{commands, palette as copy};
use crate::testing::chat::FakeChat;
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::update::Msg;

const PRIMARY: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};

fn open() -> Harness {
    let mut harness = Harness::new();
    harness.press(Key::Command('k'), PRIMARY);
    assert!(harness.state().shell.palette.open);
    harness
}

fn type_text(harness: &mut Harness, text: &str) {
    harness.press(Key::Text(text.to_owned()), Mods::NONE);
}

fn titles(harness: &Harness) -> Vec<String> {
    Model::build(harness.state())
        .entries
        .into_iter()
        .map(|entry| entry.title)
        .collect()
}

#[test]
fn renders_dark_and_light() {
    let mut dark = open();
    type_text(&mut dark, "pay");
    assert!(dark.snapshot("palette-dark").exists());
    let mut light = Harness::builder().light().start();
    light.press(Key::Command('k'), PRIMARY);
    assert!(light.snapshot("palette-light").exists());
}

#[test]
fn either_shortcut_opens_it_and_the_same_shortcut_closes_it() {
    let mut harness = Harness::new();
    harness.press(Key::Command('p'), PRIMARY);
    assert!(harness.state().shell.palette.open);
    harness.press(Key::Command('k'), PRIMARY);
    assert!(!harness.state().shell.palette.open);
    harness.press(Key::Command('k'), PRIMARY);
    harness.press(Key::Escape, Mods::NONE);
    assert!(!harness.state().shell.palette.open);
}

#[test]
fn typing_filters_and_enter_runs_the_command() {
    let mut harness = open();
    type_text(&mut harness, "keyboard");
    assert_eq!(
        titles(&harness).first().map(String::as_str),
        Some(commands::SHOW_SHORTCUTS)
    );
    harness.press(Key::Enter, Mods::NONE);
    assert!(!harness.state().shell.palette.open, "running closes it");
    assert!(harness.state().shell.shortcuts.open, "the command ran");
}

#[test]
fn arrows_move_the_highlight_and_typing_puts_it_back_on_the_best_match() {
    let mut harness = open();
    type_text(&mut harness, "go to");
    let listed = titles(&harness);
    assert!(listed.len() > 2, "{listed:?}");
    harness.press(Key::Down, Mods::NONE);
    harness.press(Key::Down, Mods::NONE);
    assert_eq!(Model::build(harness.state()).cursor, 2);
    harness.press(Key::Up, Mods::NONE);
    assert_eq!(Model::build(harness.state()).cursor, 1);
    type_text(&mut harness, " h");
    assert_eq!(Model::build(harness.state()).cursor, 0);
    assert_eq!(
        titles(&harness).first().map(String::as_str),
        Some(commands::GO_TO_HISTORY)
    );
    harness.press(Key::Up, Mods::NONE);
    let model = Model::build(harness.state());
    assert_eq!(
        model.cursor,
        model.entries.len() - 1,
        "up from the top wraps"
    );
    harness.press(Key::Down, Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(*harness.state().nav.current(), Route::History);
}

#[test]
fn lists_workspaces_and_archductors_but_never_archived_ones() {
    let mut harness = open();
    type_text(&mut harness, "sidebar pol");
    let model = Model::build(harness.state());
    let first = model.entries.first().unwrap();
    assert_eq!(first.target, Target::Workspace("sidebar-polish".to_owned()));
    assert_eq!(first.hint, "conductor");
    harness.click(&option_key(0));
    assert_eq!(harness.state().nav.workspace(), Some("sidebar-polish"));

    harness.press(Key::Command('k'), PRIMARY);
    type_text(&mut harness, "shelved");
    assert!(titles(&harness).is_empty(), "archived workspaces stay out");
    assert!(harness.has_text(copy::NO_MATCHES));
    harness.assert_accessible();
    harness.press(Key::Escape, Mods::NONE);

    harness.press(Key::Command('k'), PRIMARY);
    type_text(&mut harness, "night");
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(*harness.state().nav.current(), Route::Archductor { id: 2 });
}

#[test]
fn offers_only_what_can_run_now() {
    let mut harness = open();
    let has = |harness: &Harness, id| {
        Model::build(harness.state())
            .entries
            .iter()
            .any(|entry| entry.target == Target::Command(id))
    };
    assert!(!has(&harness, CommandId::OpenPalette));
    assert!(
        !has(&harness, CommandId::FilterSidebar),
        "the search does not offer to open itself"
    );
    assert!(!has(&harness, CommandId::MergePullRequest), "no workspace");
    assert!(
        !has(&harness, CommandId::NavigateBack),
        "nowhere to go back"
    );
    harness.press(Key::Escape, Mods::NONE);
    harness.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: "daemon-logs".to_owned(),
    }));
    harness.press(Key::Command('k'), PRIMARY);
    assert!(has(&harness, CommandId::MergePullRequest));
    assert!(has(&harness, CommandId::NavigateBack));
    assert!(!has(&harness, CommandId::CreatePullRequest), "it has one");
}

#[test]
fn what_was_run_is_listed_first_next_time() {
    let mut harness = open();
    type_text(&mut harness, "go to ach");
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(*harness.state().nav.current(), Route::Achievements);
    harness.press(Key::Command('k'), PRIMARY);
    let model = Model::build(harness.state());
    let first = model.entries.first().unwrap();
    assert_eq!(first.target, Target::Command(CommandId::GoToAchievements));
    assert!(first.recent);
    assert_eq!(harness.state().shell.palette.query.text, "");
}

#[test]
fn is_a_dialog_with_a_combobox_that_announces_the_active_option() {
    let mut harness = open();
    type_text(&mut harness, "pay");
    harness.press(Key::Down, Mods::NONE);
    let tree = harness.dump_tree("palette");
    let dialog = tree.find_role("dialog", copy::TITLE).unwrap();
    let input = dialog.find(INPUT).unwrap();
    // What the platform calls a combobox with a text field in it.
    assert_eq!(input.role, "editable-combo-box");
    assert_eq!(input.name.as_deref(), Some(copy::INPUT_LABEL));
    assert_eq!(input.value.as_deref(), Some("pay"));
    assert!(input.has_state("focused"), "{input:?}");
    let list = dialog.find(LIST).unwrap();
    assert_eq!(list.role, "list-box");
    assert_eq!(list.name.as_deref(), Some(copy::RESULTS));
    let options: Vec<_> = list
        .walk()
        .filter(|node| node.role == "list-box-option")
        .collect();
    assert_eq!(options.len(), titles(&harness).len());
    let selected: Vec<_> = options
        .iter()
        .filter(|node| node.has_state("selected"))
        .collect();
    assert_eq!(selected.len(), 1, "exactly one option is active");
    assert_eq!(selected[0].key.as_deref(), Some(option_key(1).as_str()));
    let named = copy::option("Payments Retry", "conductor");
    assert!(
        options
            .iter()
            .any(|node| node.name.as_deref() == Some(&named)),
        "{:?}",
        list.names()
    );
    assert!(
        tree.find(&format!("workspace-{}", fixtures::FIRST_WORKSPACE))
            .is_none(),
        "the window behind a modal is out of reach"
    );
    harness.assert_accessible();
}

const RETRY: &str = "src/payments/retry.rs";

/// A window on the first workspace, whose daemon lists three files.
fn on_a_workspace_with_files() -> Harness {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::ListWorkspaceFiles { workspace } => Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: false,
            files: vec![
                "README.md".to_owned(),
                RETRY.to_owned(),
                "src/lib.rs".to_owned(),
            ],
        }),
        _ => None,
    });
    Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned(),
        })
        .start()
}

#[test]
fn a_file_of_the_workspace_on_screen_is_found_and_opens_in_its_file_tab() {
    let mut harness = on_a_workspace_with_files();
    harness.press(Key::Command('p'), PRIMARY);
    assert!(
        !titles(&harness).iter().any(|title| title == RETRY),
        "files are listed only once something is typed"
    );
    type_text(&mut harness, "retry.rs");
    let model = Model::build(harness.state());
    let first = model.entries.first().unwrap();
    assert_eq!(
        first.target,
        Target::File {
            workspace: fixtures::FIRST_WORKSPACE.to_owned(),
            path: RETRY.to_owned(),
        }
    );
    assert_eq!(first.hint, copy::FILE);
    harness.assert_accessible();

    harness.press(Key::Enter, Mods::NONE);
    assert!(!harness.state().shell.palette.open);
    let tab = harness
        .state()
        .screens
        .workspace
        .file_tab
        .tab(fixtures::FIRST_WORKSPACE);
    assert_eq!(
        tab.open.as_ref().map(|file| file.path.as_str()),
        Some(RETRY)
    );
}

/// Every file is searched, and only the best of many matches are drawn.
#[test]
fn a_file_far_down_a_long_list_is_found_and_a_broad_search_is_cut() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::ListWorkspaceFiles { workspace } => Some(ArchcarResponse::WorkspaceFiles {
            workspace: workspace.clone(),
            truncated: true,
            files: (0..3000)
                .map(|n| format!("src/file_{n:04}.rs"))
                .chain(["zz/last_one.md".to_owned()])
                .collect(),
        }),
        _ => None,
    });
    let mut harness = Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned(),
        })
        .start();
    harness.press(Key::Command('p'), PRIMARY);
    assert!(!harness.has("palette-files-cut"), "no files are listed yet");
    type_text(&mut harness, "l");
    assert!(harness.has_text(&crate::strings::files::first_searched(3001)));
    harness.assert_accessible();
    assert!(harness.snapshot("palette-files-cut-dark").exists());
    let files = Model::build(harness.state())
        .entries
        .iter()
        .filter(|entry| matches!(entry.target, Target::File { .. }))
        .count();
    assert_eq!(files, super::model::FILES_SHOWN);

    type_text(&mut harness, "ast_one");
    assert_eq!(
        titles(&harness).first().map(String::as_str),
        Some("zz/last_one.md")
    );
}

#[test]
fn files_are_not_offered_away_from_a_workspace() {
    let mut harness = on_a_workspace_with_files();
    harness.dispatch(Msg::Navigate(Route::Dashboard));
    assert_eq!(*harness.state().nav.current(), Route::Dashboard);
    harness.press(Key::Command('k'), PRIMARY);
    type_text(&mut harness, "retry.rs");
    let model = Model::build(harness.state());
    assert!(
        !model
            .entries
            .iter()
            .any(|entry| matches!(entry.target, Target::File { .. })),
        "{:?}",
        titles(&harness)
    );
}

#[test]
fn new_archductor_is_a_command_that_opens_its_dialog() {
    let mut harness = open();
    type_text(&mut harness, "new archductor");
    let model = Model::build(harness.state());
    let first = model.entries.first().unwrap();
    assert_eq!(first.target, Target::Command(CommandId::NewArchductor));
    harness.press(Key::Enter, Mods::NONE);
    assert!(!harness.state().shell.palette.open);
    assert!(
        harness.has("archductor-create-dialog"),
        "have {:?}",
        harness.keys()
    );
}

#[test]
fn every_side_panel_can_be_shown_from_the_palette_on_a_workspace() {
    let mut harness = on_a_workspace_with_files();
    for (typed, command) in [
        ("show todos", CommandId::ShowTodos),
        ("show checkpoints", CommandId::ShowCheckpoints),
        ("show processes", CommandId::ShowProcesses),
        ("show timeline", CommandId::ShowTimeline),
        ("show context", CommandId::ShowContext),
    ] {
        harness.press(Key::Command('k'), PRIMARY);
        type_text(&mut harness, typed);
        let model = Model::build(harness.state());
        let first = model.entries.first().unwrap();
        assert_eq!(first.target, Target::Command(command), "{typed}");
        harness.press(Key::Enter, Mods::NONE);
        assert!(!harness.state().shell.palette.open);
    }
    assert!(
        harness.has("panel-context"),
        "the last one asked for is showing"
    );

    // Away from a workspace there is no panel to show.
    harness.dispatch(Msg::Navigate(Route::Dashboard));
    assert!(!crate::commands::available(
        harness.state(),
        CommandId::ShowTodos
    ));
}

/// The first result's target.
fn first(harness: &Harness) -> Option<Target> {
    Model::build(harness.state())
        .entries
        .into_iter()
        .next()
        .map(|entry| entry.target)
}

#[test]
fn a_chat_of_a_workspace_not_on_screen_is_found_and_opens() {
    const THREAD: i64 = 41;
    let chat = FakeChat::conversation(fixtures::SECOND_WORKSPACE, THREAD, 2);
    let mut harness = Harness::builder().daemon(chat.daemon()).start();
    harness.press(Key::Command('k'), PRIMARY);
    assert!(
        !titles(&harness).iter().any(|title| title == "Retry queue"),
        "chats are listed only once something is typed"
    );
    type_text(&mut harness, "retry queue");
    let found = Model::build(harness.state()).entries.into_iter().next();
    let found = found.unwrap();
    let target = Target::Chat {
        workspace: fixtures::SECOND_WORKSPACE.to_owned(),
        chat: THREAD,
    };
    assert_eq!(found.target, target);
    assert_eq!(found.hint, "Sidebar Polish", "it says whose chat it is");
    harness.assert_accessible();
    assert!(harness.snapshot("palette-chat-dark").exists());

    harness.press(Key::Enter, Mods::NONE);
    let on_screen = harness.state().nav.workspace();
    assert_eq!(on_screen, Some(fixtures::SECOND_WORKSPACE));
    assert!(
        harness.has(&format!("chat-{THREAD}")),
        "{:?}",
        harness.keys()
    );

    // Run once, it is offered without typing.
    harness.press(Key::Command('k'), PRIMARY);
    assert_eq!(first(&harness), Some(target));
}

#[test]
fn a_settings_page_is_found_and_opens() {
    let mut harness = open();
    type_text(&mut harness, "appearance");
    assert_eq!(first(&harness), Some(Target::Settings(Section::Appearance)));
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(*harness.state().nav.current(), Route::Settings);
    assert_eq!(
        harness.state().screens.settings.section,
        Section::Appearance
    );
}

#[test]
fn a_pull_request_number_or_link_finds_its_workspace() {
    let mut inventory = fixtures::inventory();
    let link = "https://github.com/acme/conductor/pull/318";
    for workspace in &mut inventory.workspaces {
        if workspace.name == "fix-flaky-sync" {
            workspace.pull_request_url = Some(link.to_owned());
        }
    }
    let mut harness = Harness::builder()
        .daemon(FakeDaemon::with_inventory(inventory))
        .start();
    let mine = Some(Target::Workspace("fix-flaky-sync".to_owned()));
    for typed in ["318", "#318", link, &format!("{link}/files#diff-1")] {
        harness.press(Key::Command('k'), PRIMARY);
        type_text(&mut harness, typed);
        assert_eq!(first(&harness), mine, "{typed}");
        harness.press(Key::Escape, Mods::NONE);
    }
    harness.press(Key::Command('k'), PRIMARY);
    type_text(&mut harness, "https://github.com/acme/storefront/pull/318");
    assert_eq!(first(&harness), None, "that is another repository's");
}

#[test]
fn what_was_run_before_comes_first_among_like_matches() {
    let mut harness = open();
    type_text(&mut harness, "payments");
    let listed: Vec<Target> = Model::build(harness.state())
        .entries
        .into_iter()
        .map(|entry| entry.target)
        .collect();
    let audit = Target::Workspace("payments-audit".to_owned());
    let retry = Target::Workspace(fixtures::FIRST_WORKSPACE.to_owned());
    assert!(listed.contains(&audit) && listed.contains(&retry));
    // Run whichever is not first.
    let other = if first(&harness).as_ref() == Some(&audit) {
        retry
    } else {
        audit
    };
    let at = listed.iter().position(|target| *target == other).unwrap();
    harness.click(&option_key(at));
    harness.press(Key::Command('k'), PRIMARY);
    type_text(&mut harness, "payments");
    let model = Model::build(harness.state());
    let first = model.entries.first().unwrap();
    assert_eq!(first.target, other);
    assert!(first.recent);
    let marked: Vec<&str> = first
        .marks
        .iter()
        .map(|range| &first.title[range.clone()])
        .collect();
    assert_eq!(marked, ["Payments"], "the letters typed are marked");
}
