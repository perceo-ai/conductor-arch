//! The one settings row: a title, a line saying what it does, an optional
//! note about where its value comes from, and the control at the trailing
//! edge. Every section draws its rows with this, so they line up and read
//! the same to a screen reader.
//!
//! The control must carry the row's title as its label
//! (`.label(title)` on the kit builder): the row groups them visually, the
//! label ties them for a screen reader.

use rune::{El, col, row};
use rune_kit::Switch;

use crate::state::AppState;
use crate::theme::{radius, size, space, typography};
use crate::ui::{StatusTone, Ui, label, status_pill};

/// The key of the row with this id. Search results scroll to it.
#[must_use]
pub fn key(id: &str) -> String {
    format!("setting-{id}")
}

pub struct SettingRow {
    id: String,
    title: String,
    detail: Option<String>,
    note: Option<(StatusTone, String)>,
    problem: Option<String>,
    found: bool,
    trailing: Vec<El>,
}

impl SettingRow {
    #[must_use]
    pub fn new(id: &str, title: &str) -> Self {
        Self {
            id: id.to_owned(),
            title: title.to_owned(),
            detail: None,
            note: None,
            problem: None,
            found: false,
            trailing: Vec::new(),
        }
    }

    /// One line under the title saying what the setting does.
    #[must_use]
    pub fn detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_owned());
        self
    }

    /// A pill beside the title: where the value comes from, or that it is
    /// not saved.
    #[must_use]
    pub fn note(mut self, tone: StatusTone, text: &str) -> Self {
        self.note = Some((tone, text.to_owned()));
        self
    }

    /// What is wrong with the value, shown under the row and read out.
    #[must_use]
    pub fn problem(mut self, problem: Option<&str>) -> Self {
        self.problem = problem.map(str::to_owned);
        self
    }

    /// Mark the row as the one a search result led to.
    #[must_use]
    pub const fn found(mut self, found: bool) -> Self {
        self.found = found;
        self
    }

    /// A small button after the control, such as "reset".
    #[must_use]
    pub fn trailing(mut self, button: El) -> Self {
        self.trailing.push(button);
        self
    }

    /// `control` sits at the trailing edge. Give it the row's title as its
    /// label.
    #[must_use]
    pub fn build(self, ui: &Ui, control: El) -> El {
        let theme = &ui.theme;
        let title = label(&self.title, typography::BODY_STRONG, theme.text.heading).truncate();
        let heading = row().items_center().gap(space::MD).child(title);
        let heading = match &self.note {
            Some((tone, text)) => heading.child(
                status_pill(ui, *tone, text).key(format!("setting-{}-source", self.id)),
            ),
            None => heading,
        };
        let words = col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .gap(space::HAIR)
            .child(heading);
        let words = match &self.detail {
            Some(detail) => words.child(label(detail, typography::SMALL, theme.text.label).wrap()),
            None => words,
        };
        // Always in the tree, so a screen reader hears a problem appear.
        let problem = match &self.problem {
            Some(problem) => label(problem, typography::SMALL, theme.status.error).wrap(),
            None => row(),
        }
        .role("status")
        .live_region(rune::LiveRegion::Polite)
        .key(format!("setting-{}-problem", self.id));
        let built = col()
            .w_full()
            .gap(space::XS)
            .padding(space::LG)
            .radius(radius::MD)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(space::LG)
                    .child(words)
                    .child(control)
                    .children(self.trailing),
            )
            .child(problem)
            .role("group")
            .label(self.title)
            .key(key(&self.id));
        if self.found {
            built
                .fill(theme.accent.wash_soft.into())
                .border(size::BORDER, theme.accent.edge.into())
        } else {
            built
        }
    }
}

/// A switch for a row. The row's title is its name; it is not drawn a
/// second time beside the switch.
pub fn switch(
    ui: &Ui,
    key: &str,
    title: &str,
    on: bool,
    on_toggle: impl Fn(&mut AppState) + 'static,
) -> El {
    Switch::new(on)
        .key(key)
        .label(title)
        .hide_label()
        .on_toggle(on_toggle)
        .build(&ui.kit)
        .h(size::ICON_BUTTON)
}

/// A titled group of rows.
#[must_use]
pub fn group(ui: &Ui, title: &str, rows: Vec<El>) -> El {
    let theme = &ui.theme;
    col()
        .w_full()
        .gap(space::SM)
        .child(label(title, typography::OVERLINE, theme.text.faint).role("heading"))
        .child(
            col()
                .w_full()
                .padding(space::XS)
                .radius(radius::LG)
                .fill(theme.surface.raised.into())
                .border(size::BORDER, theme.border.hairline.into())
                .children(rows),
        )
}
