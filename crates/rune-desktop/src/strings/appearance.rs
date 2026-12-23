//! The Appearance section of Settings: theme, accent, density, the colors a
//! person may set, fonts and the terminal.

use crate::theme::{Accent, ColorKey, Density, ModePreference};

pub const DETAIL: &str = "How Archductor looks on this computer.";

pub const LOOK: &str = "Look";
pub const COLORS: &str = "Colors";
pub const FONTS: &str = "Fonts";
pub const TERMINAL: &str = "Terminal";

pub const THEME: &str = "Theme";
pub const THEME_DETAIL: &str = "Follow this computer, or stay dark or light.";
pub const SYSTEM: &str = "System";
pub const DARK: &str = "Dark";
pub const LIGHT: &str = "Light";

#[must_use]
pub const fn mode(mode: ModePreference) -> &'static str {
    match mode {
        ModePreference::System => SYSTEM,
        ModePreference::Dark => DARK,
        ModePreference::Light => LIGHT,
    }
}

pub const DENSITY: &str = "Density";
pub const DENSITY_DETAIL: &str = "How much room lists and controls take.";
pub const COMPACT: &str = "Compact";
pub const COZY: &str = "Cozy";
pub const COMFORTABLE: &str = "Comfortable";

#[must_use]
pub const fn density(density: Density) -> &'static str {
    match density {
        Density::Compact => COMPACT,
        Density::Cozy => COZY,
        Density::Comfortable => COMFORTABLE,
    }
}

pub const ACCENT: &str = "Accent";
pub const ACCENT_DETAIL: &str = "Each one has a deeper shade for the light theme.";
pub const CHAMPAGNE: &str = "Champagne";
pub const IVORY: &str = "Ivory";
pub const SAGE: &str = "Sage";
pub const STEEL: &str = "Steel";
pub const MAUVE: &str = "Mauve";
/// The accent choice that is a color of the person's own.
pub const CUSTOM: &str = "Custom";

#[must_use]
pub const fn accent(accent: Accent) -> &'static str {
    match accent {
        Accent::Champagne => CHAMPAGNE,
        Accent::Ivory => IVORY,
        Accent::Sage => SAGE,
        Accent::Steel => STEEL,
        Accent::Mauve => MAUVE,
    }
}

pub const COLORS_HINT: &str =
    "A color set here is used as written in both the dark and the light theme.";
pub const CUSTOM_ACCENT: &str = "Custom accent";
pub const CUSTOM_ACCENT_DETAIL: &str = "Used in place of the accent chosen above.";

/// The row title for one of the sixteen colors.
#[must_use]
pub const fn color(key: ColorKey) -> &'static str {
    match key {
        ColorKey::Background => "Background",
        ColorKey::Surface => "Surface",
        ColorKey::SurfaceRaised => "Raised surface",
        ColorKey::SurfaceMuted => "Muted surface",
        ColorKey::Hover => "Hover",
        ColorKey::HoverSoft => "Soft hover",
        ColorKey::Border => "Border",
        ColorKey::BorderStrong => "Strong border",
        ColorKey::Text => "Text",
        ColorKey::TextStrong => "Strong text",
        ColorKey::TextMuted => "Muted text",
        ColorKey::Accent => CUSTOM_ACCENT,
        ColorKey::AccentFg => "Text on the accent",
        ColorKey::Success => "Success",
        ColorKey::Warning => "Warning",
        ColorKey::Danger => "Danger",
    }
}

/// Why a color was refused. `example` is a color written the right way.
#[must_use]
pub fn not_a_color(example: &str) -> String {
    format!("Use a hex color such as {example}.")
}

pub const UI_FONT: &str = "Interface font";
pub const UI_FONT_DETAIL: &str = "A list of font names. The first one installed is used.";
pub const UI_FONT_SIZE: &str = "Interface font size";
pub const CODE_FONT: &str = "Code font";
pub const CODE_FONT_DETAIL: &str = "For code, diffs and file contents.";
pub const CODE_FONT_SIZE: &str = "Code font size";
pub const TERMINAL_FONT: &str = "Terminal font";
pub const TERMINAL_FONT_DETAIL: &str = "Leave empty to use the code font.";
pub const TERMINAL_FONT_SIZE: &str = "Terminal font size";
pub const SIZE_DETAIL: &str = "In points, from 9 to 32.";
pub const SCROLLBACK: &str = "Scrollback";
pub const SCROLLBACK_DETAIL: &str = "Lines kept in each new terminal, from 100 to 100,000.";

/// Why a number was refused.
#[must_use]
pub fn not_in_range(smallest: i64, largest: i64) -> String {
    format!("Enter a whole number from {smallest} to {largest}.")
}

/// The button that stops setting one row.
#[must_use]
pub fn reset(title: &str) -> String {
    format!("Reset {}", lower_first(title))
}

fn lower_first(title: &str) -> String {
    let mut letters = title.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(letters).collect()
    })
}

pub const NOT_SAVED: &str = "Not saved yet";
pub const SAVE: &str = "Save";
pub const SAVING: &str = "Saving…";
pub const DISCARD: &str = "Discard";
pub const SAVED: &str = "Appearance saved";
pub const SAVE_FAILED: &str = "The appearance could not be saved";
pub const NOTHING_TO_SAVE: &str = "No changes";
pub const PREVIEW_HINT: &str = "Changes are previewed as you make them, and kept once you save.";
pub const FIX_FIRST: &str = "Fix the marked rows before saving";
pub const LOAD_FAILED: &str = "The appearance could not be loaded";
pub const FILE_UNREADABLE: &str = "The settings file could not be read";

/// The line beside Save: `2 changes not saved`.
#[must_use]
pub fn unsaved(count: usize) -> String {
    format!("{} not saved", super::count(count, "change", "changes"))
}
