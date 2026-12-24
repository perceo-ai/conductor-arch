//! The headings in the sidebar's list, at two levels: a section
//! ("Archductors", "Workspaces") and, under Workspaces, a repository.
//!
//! The levels differ in type, colour and the room around them, so it is
//! clear which rows belong to which heading: a section is set larger than a
//! repository, with more room above it than below. The measurements are
//! [`crate::theme::sidebar`] and the styles are in `theme::typography`.
//!
//! A heading that folds its rows does so on a click. It cannot take keyboard
//! focus: the arrow keys step through the list's rows, and would fold every
//! group they passed.

use rune::{Anim, El, Tx, col, el, icon, row};

use crate::state::AppState;
use crate::theme::{radius, sidebar, size, space, typography};
use crate::ui::{self, Ui, icons};
use crate::update::{Msg, update};

/// Which heading this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Section,
    Repository,
}

/// One heading: its title, the mark that says whether its rows are folded
/// away, and what sits at its end.
pub struct Heading {
    title: String,
    level: Level,
    /// The key in `collapsed_sections` a click toggles, and whether it is
    /// folded now.
    folds: Option<(String, bool)>,
    lead: Option<El>,
    action: Option<El>,
}

impl Heading {
    #[must_use]
    pub fn new(title: &str, level: Level) -> Self {
        Self {
            title: title.to_owned(),
            level,
            folds: None,
            lead: None,
            action: None,
        }
    }

    /// A click folds or unfolds the group saved as `key`.
    #[must_use]
    pub fn folds(mut self, key: &str, folded: bool) -> Self {
        self.folds = Some((key.to_owned(), folded));
        self
    }

    /// What leads the title: a repository's picture.
    #[must_use]
    pub fn lead(mut self, lead: El) -> Self {
        self.lead = Some(lead);
        self
    }

    /// What sits at the end: a small "+" button, a menu button.
    #[must_use]
    pub fn action(mut self, action: El) -> Self {
        self.action = Some(action);
        self
    }

    #[must_use]
    pub fn build(self, ui: &Ui) -> El {
        let theme = &ui.theme;
        let (style, ink, height) = match self.level {
            Level::Section => (
                typography::SIDEBAR_SECTION,
                theme.text.body,
                theme.density.section_header,
            ),
            Level::Repository => (
                typography::SIDEBAR_REPOSITORY,
                theme.text.label,
                theme.density.row,
            ),
        };
        let title = row().gap(space::XS).items_center().shrink().child(
            ui::label(&self.title, style, ink)
                .truncate()
                .shrink()
                .key("heading-title"),
        );
        let title = match &self.folds {
            Some((_, folded)) => {
                let glyph = if *folded {
                    &icons::CHEVRON_RIGHT
                } else {
                    &icons::CHEVRON_DOWN
                };
                title.child(icon(glyph, size::ICON_SM).color(theme.text.faint.into()))
            }
            None => title,
        };
        let title = match self.lead {
            Some(lead) => row()
                .gap(space::SM)
                .items_center()
                .shrink()
                .child(lead)
                .child(title),
            None => title,
        };
        let heading = row()
            .label(self.title)
            .w_full()
            .h(height)
            .px(space::MD)
            .items_center()
            .radius(radius::SM)
            .child(title.a11y_hidden())
            .child(el().grow(1.0).a11y_hidden());
        let heading = match self.action {
            Some(action) => heading.child(action),
            None => heading,
        };
        match self.folds {
            Some((key, folded)) => ui
                .kit
                .interactive(heading.on_press(move |state: &mut AppState, _: &mut Tx| {
                    update(state, Msg::ToggleSection(key.clone()));
                }))
                .role("button")
                .expanded(!folded)
                .hover_motion(Anim::INSTANT, Anim::INSTANT)
                .focusable(false),
            None => heading.role("heading"),
        }
    }
}

/// A heading with its rows under it, as one named group. `rows` is empty
/// while the group is folded. The heading stays at the top of the list
/// while its rows scroll past.
#[must_use]
pub fn group(ui: &Ui, name: &str, level: Level, heading: El, rows: Vec<El>) -> El {
    let (above, below) = match level {
        Level::Section => (sidebar::SECTION_ABOVE, sidebar::SECTION_BELOW),
        Level::Repository => (sidebar::REPOSITORY_ABOVE, sidebar::REPOSITORY_BELOW),
    };
    // Room under the last row of a repository, before the next one.
    let after =
        (level == Level::Repository && !rows.is_empty()).then_some(sidebar::REPOSITORY_AFTER);
    let group = col()
        .role("group")
        .label(name.to_owned())
        .w_full()
        .pt(above)
        .gap(below)
        .motion(ui.kit.motion.disclosure)
        .child(heading.sticky_top(0.0))
        .children(rows);
    match after {
        Some(after) => group.pb(after),
        None => group,
    }
}

/// A section heading whose rows are groups of their own, such as
/// Workspaces over its repositories: the same room around it as
/// [`group`] gives.
#[must_use]
pub fn alone(heading: El) -> El {
    col()
        .w_full()
        .pt(sidebar::SECTION_ABOVE)
        .pb(sidebar::SECTION_BELOW)
        .child(heading)
}
