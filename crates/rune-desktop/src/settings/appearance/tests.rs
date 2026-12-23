use archductor_core::settings::{ViewSettings, repository_settings_from_toml};

use super::{Appearance, DEFAULT_SCROLLBACK, Font};
use crate::theme::typography::{DEFAULT_MONO, DEFAULT_SANS};
use crate::theme::{
    Accent, AccentChoice, ColorKey, Density, Family, Mode, ModePreference, Rgba, System, Theme,
};

const DARK: System = System {
    dark: true,
    reduced_motion: false,
};
const LIGHT: System = System {
    dark: false,
    reduced_motion: false,
};

/// Parse settings text the way the app does: with core's parser.
fn from_toml(toml: &str) -> Appearance {
    let settings = repository_settings_from_toml(toml).unwrap();
    Appearance::from_view(&settings.customization.view)
}

#[test]
fn unset_settings_are_the_product_defaults() {
    let appearance = Appearance::from_view(&ViewSettings::default());
    assert_eq!(appearance, Appearance::default());
    assert_eq!(appearance.accent, AccentChoice::Preset(Accent::Champagne));
    assert_eq!(appearance.theme(DARK).mode, Mode::Dark);
    assert_eq!(appearance.theme(LIGHT).mode, Mode::Light);
    assert_eq!(appearance.terminal_scrollback, DEFAULT_SCROLLBACK);
    assert_eq!(
        appearance.fonts.slots(),
        (DEFAULT_SANS.to_owned(), DEFAULT_MONO.to_owned())
    );
    assert_eq!(appearance.theme(DARK), Theme::default());
}

#[test]
fn saved_settings_are_parsed_field_by_field() {
    let view = ViewSettings {
        theme: Some("Light".to_owned()),
        accent_color: Some("sage".to_owned()),
        density: Some("nonsense".to_owned()),
        ..ViewSettings::default()
    };
    let appearance = Appearance::from_view(&view);
    assert_eq!(appearance.mode, ModePreference::Light);
    assert_eq!(appearance.accent, AccentChoice::Preset(Accent::Sage));
    assert_eq!(appearance.density, Density::Compact);
}

#[test]
fn a_hex_accent_is_a_custom_colour_and_a_retired_name_is_the_default() {
    let custom = from_toml("[customization.view]\naccent_color = \"#336699\"\n");
    assert_eq!(
        custom.accent,
        AccentChoice::Custom(Rgba::rgb(0x33, 0x66, 0x99))
    );
    let retired = from_toml("[customization.view]\naccent_color = \"blue\"\n");
    assert_eq!(retired.accent, AccentChoice::default());
}

#[test]
fn the_whole_section_is_read_from_settings_text() {
    let appearance = from_toml(
        r##"
[customization.view]
theme = "dark"
accent_color = "steel"
density = "comfortable"
ui_font = "Avenir Next"
ui_font_size = 15
code_font = "Iosevka, Menlo"
code_font_size = 12
terminal_font = "Berkeley Mono"
terminal_font_size = 14
terminal_scrollback = 20000

[customization.view.colors]
background = "#101418"
danger = "#ff5555"
"##,
    );
    assert_eq!(appearance.mode, ModePreference::Dark);
    assert_eq!(appearance.accent, AccentChoice::Preset(Accent::Steel));
    assert_eq!(appearance.density, Density::Comfortable);
    assert_eq!(appearance.terminal_scrollback, 20_000);
    assert_eq!(
        appearance.fonts.slots(),
        (
            format!("Avenir Next, {DEFAULT_SANS}"),
            format!("Iosevka, Menlo, {DEFAULT_MONO}")
        )
    );
    let theme = appearance.theme(LIGHT);
    assert_eq!(
        theme.mode,
        Mode::Dark,
        "an explicit mode ignores the system"
    );
    assert_eq!(theme.surface.window, Rgba::rgb(0x10, 0x14, 0x18));
    assert_eq!(theme.status.error, Rgba::rgb(0xff, 0x55, 0x55));
    assert!((theme.type_scale.ui_size - 15.0).abs() < f32::EPSILON);
    assert!((theme.type_scale.code_size - 12.0).abs() < f32::EPSILON);
    assert!((theme.type_scale.terminal_size - 14.0).abs() < f32::EPSILON);
    assert_eq!(
        theme.type_scale.terminal_family,
        Some(format!("Berkeley Mono, {DEFAULT_MONO}").as_str())
    );
    assert!((theme.type_scale.factor(Family::Sans) - 15.0 / 13.0).abs() < 1e-6);
}

/// Electron's settings form could not edit an inline `colors = { .. }`
/// table and locked itself. A real parser reads both spellings alike.
#[test]
fn colours_written_as_an_inline_table_or_with_quoted_keys_read_the_same() {
    let section = from_toml("[customization.view.colors]\naccent = \"#224466\"\n");
    let inline = from_toml("[customization.view]\ncolors = { accent = \"#224466\" }\n");
    let quoted = from_toml("[customization.view.colors]\n\"accent\" = \"#224466\"\n");
    assert_eq!(section, inline);
    assert_eq!(section, quoted);
    assert_eq!(
        section.colors.get(ColorKey::Accent),
        Some(Rgba::rgb(0x22, 0x44, 0x66))
    );
}

#[test]
fn a_set_accent_colour_wins_over_the_preset_in_both_modes() {
    let appearance = from_toml(
        "[customization.view]\naccent_color = \"mauve\"\n\n[customization.view.colors]\naccent = \"#224466\"\n",
    );
    assert_eq!(appearance.accent, AccentChoice::Preset(Accent::Mauve));
    for system in [DARK, LIGHT] {
        let theme = appearance.theme(system);
        assert_eq!(theme.accent.fill, Rgba::rgb(0x22, 0x44, 0x66));
        assert!(theme.accent.fill.contrast(theme.accent.on_fill) >= 4.5);
    }
}

#[test]
fn a_preset_accent_adapts_to_the_mode() {
    let appearance = from_toml("[customization.view]\naccent_color = \"sage\"\n");
    assert_eq!(
        appearance.theme(DARK).accent.fill,
        Accent::Sage.fill(Mode::Dark)
    );
    assert_eq!(
        appearance.theme(LIGHT).accent.fill,
        Accent::Sage.fill(Mode::Light)
    );
}

#[test]
fn reduced_motion_comes_from_the_system_not_from_settings() {
    let appearance = Appearance::default();
    let reduced = System {
        reduced_motion: true,
        ..DARK
    };
    assert!(appearance.theme(DARK).motion.loops);
    assert!(!appearance.theme(reduced).motion.loops);
}

#[test]
fn blank_fonts_and_out_of_range_numbers_fall_back_or_clamp() {
    let view = ViewSettings {
        ui_font: Some("   ".to_owned()),
        ui_font_size: Some(200),
        code_font_size: Some(2),
        terminal_scrollback: Some(7),
        ..ViewSettings::default()
    };
    let appearance = Appearance::from_view(&view);
    assert_eq!(appearance.fonts.ui.family, None);
    assert_eq!(appearance.fonts.ui.size, 32);
    assert_eq!(appearance.fonts.code.size, 9);
    assert_eq!(appearance.terminal_scrollback, 100);
    assert_eq!(appearance.fonts.terminal, Font::default());
}

/// The look is remembered on this device so the first frame matches it.
#[test]
fn the_look_survives_being_saved_and_read_back() {
    let appearance = from_toml(
        "[customization.view]\ntheme = \"light\"\naccent_color = \"#336699\"\nui_font = \"Avenir\"\n\n[customization.view.colors]\ntext = \"#111111\"\n",
    );
    let json = serde_json::to_string(&appearance).unwrap();
    assert_eq!(
        serde_json::from_str::<Appearance>(&json).unwrap(),
        appearance
    );
    assert_eq!(
        serde_json::from_str::<Appearance>("{}").unwrap(),
        Appearance::default()
    );
}
