//! The half of the token sheet that is not colour: type, density, radii,
//! elevation and motion.

use rune::{El, col, el, row};

use super::{label, section};
use crate::theme::{Shadow, Theme, radius, size, space, typography};

pub(super) fn type_scale(theme: &Theme) -> El {
    let scale = theme.type_scale;
    let rows = typography::ALL
        .into_iter()
        .map(|(name, style)| {
            let drawn = style.scaled(scale);
            label(
                &format!("{name}  {:.1}", drawn.size),
                style,
                theme.text.heading,
            )
            .key(format!("type-{name}"))
        })
        .collect();
    section(theme, "Type scale", rows)
}

pub(super) fn density(theme: &Theme) -> El {
    let density = theme.density;
    let bar = |name: &str, height: f32| {
        row()
            .h(height)
            .px(space::MD)
            .items_center()
            .radius(radius::SM)
            .fill(theme.overlay.selected.over(theme.surface.panel).into())
            .child(label(
                &format!("{name}  {height:.0}"),
                typography::BODY,
                theme.text.body,
            ))
            .key(format!("density-{name}"))
    };
    section(
        theme,
        &format!("Density: {}", density.density.name()),
        vec![
            bar("density.row", density.row),
            bar("density.nav_row", density.nav_row),
            bar("density.section_header", density.section_header),
            el().padding(density.card_padding)
                .radius(radius::MD)
                .fill(theme.surface.raised.into())
                .child(label(
                    &format!("density.card_padding  {:.0}", density.card_padding),
                    typography::BODY,
                    theme.text.body,
                )),
        ],
    )
}

pub(super) fn radii(theme: &Theme) -> El {
    let chip = |name: &str, value: f32| {
        el().px(space::MD)
            .py(space::SM)
            .radius(value)
            .fill(theme.surface.raised.into())
            .border(size::BORDER, theme.border.strong.into())
            .child(label(name, typography::CAPTION, theme.text.body))
    };
    section(
        theme,
        "Radius",
        vec![
            row()
                .gap(space::MD)
                .child(chip("XS", radius::XS))
                .child(chip("SM", radius::SM))
                .child(chip("MD", radius::MD))
                .child(chip("LG", radius::LG))
                .child(chip("PILL", radius::PILL)),
        ],
    )
}

pub(super) fn elevation(theme: &Theme) -> El {
    let card = |name: &str, shadow: Shadow| {
        shadow.apply(
            el().px(space::LG)
                .py(space::MD)
                .radius(radius::MD)
                .fill(theme.surface.overlay.into())
                .child(label(name, typography::CAPTION, theme.text.body)),
        )
    };
    section(
        theme,
        "Shadow",
        vec![
            row()
                .gap(space::XL)
                .padding(space::MD)
                .child(card("low", theme.shadow.low))
                .child(card("card", theme.shadow.card))
                .child(card("popover", theme.shadow.popover))
                .child(card("dialog", theme.shadow.dialog)),
        ],
    )
}

pub(super) fn motion(theme: &Theme) -> El {
    let motion = theme.motion;
    let line = |name: &str, seconds: f32| {
        label(
            &format!("{name}  {:.0} ms", seconds * 1000.0),
            typography::CODE_SMALL,
            theme.text.body,
        )
    };
    let loops = if motion.loops {
        "loops run"
    } else {
        "loops held still"
    };
    section(
        theme,
        "Motion",
        vec![
            col()
                .gap(space::HAIR)
                .child(line("motion.instant", motion.instant))
                .child(line("motion.fast", motion.fast))
                .child(line("motion.base", motion.base))
                .child(line("motion.slow", motion.slow))
                .child(line("motion.stagger", motion.stagger))
                .child(line("motion.cycle", motion.cycle))
                .child(label(loops, typography::CODE_SMALL, theme.text.label))
                .key("token-motion"),
        ],
    )
}
