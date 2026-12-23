//! The token sheet: every token drawn once, for one theme. It is how a
//! person checks a palette by eye, and how a reviewer sees what a change to
//! this module did. The tests render it for each mode, accent and density.

mod colors;
mod scales;

use rune::{El, col, el, row, text};

use super::typography::{self, TextStyle};
use super::{Rgba, Theme, radius, size, space};

/// The size the sheet is laid out for, in points.
pub const SIZE: (f32, f32) = (1280.0, 1240.0);

const SWATCH: (f32, f32) = (132.0, 44.0);
/// Three columns and their two gaps fill the sheet inside its padding.
const COLUMN: f32 = (SIZE.0 - space::XXL * 4.0) / 3.0;

/// The whole sheet. `title` names what is being shown: "dark / Champagne".
#[must_use]
pub fn view(theme: &Theme, title: &str) -> El {
    let columns = row()
        .gap(space::XXL)
        .child(column(vec![
            colors::surfaces(theme),
            colors::text_ramp(theme),
        ]))
        .child(column(vec![
            colors::status(theme),
            colors::git_states(theme),
            colors::tiers(theme),
            colors::workspace_states(theme),
            colors::diff(theme),
            colors::syntax(theme),
            colors::terminal(theme),
        ]))
        .child(column(vec![
            scales::type_scale(theme),
            scales::density(theme),
            scales::radii(theme),
            scales::elevation(theme),
            scales::motion(theme),
            colors::accent(theme),
        ]));
    col()
        .w_full()
        .h_full()
        .fill(theme.surface.window.into())
        .padding(space::XXL)
        .gap(space::XL)
        .child(label(title, typography::DISPLAY, theme.text.heading))
        .child(columns)
        .key("token-sheet")
}

fn column(sections: Vec<El>) -> El {
    col().w(COLUMN).gap(space::XL).children(sections)
}

fn label(content: &str, style: TextStyle, color: Rgba) -> El {
    text(content.to_owned())
        .font(style.into())
        .color(color.into())
}

/// A titled group of rows.
fn section(theme: &Theme, name: &str, rows: Vec<El>) -> El {
    col()
        .gap(space::SM)
        .child(label(name, typography::OVERLINE, theme.text.label))
        .children(rows)
}

/// A colour chip beside its token name and value.
fn swatch(theme: &Theme, name: &str, color: Rgba, backdrop: Rgba) -> El {
    let chip = el()
        .size(SWATCH.0, SWATCH.1)
        .radius(radius::SM)
        .fill(backdrop.into())
        .border(size::BORDER, theme.border.hairline.into())
        .child(el().w_full().h_full().radius(radius::SM).fill(color.into()));
    row()
        .gap(space::MD)
        .items_center()
        .child(chip)
        .child(
            col()
                .child(label(name, typography::SMALL, theme.text.body))
                .child(label(
                    &color.to_hex(),
                    typography::CODE_SMALL,
                    theme.text.label,
                )),
        )
        .key(format!("token-{name}"))
}

/// Text in `color` on `backdrop`, with the contrast ratio the pair measures.
fn sample(theme: &Theme, name: &str, color: Rgba, backdrop: Rgba) -> El {
    let ratio = color.over(backdrop).contrast(backdrop);
    row()
        .gap(space::MD)
        .items_center()
        .px(space::MD)
        .h(theme.density.row)
        .radius(radius::SM)
        .fill(backdrop.into())
        .child(label(name, typography::BODY, color))
        .child(el().grow(1.0))
        .child(label(
            &format!("{ratio:.1}:1"),
            typography::CODE_SMALL,
            color,
        ))
        .key(format!("token-{name}"))
}

/// A row of small filled dots with names: one meaning per colour.
fn legend(entries: &[(&str, Rgba)]) -> Vec<El> {
    entries
        .iter()
        .map(|(name, color)| {
            row()
                .gap(space::MD)
                .items_center()
                .child(
                    el().size(size::ICON, size::ICON)
                        .radius(radius::PILL)
                        .fill((*color).into()),
                )
                .child(label(name, typography::BODY, *color))
                .key(format!("token-{name}"))
        })
        .collect()
}

#[cfg(test)]
mod tests;
