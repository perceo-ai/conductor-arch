//! The rows of the Appearance section, and where each one is kept in
//! `[customization.view]` and `[customization.view.colors]`.
//!
//! The rows with a field are data: the page, search and save all follow
//! [`FIELDS`].

use crate::settings::{DEFAULT_SCROLLBACK, SCROLLBACK_RANGE, SettingKey, SettingValue};
use crate::strings::appearance as copy;
use crate::theme::typography::{BASE_SIZE, DEFAULT_MONO, DEFAULT_SANS, SIZE_RANGE};
use crate::theme::{ColorKey, Rgba};

const VIEW: &[&str] = &["customization", "view"];
const COLORS: &[&str] = &["customization", "view", "colors"];

pub const THEME: SettingKey = SettingKey::new(VIEW, "theme");
pub const DENSITY: SettingKey = SettingKey::new(VIEW, "density");
/// A preset's name, or the custom color again for readers that look here.
pub const ACCENT: SettingKey = SettingKey::new(VIEW, "accent_color");

pub const THEME_ROW: &str = "theme";
pub const DENSITY_ROW: &str = "density";
pub const ACCENT_ROW: &str = "accent";
/// The field that holds a custom accent.
pub const CUSTOM_ACCENT_ROW: &str = "color-accent";

/// The titled groups of field rows, in page order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Colors,
    Fonts,
    Terminal,
}

impl Group {
    pub const ALL: [Self; 3] = [Self::Colors, Self::Fonts, Self::Terminal];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Colors => copy::COLORS,
            Self::Fonts => copy::FONTS,
            Self::Terminal => copy::TERMINAL,
        }
    }
}

/// What a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A hex color that replaces one token.
    Color(ColorKey),
    /// A list of font names; `default` is what is used while it is empty.
    Font { default: &'static str },
    /// A whole number in a range.
    Number {
        range: (i64, i64),
        default: i64,
    },
}

/// One row with a field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub id: &'static str,
    pub title: &'static str,
    /// Empty when the title says it all.
    pub detail: &'static str,
    pub group: Group,
    pub key: SettingKey,
    pub kind: Kind,
}

/// A field's text, read as its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// Empty: the built-in look applies.
    Unset,
    Set(SettingValue),
    /// Not something this row can hold.
    Invalid,
}

impl Field {
    /// What `text` means in this field.
    #[must_use]
    pub fn value(&self, text: &str) -> Value {
        let text = text.trim();
        if text.is_empty() {
            return Value::Unset;
        }
        match self.kind {
            // Lower case, as the previous app wrote them.
            Kind::Color(_) => Rgba::from_hex(text).map_or(Value::Invalid, |_| {
                Value::Set(SettingValue::Text(text.to_lowercase()))
            }),
            Kind::Font { .. } => Value::Set(SettingValue::Text(text.to_owned())),
            Kind::Number { range: (smallest, largest), .. } => text
                .parse()
                .ok()
                .filter(|number| (smallest..=largest).contains(number))
                .map_or(Value::Invalid, |number| Value::Set(SettingValue::Integer(number))),
        }
    }

    /// What to tell the person when the field holds something else.
    #[must_use]
    pub fn problem(&self) -> String {
        match self.kind {
            Kind::Number { range: (smallest, largest), .. } => copy::not_in_range(smallest, largest),
            Kind::Color(_) | Kind::Font { .. } => {
                copy::not_a_color(&crate::theme::Theme::default_dark().accent.fill.to_hex())
            }
        }
    }
}

const fn color(id: &'static str, key: ColorKey) -> Field {
    Field {
        id,
        title: copy::color(key),
        detail: match key {
            ColorKey::Accent => copy::CUSTOM_ACCENT_DETAIL,
            _ => "",
        },
        group: Group::Colors,
        key: SettingKey::new(COLORS, key.name()),
        kind: Kind::Color(key),
    }
}

const fn font(
    id: &'static str,
    title: &'static str,
    detail: &'static str,
    key: &'static str,
    default: &'static str,
) -> Field {
    Field {
        id,
        title,
        detail,
        group: Group::Fonts,
        key: SettingKey::new(VIEW, key),
        kind: Kind::Font { default },
    }
}

// `From` cannot be called while building a constant.
#[allow(clippy::cast_lossless, clippy::cast_possible_truncation)]
const fn size(id: &'static str, title: &'static str, key: &'static str) -> Field {
    let default = BASE_SIZE as i64;
    Field {
        id,
        title,
        detail: copy::SIZE_DETAIL,
        group: Group::Fonts,
        key: SettingKey::new(VIEW, key),
        kind: Kind::Number {
            range: (SIZE_RANGE.0 as i64, SIZE_RANGE.1 as i64),
            default,
        },
    }
}

/// Every row with a field, in page order. The colors are in the order of
/// [`ColorKey::ALL`].
#[allow(clippy::cast_lossless)]
pub const FIELDS: [Field; 23] = [
    color("color-background", ColorKey::Background),
    color("color-surface", ColorKey::Surface),
    color("color-surface-raised", ColorKey::SurfaceRaised),
    color("color-surface-muted", ColorKey::SurfaceMuted),
    color("color-hover", ColorKey::Hover),
    color("color-hover-soft", ColorKey::HoverSoft),
    color("color-border", ColorKey::Border),
    color("color-border-strong", ColorKey::BorderStrong),
    color("color-text", ColorKey::Text),
    color("color-text-strong", ColorKey::TextStrong),
    color("color-text-muted", ColorKey::TextMuted),
    color(CUSTOM_ACCENT_ROW, ColorKey::Accent),
    color("color-accent-text", ColorKey::AccentFg),
    color("color-success", ColorKey::Success),
    color("color-warning", ColorKey::Warning),
    color("color-danger", ColorKey::Danger),
    font("ui-font", copy::UI_FONT, copy::UI_FONT_DETAIL, "ui_font", DEFAULT_SANS),
    size("ui-font-size", copy::UI_FONT_SIZE, "ui_font_size"),
    font("code-font", copy::CODE_FONT, copy::CODE_FONT_DETAIL, "code_font", DEFAULT_MONO),
    size("code-font-size", copy::CODE_FONT_SIZE, "code_font_size"),
    font(
        "terminal-font",
        copy::TERMINAL_FONT,
        copy::TERMINAL_FONT_DETAIL,
        "terminal_font",
        DEFAULT_MONO,
    ),
    size("terminal-font-size", copy::TERMINAL_FONT_SIZE, "terminal_font_size"),
    Field {
        id: "scrollback",
        title: copy::SCROLLBACK,
        detail: copy::SCROLLBACK_DETAIL,
        group: Group::Terminal,
        key: SettingKey::new(VIEW, "terminal_scrollback"),
        kind: Kind::Number {
            range: (SCROLLBACK_RANGE.0 as i64, SCROLLBACK_RANGE.1 as i64),
            default: DEFAULT_SCROLLBACK as i64,
        },
    },
];

/// The field with this id.
#[cfg(test)]
#[must_use]
pub fn find(id: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|field| field.id == id)
}

#[cfg(test)]
mod tests {
    use super::{FIELDS, Kind, Value, find};
    use crate::settings::SettingValue;
    use crate::theme::ColorKey;

    #[test]
    fn every_color_has_one_row_under_its_settings_key() {
        let colors: Vec<ColorKey> = FIELDS
            .iter()
            .filter_map(|field| match field.kind {
                Kind::Color(key) => {
                    assert_eq!(field.key.key, key.name());
                    assert_eq!(field.key.tables, ["customization", "view", "colors"]);
                    Some(key)
                }
                Kind::Font { .. } | Kind::Number { .. } => None,
            })
            .collect();
        assert_eq!(colors, ColorKey::ALL);
        let mut ids: Vec<&str> = FIELDS.iter().map(|field| field.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), FIELDS.len(), "ids are unique");
    }

    #[test]
    fn a_field_reads_its_text_as_its_kind() {
        let color = find("color-danger").unwrap();
        assert_eq!(color.value("  "), Value::Unset);
        assert_eq!(
            color.value(" #AA0000 "),
            Value::Set(SettingValue::Text("#aa0000".into()))
        );
        assert_eq!(color.value("red"), Value::Invalid);
        assert!(color.problem().contains('#'));

        let size = find("ui-font-size").unwrap();
        assert_eq!(size.value("14"), Value::Set(SettingValue::Integer(14)));
        assert_eq!(size.value("8"), Value::Invalid);
        assert_eq!(size.value("33"), Value::Invalid);
        assert_eq!(size.value("big"), Value::Invalid);
        assert!(size.problem().contains("9 to 32"));

        let scrollback = find("scrollback").unwrap();
        assert_eq!(scrollback.value("100000"), Value::Set(SettingValue::Integer(100_000)));
        assert_eq!(scrollback.value("99"), Value::Invalid);

        let font = find("code-font").unwrap();
        assert_eq!(
            font.value(" Fira Code, monospace "),
            Value::Set(SettingValue::Text("Fira Code, monospace".into()))
        );
    }
}
