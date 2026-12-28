//! The settings screen against a fake daemon that keeps settings files in
//! memory (`tests/fake.rs`): pictures of every section, the element tree,
//! and the things a person does. Repository behavior is in
//! `tests/repository.rs`.

mod advanced;
mod always_continue;
mod appearance;
mod fake;
mod general;
mod hosts;
mod repository;
mod repository_rows;

use rune::{Mods, PhysicalKeyCode};

use self::fake::{Files, conductor, settings};
use super::repository::{Layer, Msg as Repository};
use super::{Msg, Section, row, search, update};
use crate::settings::CommandId;
use crate::strings::settings as copy;

fn section_name(section: Section) -> &'static str {
    match section {
        Section::General => "general",
        Section::Appearance => "appearance",
        Section::Machines => "machines",
        Section::Agents => "agents",
        Section::Usage => "usage",
        Section::Repository => "repository",
        Section::Advanced => "advanced",
    }
}

#[test]
fn every_section_renders_dark_and_light_and_is_accessible() {
    for section in Section::ALL {
        for (dark, mode) in [(true, "dark"), (false, "light")] {
            let mut harness = settings(dark, &Files::default());
            harness.click(section.key());
            assert_eq!(harness.state().screens.settings.section, section);
            let name = format!("settings-{}-{mode}", section_name(section));
            assert!(harness.snapshot(&name).exists());
            if dark {
                harness.dump_tree(&format!("settings-{}", section_name(section)));
            }
            harness.assert_accessible();
        }
    }
}

#[test]
fn the_section_list_is_navigation_with_one_current_item() {
    let mut harness = settings(true, &Files::default());
    harness.click(Section::Advanced.key());
    let tree = harness.tree();
    let list = tree
        .walk()
        .find(|node| node.role == "navigation")
        .expect("the section list");
    assert_eq!(list.name.as_deref(), Some(copy::SECTIONS));
    let current: Vec<_> = list
        .walk()
        .filter(|node| node.has_state("selected"))
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert_eq!(current, [copy::ADVANCED]);
    for section in Section::ALL {
        assert!(list.find(section.key()).is_some(), "{section:?} is listed");
    }
}

#[test]
fn every_control_is_named_after_its_row() {
    for (section, target) in [
        (Section::General, None),
        (Section::Appearance, None),
        (Section::Repository, Some(conductor(Layer::Shared))),
    ] {
        let mut harness = settings(true, &Files::default());
        harness.click(section.key());
        if let Some(target) = target {
            harness.change(|app| update(app, Msg::Repository(Repository::Switch(target))));
        }
        let tree = harness.tree();
        let rows: Vec<_> = tree
            .walk()
            .filter(|node| {
                node.role == "group"
                    && node.key.as_deref().is_some_and(|key| {
                        // The pill beside a title is keyed after its row.
                        key.starts_with("setting-") && !key.ends_with("-source")
                    })
            })
            .collect();
        assert!(rows.len() > 5, "{section:?} shows its rows");
        for row in rows {
            let title = row.name.as_deref().expect("a row has a title");
            // The control itself, or for a set of choices the group around
            // them, carries the title.
            let named = row.walk().any(|node| {
                !std::ptr::eq(node, row)
                    && node.name.as_deref() == Some(title)
                    && node.walk().any(|inner| inner.can("focus"))
            });
            assert!(named, "the control in {title:?} carries the row's title");
        }
    }
}

#[test]
fn search_finds_a_row_and_jumps_to_it() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = settings(dark, &Files::default());
        harness.type_into("settings-search", "branch");
        harness.snapshot(&format!("settings-search-{mode}"));
        let found = search::find("branch");
        assert!(found.len() >= 3, "base branch, branch prefix, delete branch");
        let index = found
            .iter()
            .position(|entry| entry.row == Some("base-branch"))
            .expect("base branch is found");
        harness.click(&search::result_key(index));
        let state = &harness.state().screens.settings;
        assert_eq!(state.section, Section::Repository);
        assert_eq!(state.found, Some("base-branch"));
        assert_eq!(state.search.text, "");
        assert!(harness.has(&row::key("base-branch")));
        harness.snapshot(&format!("settings-search-jumped-{mode}"));
        harness.assert_accessible();
    }
}

#[test]
fn search_says_when_nothing_matches() {
    let mut harness = settings(true, &Files::default());
    harness.type_into("settings-search", "zzzz");
    assert!(harness.has("settings-no-results"));
    assert!(harness.has_text(copy::NO_RESULTS));
    harness.click("settings-search-clear");
    assert!(!harness.has("settings-no-results"));
}

#[test]
fn a_shortcut_is_rebound_refused_when_taken_and_reset() {
    let mut harness = settings(true, &Files::default());
    let primary = Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..Mods::default()
    };
    let palette = CommandId::new("palette-open").expect("a valid id");

    harness.click("shortcut-palette-open");
    harness.press_physical(PhysicalKeyCode::KeyY, primary);
    let bound: Vec<String> = harness
        .state()
        .prefs
        .keymap
        .chords(&palette)
        .expect("the change is remembered")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(bound, ["mod+y"]);
    assert!(harness.has("shortcut-palette-open-reset"));

    // Mod+B belongs to the sidebar: it is refused, and says who has it.
    harness.click("shortcut-palette-open");
    harness.press_physical(PhysicalKeyCode::KeyB, primary);
    assert_eq!(harness.state().prefs.keymap.chords(&palette).map(<[_]>::len), Some(1));
    assert!(
        harness
            .texts()
            .iter()
            .any(|text| text.contains(crate::strings::commands::TOGGLE_SIDEBAR)),
        "the refusal names the other command: {:?}",
        harness.texts()
    );
    harness.snapshot("settings-shortcut-refused-dark");

    harness.click("shortcut-palette-open-reset");
    assert!(harness.state().prefs.keymap.is_default());
    assert!(!harness.has("shortcut-palette-open-reset"));
}

#[test]
fn one_pick_sets_the_agent_and_its_model() {
    let mut harness = settings(true, &Files::default());
    let claude_default =
        crate::domain::models::default_model("claude").map(|model| model.id.clone());
    harness.click("default-agent-trigger");
    harness.click(&format!(
        "default-agent-option-{}",
        crate::ui::agent_model_choice_id("claude", claude_default.as_deref())
    ));
    let choice = harness
        .state()
        .prefs
        .chat
        .default_model
        .clone()
        .expect("a default is remembered");
    // One pick sets both: there is no second select for the model.
    assert_eq!(choice.agent, "claude");
    assert_eq!(Some(choice.model), claude_default);
    assert!(!harness.has("default-model-trigger"));
    harness.click("switch-turn-sound");
    assert!(!harness.has("switch-quiet"), "the second switch goes with the first");
}

#[test]
fn the_recovery_check_reports_what_it_did() {
    let mut harness = settings(true, &Files::default());
    harness.click(Section::Advanced.key());
    harness.click("recovery-button");
    assert!(harness.has_text(copy::advanced::NOTHING_TO_RECOVER));
    harness.snapshot("settings-advanced-checked-dark");
}
