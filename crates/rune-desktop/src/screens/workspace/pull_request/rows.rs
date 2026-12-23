//! One line of the Checks panel: a check or a workflow run and how it went.

use rune::{El, Icon, Tx, icon, row};
use rune_kit::Spinner;

use crate::domain::pull_request::Outcome;
use crate::os;
use crate::state::AppState;
use crate::strings::pull_request::checks as copy;
use crate::theme::{Rgba, Theme, size, space, typography};
use crate::ui::{self, Ui, icons};

/// What one row says.
pub struct Row<'a> {
    pub key: String,
    pub name: &'a str,
    /// Something quiet after the name: a run's number.
    pub detail: Option<String>,
    pub outcome: Outcome,
    /// The outcome in words.
    pub result: String,
    /// Where the row opens in the browser, and what the button is called.
    pub link: Option<(&'a str, String)>,
}

pub fn view(ui: &Ui, row_data: Row<'_>) -> El {
    let theme = &ui.theme;
    let Row {
        key,
        name,
        detail,
        outcome,
        result,
        link,
    } = row_data;
    let words = row()
        .items_center()
        .gap(space::MD)
        .grow(1.0)
        .shrink()
        .child(glyph(ui, outcome))
        .child(ui::label(name, typography::BODY, theme.text.body).truncate())
        .children(detail.map(|detail| ui::label(&detail, typography::SMALL, theme.text.faint)));
    let open = link.map(|(url, label)| {
        let url = url.to_owned();
        ui::icon_button(&icons::EXTERNAL, &label)
            .on_press(move |app: &mut AppState, tx: &mut Tx| os::open::open_url(app, tx, &url))
            .build(&ui.kit)
            .key(format!("{key}-open"))
    });
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .h(theme.density.row)
        .child(words)
        .child(ui::label(&result, typography::SMALL, color(theme, outcome)))
        .children(open)
        .role("listitem")
        .label(copy::row(name, &result))
        .key(key)
}

/// A quiet line where rows would be: loading, empty, or failed.
pub fn note(ui: &Ui, text: &str, key: &'static str) -> El {
    ui::label(text, typography::SMALL, ui.theme.text.label)
        .wrap()
        .key(key)
}

fn glyph(ui: &Ui, outcome: Outcome) -> El {
    let theme = &ui.theme;
    let tint = color(theme, outcome);
    if outcome == Outcome::Running && theme.motion.loops {
        return Spinner::new()
            .size(size::ICON)
            .color(tint.into())
            .build(&ui.kit);
    }
    icon(shape(outcome), size::ICON).color(tint.into())
}

const fn shape(outcome: Outcome) -> &'static Icon {
    match outcome {
        Outcome::Passed => &icons::CIRCLE_CHECK,
        Outcome::Failed => &icons::CIRCLE_X,
        Outcome::Running => &icons::LOADER_CIRCLE,
        Outcome::Skipped | Outcome::Cancelled => &icons::CIRCLE_SLASH,
        Outcome::Unknown => &icons::CIRCLE_DASHED,
    }
}

const fn color(theme: &Theme, outcome: Outcome) -> Rgba {
    match outcome {
        Outcome::Passed => theme.status.success,
        Outcome::Failed => theme.status.error,
        Outcome::Running => theme.git.running,
        Outcome::Skipped | Outcome::Cancelled | Outcome::Unknown => theme.text.label,
    }
}
