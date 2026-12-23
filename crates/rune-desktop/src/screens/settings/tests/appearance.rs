//! Appearance: what a person does on the page, what the app looks like
//! meanwhile, and what is written to the settings file.

use archductor_core::settings::repository_settings_from_toml;

use super::fake::{Files, click, reveal, settings, type_into};
use crate::commands::CommandId;
use crate::screens::Screen;
use crate::screens::settings::Registration;
use crate::screens::settings::appearance::{Msg as Appearance, Saved};
use crate::screens::settings::{Loaded, Msg, Section, row, search, update};
use crate::settings::SettingsSource;
use crate::state::Route;
use crate::strings::appearance as copy;
use crate::testing::Harness;
use crate::theme::{Accent, AccentChoice, ColorKey, Density, Mode, ModePreference, Rgba, System};
use crate::update::Msg as Shell;

/// The settings file as the previous app writes it: a preset by its
/// capitalised name, sizes as bare numbers, colors in their own table.
const FROM_ELECTRON: &str = "# My look.\n\
[customization.view]\n\
theme = \"dark\"\n\
accent_color = \"Sage\"\n\
density = \"cozy\"\n\
ui_font = \"Inter, sans-serif\"\n\
ui_font_size = 14\n\
terminal_scrollback = 8000\n\
\n\
[customization.view.colors]\n\
background = \"#101418\"\n\
danger = \"#ff5555\"\n\
\n\
[scripts]\n\
test = \"make test\" # the slow one\n";

fn open(dark: bool, files: &Files, file: &str) -> Harness {
    let mut harness = settings(dark, files);
    files.write(None, "global", file);
    harness.dispatch(Shell::Refresh);
    harness.change(|app| update(app, Msg::Appearance(Appearance::Reload)));
    harness.click(Section::Appearance.key());
    harness
}

/// The tokens the app is drawn with. Every harness here fixes the theme or
/// follows the system the way `dark` says.
fn theme_in(harness: &Harness, dark: bool) -> crate::theme::Theme {
    harness.state().appearance.theme(System { dark, reduced_motion: false })
}

fn theme(harness: &Harness) -> crate::theme::Theme {
    theme_in(harness, true)
}

fn changed(harness: &Harness) -> usize {
    harness.state().screens.settings.appearance.changed()
}

fn hex(text: &str) -> Rgba {
    Rgba::from_hex(text).expect("a hex color")
}

#[test]
fn the_page_renders_with_a_custom_look_dark_and_light() {
    let custom = "[customization.view]\naccent_color = \"#7aa2f7\"\ndensity = \"cozy\"\n\n\
        [customization.view.colors]\naccent = \"#7aa2f7\"\nsurface_raised = \"#24283b\"\n\
        success = \"#9ece6a\"\n";
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = open(dark, &Files::default(), custom);
        assert_eq!(changed(&harness), 0);
        assert_eq!(theme(&harness).accent.fill, hex("#7aa2f7"));
        harness.snapshot(&format!("settings-appearance-custom-{mode}"));
        reveal(&mut harness, &row::key("color-danger"));
        harness.snapshot(&format!("settings-appearance-custom-colors-{mode}"));
        reveal(&mut harness, &row::key("scrollback"));
        harness.snapshot(&format!("settings-appearance-fonts-{mode}"));
        harness.assert_accessible();
    }
}

#[test]
fn the_accent_swatches_are_a_named_radio_group() {
    let harness = open(true, &Files::default(), "");
    let tree = harness.dump_tree("settings-appearance-accent");
    let group = tree.find("accent-choices").expect("the accent choices");
    assert_eq!(group.role, "radio-group");
    assert_eq!(group.name.as_deref(), Some(copy::ACCENT));
    let radios: Vec<_> = group.walk().filter(|node| node.role == "radio-button").collect();
    let names: Vec<_> = radios.iter().filter_map(|node| node.name.as_deref()).collect();
    assert_eq!(
        names,
        [copy::CHAMPAGNE, copy::IVORY, copy::SAGE, copy::STEEL, copy::MAUVE, copy::CUSTOM]
    );
    let checked: Vec<_> = radios
        .iter()
        .filter(|node| node.has_state("checked"))
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert_eq!(checked, [copy::CHAMPAGNE]);
    // The choice is also written out, so it does not rest on a ring or a hue.
    assert!(harness.has_text(copy::CHAMPAGNE));
}

#[test]
fn picking_an_accent_changes_the_app_at_once_and_save_keeps_it() {
    let files = Files::default();
    for (dark, mode) in [(true, Mode::Dark), (false, Mode::Light)] {
        let mut harness = open(dark, &files, FROM_ELECTRON.replace("theme = \"dark\"\n", "").as_str());
        assert_eq!(theme_in(&harness, dark).accent.fill, Accent::Sage.fill(mode));

        harness.click("accent-steel");
        assert_eq!(changed(&harness), 1);
        assert_eq!(theme_in(&harness, dark).accent.fill, Accent::Steel.fill(mode), "a preview");
        assert!(files.read(None, "global").contains("accent_color = \"Sage\""), "not saved yet");
        harness.snapshot(&format!("settings-appearance-preview-{}", if dark { "dark" } else { "light" }));

        harness.click("appearance-save");
        assert_eq!(changed(&harness), 0);
        assert!(files.read(None, "global").contains("accent_color = \"steel\""));
        let state = harness.state();
        assert_eq!(state.appearance.accent, AccentChoice::Preset(Accent::Steel));
        assert_eq!(
            state.prefs.last_appearance.as_ref().map(|look| look.accent),
            Some(AccentChoice::Preset(Accent::Steel)),
            "the next launch opens in it"
        );
        assert!(harness.has_text(copy::SAVED));
        // Let the toast go before the audit.
        harness.advance(f64::from(crate::theme::timing::TOAST) + 1.0);
        harness.assert_accessible();
    }
}

#[test]
fn a_color_is_set_previewed_saved_and_reset() {
    let files = Files::default();
    let mut harness = open(true, &files, "# Mine.\n[scripts]\ntest = \"make test\"\n");
    let built_in = theme(&harness).surface.panel;

    type_into(&mut harness, "field-color-surface", "#223344");
    assert_eq!(theme(&harness).surface.panel, hex("#223344"));
    click(&mut harness, "appearance-save");
    assert_eq!(
        files.read(None, "global"),
        "# Mine.\n[scripts]\ntest = \"make test\"\n\n[customization.view.colors]\nsurface = \"#223344\"\n"
    );
    assert_eq!(harness.state().appearance.colors.get(ColorKey::Surface), Some(hex("#223344")));

    click(&mut harness, "setting-color-surface-clear");
    assert_eq!(theme(&harness).surface.panel, built_in, "the built-in color is back");
    assert!(!harness.has("setting-color-surface-clear"));
    click(&mut harness, "appearance-save");
    assert!(!files.read(None, "global").contains("surface"));
    assert!(harness.state().appearance.colors.is_empty());
}

#[test]
fn an_invalid_color_is_refused_with_a_message() {
    let files = Files::default();
    let mut harness = open(true, &files, "");
    let before = theme(&harness);
    type_into(&mut harness, "field-color-background", "midnight");
    let example = "Use a hex color such as #";
    assert!(
        harness.texts().iter().any(|text| text.starts_with(example)),
        "the row says what to type: {:?}",
        harness.texts()
    );
    assert_eq!(theme(&harness), before, "nothing is drawn from it");
    reveal(&mut harness, &row::key("color-background"));
    harness.snapshot("settings-appearance-invalid-dark");

    click(&mut harness, "appearance-save");
    assert!(harness.has_text(copy::FIX_FIRST));
    assert_eq!(files.read(None, "global"), "");
    assert_eq!(changed(&harness), 1, "what was typed is still there to fix");

    type_into(&mut harness, "field-ui-font-size", "72");
    assert!(harness.has_text(&copy::not_in_range(9, 32)));
}

#[test]
fn discarding_or_leaving_puts_the_saved_look_back() {
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    assert_eq!(harness.state().appearance.density, Density::Cozy);

    harness.click("appearance-density-2");
    harness.click("appearance-theme-2");
    assert_eq!(harness.state().appearance.density, Density::Comfortable);
    assert_eq!(harness.state().appearance.mode, ModePreference::Light);
    assert_eq!(changed(&harness), 2);

    // Away from Settings the app is drawn as saved; the edits wait.
    harness.dispatch(Shell::Navigate(Route::Dashboard));
    assert_eq!(harness.state().appearance.density, Density::Cozy);
    assert_eq!(harness.state().appearance.mode, ModePreference::Dark);
    harness.dispatch(Shell::Navigate(Route::Settings));
    assert_eq!(harness.state().appearance.density, Density::Comfortable);
    assert_eq!(changed(&harness), 2);

    // A read of the inventory in the meantime does not end the preview.
    harness.dispatch(Shell::Refresh);
    assert_eq!(harness.state().appearance.mode, ModePreference::Light);

    harness.click("appearance-discard");
    assert_eq!(changed(&harness), 0);
    assert_eq!(harness.state().appearance.density, Density::Cozy);
    assert_eq!(harness.state().appearance.mode, ModePreference::Dark);
    assert_eq!(files.read(None, "global"), FROM_ELECTRON);
}

#[test]
fn a_file_from_the_previous_app_loads_and_what_is_saved_reads_back() {
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    let state = harness.state();
    let Loaded::Ready(ready) = &state.screens.settings.appearance.loaded else {
        panic!("the file loads");
    };
    assert_eq!(ready.saved.mode, ModePreference::Dark);
    assert_eq!(ready.saved.density, Density::Cozy);
    assert_eq!(ready.saved.preset, Accent::Sage);
    let draft = &state.screens.settings.appearance.draft;
    assert_eq!(draft.text("ui-font"), "Inter, sans-serif");
    assert_eq!(draft.text("ui-font-size"), "14");
    assert_eq!(draft.text("scrollback"), "8000");
    assert_eq!(draft.text("color-background"), "#101418");
    assert_eq!(changed(&harness), 0, "opening the page changes nothing");

    // Change one of each kind, and save.
    harness.click("appearance-theme-0");
    harness.click("accent-custom");
    type_into(&mut harness, "field-code-font-size", "15");
    click(&mut harness, "setting-color-danger-clear");
    click(&mut harness, "appearance-save");

    // Only those keys moved. The form is the one the previous app and the
    // command line read: a `[customization.view]` table of `key = value`
    // lines, colors in `[customization.view.colors]`.
    let fill = Accent::Sage.fill(Mode::Dark).to_hex();
    let saved = files.read(None, "global");
    assert_eq!(
        saved,
        format!(
            "# My look.\n\
             [customization.view]\n\
             theme = \"system\"\n\
             accent_color = \"{fill}\"\n\
             density = \"cozy\"\n\
             ui_font = \"Inter, sans-serif\"\n\
             ui_font_size = 14\n\
             terminal_scrollback = 8000\n\
             code_font_size = 15\n\
             \n\
             [customization.view.colors]\n\
             background = \"#101418\"\n\
             accent = \"{fill}\"\n\
             \n\
             [scripts]\n\
             test = \"make test\" # the slow one\n"
        )
    );
    // Core, which the daemon and the command line read it with, agrees.
    let view = repository_settings_from_toml(&saved).expect("core reads it").customization.view;
    assert_eq!(view.theme.as_deref(), Some("system"));
    assert_eq!(view.accent_color.as_deref(), Some(fill.as_str()));
    assert_eq!(view.code_font_size, Some(15));
    assert_eq!(view.colors.get("accent"), Some(&fill));
    assert_eq!(view.colors.get("danger"), None);
    // And the page reads its own file back with nothing to save.
    let reread = Saved::read(&SettingsSource::parse(&saved).expect("valid TOML"));
    assert_eq!(reread.text("color-accent"), fill);
    assert_eq!(reread.mode, ModePreference::System);
}

#[test]
fn colors_written_as_an_inline_table_can_be_edited() {
    let files = Files::default();
    let inline = "[customization.view]\ncolors = { accent = \"#336699\" }\n";
    let mut harness = open(true, &files, inline);
    assert_eq!(theme(&harness).accent.fill, hex("#336699"));
    type_into(&mut harness, "field-color-warning", "#ffaa00");
    click(&mut harness, "appearance-save");
    assert_eq!(
        files.read(None, "global"),
        "[customization.view]\ncolors = { accent = \"#336699\", warning = \"#ffaa00\" }\n"
    );
}

#[test]
fn saving_keeps_a_change_made_elsewhere_in_the_meantime() {
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    harness.click("appearance-density-0");
    // The command line changes the font size while the page is open.
    files.write(None, "global", &FROM_ELECTRON.replace("ui_font_size = 14", "ui_font_size = 16"));
    harness.click("appearance-save");
    let saved = files.read(None, "global");
    assert!(saved.contains("ui_font_size = 16"), "{saved}");
    assert!(saved.contains("density = \"compact\""), "{saved}");
    assert_eq!(harness.state().appearance.fonts.ui.size, 16);
}

#[test]
fn a_file_that_cannot_be_read_says_so_and_can_be_tried_again() {
    let files = Files::default();
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = open(dark, &files, "[customization.view\ntheme = ");
        assert!(harness.has("appearance-failed"));
        assert!(harness.has_text(copy::LOAD_FAILED));
        assert!(!harness.has("appearance-group-look"), "nothing to edit on a failed load");
        harness.snapshot(&format!("settings-appearance-failed-{mode}"));
        harness.assert_accessible();

        files.write(None, "global", "");
        harness.click("appearance-retry");
        assert!(harness.has("appearance-group-look"));
    }
}

#[test]
fn search_finds_a_color_row_and_save_runs_from_the_keyboard_command() {
    let files = Files::default();
    let mut harness = open(true, &files, "");
    harness.type_into("settings-search", "strong border");
    let index = search::find("strong border")
        .iter()
        .position(|entry| entry.row == Some("color-border-strong"))
        .expect("the row is found");
    harness.click(&search::result_key(index));
    assert_eq!(harness.state().screens.settings.section, Section::Appearance);
    assert_eq!(harness.state().screens.settings.found, Some("color-border-strong"));

    assert!(!Registration::can_run(harness.state(), CommandId::SaveFile));
    harness.click("appearance-density-1");
    assert!(Registration::can_run(harness.state(), CommandId::SaveFile));
    harness.change_with(|app, tx| Registration::run_command(app, CommandId::SaveFile, tx));
    assert!(files.read(None, "global").contains("density = \"cozy\""));
}

/// Run a command from the palette by typing its name.
fn from_the_palette(harness: &mut Harness, typed: &str) {
    let primary = rune::Mods {
        cmd: true,
        ..rune::Mods::NONE
    };
    harness.press(rune::Key::Command('k'), primary);
    harness.press(rune::Key::Text(typed.to_owned()), rune::Mods::NONE);
    harness.press(rune::Key::Enter, rune::Mods::NONE);
}

#[test]
fn the_palette_switches_the_theme_and_the_accent_and_saves_each() {
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    harness.dispatch(Shell::Navigate(Route::Dashboard));
    assert_eq!(harness.state().appearance.mode, ModePreference::Dark);

    from_the_palette(&mut harness, "switch theme");
    assert_eq!(harness.state().appearance.mode, ModePreference::Light);
    let saved = files.read(None, "global");
    assert!(saved.contains("theme = \"light\""), "{saved}");
    assert!(saved.contains("# the slow one"), "the rest of the file is kept: {saved}");

    // Sage is the third preset; Steel follows it.
    from_the_palette(&mut harness, "next accent");
    assert_eq!(
        harness.state().appearance.accent,
        AccentChoice::Preset(Accent::Steel)
    );
    assert!(files.read(None, "global").contains("accent_color = \"steel\""));
}

#[test]
fn the_next_accent_after_a_color_of_ones_own_is_the_first_preset() {
    let files = Files::default();
    let custom = "[customization.view]\naccent_color = \"#7aa2f7\"\n\n\
        [customization.view.colors]\naccent = \"#7aa2f7\"\n";
    let mut harness = open(true, &files, custom);
    harness.dispatch(Shell::Navigate(Route::Dashboard));
    from_the_palette(&mut harness, "next accent");
    assert_eq!(
        harness.state().appearance.accent,
        AccentChoice::Preset(Accent::Champagne)
    );
    assert!(!files.read(None, "global").contains("#7aa2f7"));
}

/// Replace the font size on the page with `size`, without saving it.
fn retype_size(harness: &mut Harness, size: &str) {
    click(harness, "setting-ui-font-size-clear");
    type_into(harness, "field-ui-font-size", size);
}

/// The font size typed on the page and not saved, as the draft holds it.
fn typed_size(harness: &Harness) -> String {
    harness.state().screens.settings.appearance.draft.text("ui-font-size").to_owned()
}

fn saved_on_disk(files: &Files) -> Saved {
    Saved::read(&SettingsSource::parse(&files.read(None, "global")).expect("valid TOML"))
}

#[test]
fn switching_the_theme_from_the_palette_keeps_a_font_size_not_yet_saved() {
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    retype_size(&mut harness, "16");
    assert_eq!(changed(&harness), 1);

    from_the_palette(&mut harness, "switch theme");
    reveal(&mut harness, &row::key("ui-font-size"));
    harness.snapshot("settings-appearance-palette-theme-keeps-edit");
    assert_eq!(typed_size(&harness), "16", "the edit is still on the page");
    assert_eq!(changed(&harness), 1, "and still waits for Save");
    let saved = files.read(None, "global");
    assert!(saved.contains("ui_font_size = 14"), "it was not saved for the person: {saved}");
    assert!(saved.contains("theme = \"light\""), "{saved}");
}

#[test]
fn the_next_accent_from_the_palette_keeps_a_font_size_not_yet_saved() {
    let files = Files::default();
    let custom = "[customization.view]\naccent_color = \"#7aa2f7\"\nui_font_size = 14\n\n\
        [customization.view.colors]\naccent = \"#7aa2f7\"\n";
    let mut harness = open(true, &files, custom);
    retype_size(&mut harness, "16");
    assert_eq!(changed(&harness), 1);

    from_the_palette(&mut harness, "next accent");
    assert_eq!(typed_size(&harness), "16", "the edit is still on the page");
    assert_eq!(changed(&harness), 1, "and still waits for Save");
    // The command's own writes: the first preset, and the custom color gone
    // from both keys, on disk and on the page.
    let saved = files.read(None, "global");
    assert!(saved.contains("accent_color = \"champagne\""), "{saved}");
    assert!(!saved.contains("#7aa2f7"), "{saved}");
    assert!(saved.contains("ui_font_size = 14"), "{saved}");
    let draft = &harness.state().screens.settings.appearance.draft;
    assert_eq!(draft.text("color-accent"), "", "the custom color is not brought back");
    assert_eq!(draft.preset, Accent::Champagne);
}

#[test]
fn a_palette_command_with_an_edit_waiting_still_saves_its_own_change() {
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    retype_size(&mut harness, "16");

    from_the_palette(&mut harness, "switch theme");
    from_the_palette(&mut harness, "next accent");
    let on_disk = saved_on_disk(&files);
    assert_eq!(on_disk.mode, ModePreference::Light);
    assert_eq!(on_disk.preset, Accent::Steel);
    assert_eq!(on_disk.text("ui-font-size"), "14");
    let state = harness.state();
    let Loaded::Ready(ready) = &state.screens.settings.appearance.loaded else {
        panic!("the file loads");
    };
    assert_eq!(ready.saved, on_disk, "the page knows what the file holds");
    assert_eq!(
        state.prefs.last_appearance.as_ref().map(|look| (look.mode, look.accent)),
        Some((ModePreference::Light, AccentChoice::Preset(Accent::Steel))),
    );
    // The page previews the new theme and accent with the edit on top.
    assert_eq!(state.appearance.mode, ModePreference::Light);
    assert_eq!(state.appearance.accent, AccentChoice::Preset(Accent::Steel));
    assert_eq!(state.appearance.fonts.ui.size, 16);
}

#[test]
fn saved_is_said_after_a_palette_command_only_with_the_edit_intact() {
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    retype_size(&mut harness, "16");

    from_the_palette(&mut harness, "switch theme");
    assert!(harness.has_text(copy::SAVED));
    // "Saved" is about the theme. The font size typed is not lost: it is
    // still changed on the page, and Save writes it.
    assert_eq!(typed_size(&harness), "16");
    click(&mut harness, "appearance-save");
    let saved = files.read(None, "global");
    assert!(saved.contains("ui_font_size = 16"), "{saved}");
    assert!(saved.contains("theme = \"light\""), "{saved}");
    assert_eq!(changed(&harness), 0);
}

#[test]
fn the_palette_replacing_a_theme_not_yet_saved_draws_the_theme_it_saved() {
    // Saved dark; light chosen on the page and not saved. "Switch theme"
    // goes on from the light on screen to system, and saves that.
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    harness.click("appearance-theme-2");
    assert_eq!(harness.state().appearance.mode, ModePreference::Light);
    assert_eq!(changed(&harness), 1);

    // Answers arrive one at a time with frames between, as they do in the
    // running app, where each call is on its own thread.
    let daemon = harness.state().daemon.clone();
    daemon.park();
    from_the_palette(&mut harness, "switch theme");
    assert!(daemon.release_newest(), "the save is sent");
    harness.settle();
    assert!(files.read(None, "global").contains("theme = \"system\""));
    assert_eq!(changed(&harness), 0, "the page holds what was saved");
    assert_eq!(
        harness.state().appearance.mode,
        ModePreference::System,
        "and the app draws it from the frame the save is answered"
    );
    // Whatever was asked after the save, answered newest first, as an
    // inventory read can overtake another read.
    for _ in 0..8 {
        if !daemon.release_newest() {
            break;
        }
        harness.settle();
        assert_eq!(harness.state().appearance.mode, ModePreference::System);
    }
    assert!(!daemon.release_newest(), "nothing is left waiting");
    assert_eq!(changed(&harness), 0);
}

#[test]
fn an_edit_kept_through_a_palette_save_is_previewed_on_the_file_as_saved() {
    let files = Files::default();
    let mut harness = open(true, &files, FROM_ELECTRON);
    retype_size(&mut harness, "16");
    let daemon = harness.state().daemon.clone();
    daemon.park();
    from_the_palette(&mut harness, "switch theme");
    assert!(daemon.release_newest(), "the save is sent");
    harness.settle();
    // The frames since the answer drew the new theme with the edit on it.
    let state = harness.state();
    assert_eq!(state.appearance.mode, ModePreference::Light);
    assert_eq!(state.appearance.fonts.ui.size, 16);
    assert_eq!(changed(&harness), 1);
    while daemon.release_newest() {
        harness.settle();
    }
    assert_eq!(harness.state().appearance.mode, ModePreference::Light);
    assert_eq!(harness.state().appearance.fonts.ui.size, 16);
    assert_eq!(typed_size(&harness), "16");
}
