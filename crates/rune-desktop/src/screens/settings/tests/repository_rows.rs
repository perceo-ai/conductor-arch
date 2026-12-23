//! Repository behavior: the rows that are not text fields, the layer kept
//! on this computer, and backing out of edits.

use archductor_core::settings::repository_settings_from_toml;

use super::fake::{Files, GLOBAL, SHARED, click, conductor, settings, type_into};
use crate::commands::CommandId;
use crate::screens::Screen;
use crate::screens::settings::repository::{Layer, Msg as Repository};
use crate::screens::settings::{Msg, Registration, Section, update};

#[test]
fn a_switch_and_a_choice_write_values_the_daemon_reads() {
    let files = Files::default();
    let mut harness = settings(true, &files);
    harness.click(Section::Repository.key());
    // Archiving on merge is on by inheritance, so the switch turns it off.
    click(&mut harness, "switch-archive-on-merge");
    click(&mut harness, "choice-run-mode-trigger");
    harness.click("choice-run-mode-option-nonconcurrent");
    assert_eq!(harness.state().screens.settings.repository.changed(), 2);
    click(&mut harness, "repository-save");

    let saved = files.read(None, "global");
    assert!(saved.contains("archive_on_merge = false"), "{saved}");
    assert!(saved.contains("run_mode = \"nonconcurrent\""), "{saved}");
    assert!(saved.starts_with("# Defaults for every repository.\n"), "{saved}");
    let parsed = repository_settings_from_toml(&saved);
    assert!(parsed.is_ok(), "core refuses what was saved: {:?}", parsed.err());
    assert_eq!(harness.state().screens.settings.repository.changed(), 0);
}

#[test]
fn the_layer_kept_on_this_computer_is_saved_apart_from_the_repositorys_file() {
    let files = Files::default();
    let mut harness = settings(true, &files);
    harness.click(Section::Repository.key());
    harness.change(|app| {
        update(app, Msg::Repository(Repository::Switch(conductor(Layer::Local))));
    });
    type_into(&mut harness, "field-branch-prefix", "kit");
    click(&mut harness, "repository-save");

    let local = files.read(Some("conductor"), "local");
    assert!(local.contains("branch_prefix = \"kit\""), "{local}");
    assert_eq!(files.read(Some("conductor"), "repository"), SHARED);
    assert_eq!(files.read(None, "global"), GLOBAL);
}

#[test]
fn discarding_puts_every_row_back_and_there_is_nothing_left_to_save() {
    let files = Files::default();
    let mut harness = settings(true, &files);
    harness.click(Section::Repository.key());
    assert!(!Registration::can_run(harness.state(), CommandId::SaveFile));

    type_into(&mut harness, "field-base-branch", "trunk");
    click(&mut harness, "switch-delete-branch");
    assert_eq!(harness.state().screens.settings.repository.changed(), 2);
    assert!(Registration::can_run(harness.state(), CommandId::SaveFile));

    click(&mut harness, "repository-discard");
    assert_eq!(harness.state().screens.settings.repository.changed(), 0);
    assert!(!Registration::can_run(harness.state(), CommandId::SaveFile));
    assert_eq!(files.read(None, "global"), GLOBAL, "nothing was written");
}
