//! Renders the token sheets a reviewer looks at:
//! `target/rune-snapshots/tokens-*.png`.

use crate::settings::Appearance;
use crate::testing::render_token_sheet;
use crate::theme::{Accent, AccentChoice, ColorKey, Density, Mode, Rgba, System, Theme, TypeScale};

const PROMISED: [&str; 12] = [
    "token-sheet",
    "token-surface.window",
    "token-surface.muted",
    "token-overlay.hover_soft",
    "token-text.label",
    "token-accent.ring",
    "token-status.error",
    "token-git.merged",
    "token-tier.olympian",
    "token-workspace.blocked",
    "type-TERMINAL",
    "density-density.row",
];

fn render(name: &str, title: &str, theme: &Theme) {
    let sheet = render_token_sheet(name, title, theme);
    assert!(sheet.path.exists());
    for key in PROMISED {
        assert!(
            sheet.keys.iter().any(|have| have == key),
            "{name} lacks {key}"
        );
    }
    assert_eq!(
        sheet.ground, theme.surface.window,
        "{name}: the sheet's ground"
    );
}

#[test]
fn every_accent_has_a_dark_and_a_light_sheet() {
    for mode in [Mode::Dark, Mode::Light] {
        for accent in Accent::ALL {
            let theme = Theme::resolve(mode, AccentChoice::Preset(accent), Density::Compact);
            let mode_name = format!("{mode:?}").to_lowercase();
            render(
                &format!("tokens-{mode_name}-{}", accent.name()),
                &format!("{mode_name} / {} / compact", accent.name()),
                &theme,
            );
        }
    }
}

#[test]
fn every_density_has_a_sheet() {
    for density in Density::ALL {
        let theme = Theme::resolve(Mode::Dark, AccentChoice::default(), density);
        render(
            &format!("tokens-density-{}", density.name()),
            &format!("dark / champagne / {}", density.name()),
            &theme,
        );
    }
}

#[test]
fn a_customised_look_has_a_sheet() {
    let mut appearance = Appearance {
        accent: AccentChoice::Custom(Rgba::rgb(0x2f, 0x6f, 0xb5)),
        density: Density::Cozy,
        ..Appearance::default()
    };
    appearance
        .colors
        .set(ColorKey::Background, Rgba::rgb(0x0d, 0x14, 0x1c));
    appearance
        .colors
        .set(ColorKey::Surface, Rgba::rgb(0x12, 0x1b, 0x26));
    appearance
        .colors
        .set(ColorKey::Danger, Rgba::rgb(0xff, 0x7a, 0x90));
    appearance.fonts.ui.size = 16;
    appearance.fonts.code.size = 15;
    let theme = appearance.theme(System {
        dark: true,
        reduced_motion: true,
    });
    assert!(!theme.motion.loops);
    render(
        "tokens-custom",
        "dark / custom accent and colours / cozy / 16 pt / reduced motion",
        &theme,
    );
}

#[test]
fn larger_text_makes_a_taller_sheet_row() {
    let base = Theme::default();
    let large = base.with_type_scale(TypeScale {
        ui_size: 20.0,
        ..TypeScale::DEFAULT
    });
    assert!(large.density.row > base.density.row);
    render(
        "tokens-large-text",
        "dark / champagne / compact / 20 pt",
        &large,
    );
}
