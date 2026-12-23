//! Repository behavior: edit, save, and what is written to the file.

use super::fake::{
    Files, GLOBAL, SHARED, click, conductor, daemon, reveal, settings, type_into,
};
use crate::screens::settings::repository::{Layer, Msg as Repository, Target};
use crate::screens::settings::{Msg, Section, update};
use crate::state::Route;
use crate::strings::settings as copy;
use crate::testing::Harness;

#[test]
fn a_repository_setting_is_saved_and_its_source_label_follows() {
    let files = Files::default();
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = settings(dark, &files);
        files.write(Some("conductor"), "repository", SHARED);
        harness.click(Section::Repository.key());
        click(&mut harness, "repository-scope-trigger");
        harness.click("repository-scope-option-repository:conductor");
        assert_eq!(
            harness.state().screens.settings.repository.target,
            conductor(Layer::Shared)
        );
        let source = "setting-base-branch-source";
        let label = |harness: &Harness| {
            harness
                .tree()
                .find(source)
                .and_then(|node| node.name.clone().or_else(|| node.names().first().map(|name| (*name).to_owned())))
        };
        assert_eq!(label(&harness).as_deref(), Some(copy::repository::FROM_GLOBAL));

        type_into(&mut harness, "field-base-branch", "develop");
        assert_eq!(label(&harness).as_deref(), Some(copy::repository::NOT_SAVED));
        click(&mut harness, "repository-save");
        assert_eq!(label(&harness).as_deref(), Some(copy::repository::SET_HERE));
        reveal(&mut harness, "setting-base-branch");
        harness.snapshot(&format!("settings-repository-override-{mode}"));

        // Only that key was written: the comment, the other table and the
        // setting this app does not know are as they were.
        assert_eq!(
            files.read(Some("conductor"), "repository"),
            "# Kept in the repository.\n\
             [scripts]\nsetup = \"pnpm install\"\n\n\
             [experimental]\nflag = [1, 2]\n\n\
             [customization.workspace_defaults]\nbase_branch = \"develop\"\n"
        );
        assert_eq!(files.read(None, "global"), GLOBAL);
        harness.assert_accessible();
    }
}

#[test]
fn saving_keeps_a_change_made_elsewhere_in_the_meantime() {
    let files = Files::default();
    let mut harness = settings(true, &files);
    harness.click(Section::Repository.key());
    type_into(&mut harness, "field-lint-command", "make lint");
    // Someone edits the file by hand while the page is open.
    files.write(None, "global", &GLOBAL.replace("make test", "make check"));
    click(&mut harness, "repository-save");
    let saved = files.read(None, "global");
    assert!(saved.contains("test = \"make check\" # the slow one"), "{saved}");
    assert!(saved.contains("lint = \"make lint\""), "{saved}");
    assert!(saved.starts_with("# Defaults for every repository.\n"), "{saved}");
}

#[test]
fn leaving_unsaved_changes_asks_first() {
    let mut harness = settings(true, &Files::default());
    harness.click(Section::Repository.key());
    type_into(&mut harness, "field-base-branch", "trunk");
    click(&mut harness, "switch-archive-on-merge");
    assert_eq!(harness.state().screens.settings.repository.changed(), 2);

    click(&mut harness, "repository-scope-trigger");
    harness.click("repository-scope-option-repository:conductor");
    assert_eq!(
        harness.state().screens.settings.repository.target,
        Target::default(),
        "nothing moves until the person agrees"
    );
    harness.snapshot("settings-repository-discard-dark");
    harness.click("prompt-confirm");
    let state = &harness.state().screens.settings.repository;
    assert_eq!(state.target, conductor(Layer::Shared));
    assert_eq!(state.changed(), 0);
}

#[test]
fn a_number_row_refuses_words_and_clearing_a_row_unsets_it() {
    let files = Files::default();
    let mut harness = settings(true, &files);
    harness.click(Section::Repository.key());
    type_into(&mut harness, "field-ports", "ten");
    assert!(harness.has_text(copy::repository::NOT_A_NUMBER));
    click(&mut harness, "repository-save");
    assert_eq!(files.read(None, "global"), GLOBAL, "nothing is written");
    click(&mut harness, "repository-discard");

    click(&mut harness, "setting-base-branch-clear");
    click(&mut harness, "repository-save");
    assert!(!files.read(None, "global").contains("base_branch"));
}

#[test]
fn a_prompt_pack_switches_at_once() {
    let mut harness = settings(true, &Files::default());
    harness.click(Section::Repository.key());
    harness.change(|app| {
        update(app, Msg::Repository(Repository::Switch(conductor(Layer::Local))));
    });
    harness.click("prompt-packs-1");
    assert_eq!(
        harness.state().screens.settings.repository.packs.active.as_deref(),
        Some("strict")
    );
    harness.snapshot("settings-repository-local-dark");
}

#[test]
fn a_failed_load_offers_a_retry_and_nothing_to_edit() {
    let files = Files::default();
    let daemon = daemon(&files);
    files.write(None, "global", "this is = = not TOML");
    let mut harness = Harness::builder().route(Route::Settings).daemon(daemon).start();
    harness.click(Section::Repository.key());
    assert!(harness.has_text(copy::repository::LOAD_FAILED));
    assert!(!harness.has("field-base-branch"));
    harness.snapshot("settings-repository-failed-dark");
    files.write(None, "global", GLOBAL);
    click(&mut harness, "repository-retry");
    assert!(harness.has("field-base-branch"));
}
