//! The look a person chose, as typed values.

use archductor_core::settings::ViewSettings;

use crate::theme::{Accent, AccentChoice, Density, ModePreference, Rgba, Theme};

/// Mode, accent and density. Defaults are the product's: follow the system,
/// Champagne, compact.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Appearance {
    pub mode: ModePreference,
    pub accent: AccentChoice,
    pub density: Density,
}

impl Appearance {
    /// Parse the daemon's saved view settings. Anything unset or unreadable
    /// falls back to the default for that field alone.
    #[must_use]
    pub fn from_view(view: &ViewSettings) -> Self {
        Self {
            mode: view.theme.as_deref().and_then(mode).unwrap_or_default(),
            accent: view
                .accent_color
                .as_deref()
                .and_then(accent)
                .unwrap_or_default(),
            density: view
                .density
                .as_deref()
                .and_then(density)
                .unwrap_or_default(),
        }
    }

    /// The tokens to draw with, given what the OS reports.
    #[must_use]
    pub const fn theme(self, system_dark: bool) -> Theme {
        Theme::resolve(self.mode.resolve(system_dark), self.accent, self.density)
    }
}

fn mode(name: &str) -> Option<ModePreference> {
    match name.trim().to_ascii_lowercase().as_str() {
        "system" => Some(ModePreference::System),
        "dark" => Some(ModePreference::Dark),
        "light" => Some(ModePreference::Light),
        _ => None,
    }
}

/// `accent_color` holds a preset name or a hex colour.
fn accent(value: &str) -> Option<AccentChoice> {
    let value = value.trim();
    Accent::from_name(value)
        .map(AccentChoice::Preset)
        .or_else(|| Rgba::from_hex(value).map(AccentChoice::Custom))
}

fn density(name: &str) -> Option<Density> {
    match name.trim().to_ascii_lowercase().as_str() {
        "compact" => Some(Density::Compact),
        "cozy" => Some(Density::Cozy),
        "comfortable" => Some(Density::Comfortable),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::settings::ViewSettings;

    use super::Appearance;
    use crate::theme::{Accent, AccentChoice, Density, Mode, ModePreference, Rgba};

    #[test]
    fn unset_settings_are_the_product_defaults() {
        let appearance = Appearance::from_view(&ViewSettings::default());
        assert_eq!(appearance, Appearance::default());
        assert_eq!(appearance.accent, AccentChoice::Preset(Accent::Champagne));
        assert_eq!(appearance.theme(true).mode, Mode::Dark);
        assert_eq!(appearance.theme(false).mode, Mode::Light);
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
    fn a_hex_accent_is_a_custom_colour() {
        let view = ViewSettings {
            accent_color: Some("#336699".to_owned()),
            ..ViewSettings::default()
        };
        assert_eq!(
            Appearance::from_view(&view).accent,
            AccentChoice::Custom(Rgba::rgb(0x33, 0x66, 0x99))
        );
    }
}
