//! The shortcut list, the hints, confirmations and the menu bar.

use archductor_core::archcar::protocol::ArchcarRequest;
use rune::{Key, Modifier, Mods};

use crate::commands::{self, COMMANDS, CommandId};
use crate::settings::KeymapOverrides;
use crate::state::Route;
use crate::strings::{commands as command_copy, shortcuts as copy};
use crate::testing::Harness;

const PRIMARY: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const PRIMARY_SHIFT: Mods = Mods {
    shift: true,
    ..PRIMARY
};

fn on_workspace(name: &str) -> Harness {
    Harness::builder()
        .route(Route::Workspace {
            name: name.to_owned(),
        })
        .start()
}

fn hold_alt(harness: &mut Harness, pressed: bool) {
    let key = Key::Modifier {
        modifier: Modifier::AltLeft,
        pressed,
    };
    let mods = Mods {
        alt: pressed,
        ..Mods::NONE
    };
    harness.press(key, mods);
}

#[test]
fn the_shortcut_list_names_every_command_and_its_keys() {
    let mut harness = Harness::new();
    harness.press(Key::Command('/'), PRIMARY);
    assert!(harness.state().shell.shortcuts.open);
    assert!(harness.snapshot("shortcuts-dark").exists());
    let tree = harness.dump_tree("shortcuts");
    let dialog = tree.find_role("dialog", copy::TITLE).unwrap();
    for command in COMMANDS {
        let line = dialog.find(&format!("shortcut-{}", command.id.id()));
        let name = line.and_then(|line| line.name.clone()).unwrap_or_default();
        assert!(
            name.starts_with(command.label),
            "{:?}: {name:?}",
            command.id
        );
    }
    let unbound = dialog.find("shortcut-go.history").unwrap();
    assert!(unbound.name.as_deref().unwrap().ends_with(copy::UNASSIGNED));
    harness.assert_accessible();
    harness.press(Key::Escape, Mods::NONE);
    assert!(!harness.state().shell.shortcuts.open);

    let mut light = Harness::builder().light().start();
    light.press(Key::Command('/'), PRIMARY);
    assert!(light.snapshot("shortcuts-light").exists());
}

#[test]
fn holding_alt_shows_hints_and_letting_go_hides_them() {
    let mut harness = Harness::new();
    assert!(!harness.has("hint-view.filter-sidebar"));
    hold_alt(&mut harness, true);
    assert!(harness.snapshot("hints-dark").exists());
    let tree = harness.dump_tree("hints");
    let filter = tree.find("hint-view.filter-sidebar").unwrap();
    assert!(
        filter
            .name
            .as_deref()
            .unwrap()
            .starts_with(command_copy::FILTER_SIDEBAR),
        "{filter:?}"
    );
    assert!(tree.find("hint-workspace.switch-1").is_some());
    assert!(tree.find("hint-go.back").is_some());
    harness.assert_accessible();
    hold_alt(&mut harness, false);
    assert!(!harness.has("hint-view.filter-sidebar"));
}

#[test]
fn merging_asks_first_and_only_then_asks_the_daemon() {
    let mut harness = on_workspace("daemon-logs");
    let merges = |harness: &Harness| {
        harness
            .daemon
            .requests()
            .iter()
            .filter(|request| matches!(request, ArchcarRequest::MergePullRequest { .. }))
            .count()
    };
    harness.press(Key::Command('m'), PRIMARY_SHIFT);
    assert_eq!(
        harness.state().shell.confirming,
        Some(CommandId::MergePullRequest)
    );
    assert!(harness.snapshot("confirm-dark").exists());
    let tree = harness.dump_tree("confirm");
    let title = command_copy::merge_title(311);
    assert!(tree.find_role("alert-dialog", &title).is_some());
    assert_eq!(merges(&harness), 0, "nothing is sent before the answer");
    harness.assert_accessible();
    harness.click("confirm-cancel");
    assert_eq!(harness.state().shell.confirming, None);
    assert_eq!(merges(&harness), 0);

    harness.press(Key::Command('m'), PRIMARY_SHIFT);
    harness.click("confirm-go");
    assert_eq!(harness.state().shell.confirming, None);
    assert_eq!(merges(&harness), 1);
}

#[test]
fn archiving_and_pushing_ask_first_too() {
    let mut harness = on_workspace("daemon-logs");
    harness.press(Key::Command('a'), PRIMARY_SHIFT);
    assert_eq!(
        harness.state().shell.confirming,
        Some(CommandId::ArchiveWorkspace)
    );
    harness.press(Key::Escape, Mods::NONE);
    assert_eq!(harness.state().shell.confirming, None);
    harness.press(Key::Command('y'), PRIMARY_SHIFT);
    harness.click("confirm-go");
    let pushed = harness.daemon.requests().into_iter().any(|request| {
        matches!(request, ArchcarRequest::PushBranch { workspace, force: false } if workspace == "daemon-logs")
    });
    assert!(pushed);
    let archived = harness
        .daemon
        .requests()
        .iter()
        .any(|request| matches!(request, ArchcarRequest::ArchiveWorkspace { .. }));
    assert!(!archived, "the cancelled archive was never sent");
}

#[test]
fn create_pull_request_creates_one() {
    let mut harness = on_workspace(crate::testing::fixtures::FIRST_WORKSPACE);
    assert!(commands::available(
        harness.state(),
        CommandId::CreatePullRequest
    ));
    harness.press(Key::Command('p'), PRIMARY_SHIFT);
    let requests = harness.daemon.requests();
    assert!(
        requests
            .iter()
            .any(|request| matches!(request, ArchcarRequest::CreatePullRequest { .. })),
        "{requests:?}"
    );
}

#[test]
fn the_menu_bar_lists_every_command_under_a_menu() {
    let items = commands::menu::items(&KeymapOverrides::default());
    assert_eq!(items.len(), COMMANDS.len());
    for (item, command) in items.iter().zip(COMMANDS) {
        assert_eq!(item.item_id(), command.id.id());
        assert_eq!(item.title(), command.label);
        assert!(item.is_enabled());
        // The system gives a key equivalent to the menu before a text
        // field sees it, so commands that must not fire while typing have
        // none.
        assert_eq!(
            item.key_equivalent_shortcut().is_some(),
            command.while_typing && !command.keys.is_empty(),
            "{:?}",
            command.id
        );
    }
}
