//! The one searchable list a dialog picks from: GitHub repositories, or a
//! repository's open issues and pull requests.
//!
//! Electron had the same markup twice (`AddProjectForm`, `CreateWorkspaceForm`)
//! with two copies of the loading, error and empty handling.

use rune::{El, ScrollSpec, TextEdit, Tx, col, row};
use rune_kit::{ListRow, Spinner, TextInput};

use super::form::{self, EditLens};
use crate::state::AppState;
use crate::strings::dialogs as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons, label};

/// A list that is read once, when it is first needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetch<T> {
    /// Not asked for yet.
    Idle,
    Loading,
    Ready(Vec<T>),
    /// Why it could not be read, written for people.
    Failed(String),
}

impl<T> Default for Fetch<T> {
    fn default() -> Self {
        Self::Idle
    }
}

impl<T> Fetch<T> {
    /// What was read, or nothing while there is nothing.
    #[must_use]
    pub fn items(&self) -> &[T] {
        match self {
            Self::Ready(items) => items,
            Self::Idle | Self::Loading | Self::Failed(_) => &[],
        }
    }

    #[must_use]
    pub const fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }
}

/// One thing that can be picked.
pub struct Choice {
    /// Names the row's element, `<key>-row-<id>`, and is what `on_pick` gets.
    pub id: String,
    pub title: String,
    pub detail: String,
    /// When it last changed, as the source sent it. Empty when unknown.
    pub changed_at: String,
    /// Two letters drawn where a picture would be.
    pub initials: Option<String>,
}

/// The words a picker needs, so each use reads in its own terms.
pub struct Words<'a> {
    /// The heading above the list, and the list's name for a screen reader.
    pub heading: &'a str,
    pub search_label: &'a str,
    pub search_placeholder: &'a str,
    pub loading: &'a str,
    /// Nothing to pick from at all.
    pub none: &'a str,
    /// Nothing matches the search.
    pub no_match: &'a str,
}

pub struct Picker<'a> {
    pub key: &'a str,
    pub words: Words<'a>,
    pub filter: &'a TextEdit,
    /// How many there are before the search narrows them.
    pub total: usize,
    pub choices: Vec<Choice>,
    pub selected: Option<&'a str>,
    /// Loading, failed or ready; the rows come from `choices`.
    pub loading: bool,
    pub failure: Option<&'a str>,
    /// A validation error for the list as a whole: nothing was picked.
    pub error: Option<&'a str>,
}

impl Picker<'_> {
    /// `on_pick` gets the id of the row pressed; pressing the selected row
    /// again clears the selection, which arrives as `None`.
    pub fn build(
        self,
        ui: &Ui,
        filter_lens: impl EditLens,
        on_pick: impl Fn(&mut AppState, Option<&str>) + Clone + 'static,
        on_reload: impl Fn(&mut AppState) + 'static,
    ) -> El {
        let theme = &ui.theme;
        let reload = ui::icon_button(&icons::REFRESH, copy::RELOAD)
            .disabled(self.loading)
            .on_press(on_reload)
            .build(&ui.kit)
            .key(format!("{}-reload", self.key));
        let heading = row()
            .w_full()
            .items_center()
            .child(
                label(self.words.heading, typography::BODY_STRONG, theme.text.heading).grow(1.0),
            )
            .child(reload);
        let body = if self.loading {
            row()
                .w_full()
                .items_center()
                .gap(space::MD)
                .padding(space::LG)
                .role("status")
                .label(self.words.loading)
                .child(Spinner::new().size(size::ICON_SM).build(&ui.kit))
                .child(label(self.words.loading, typography::SMALL, theme.text.label))
                .key(format!("{}-loading", self.key))
        } else if let Some(reason) = self.failure {
            form::failure(ui, &format!("{}-failure", self.key), reason)
        } else {
            self.list(ui, filter_lens, on_pick)
        };
        let picker = col().w_full().gap(space::MD).child(heading).child(body);
        match self.error {
            Some(error) => picker.child(
                label(error, typography::SMALL_STRONG, theme.status.error)
                    .role("alert")
                    .label(error)
                    .key(format!("{}-error", self.key)),
            ),
            None => picker,
        }
        .key(self.key)
    }

    fn list(
        &self,
        ui: &Ui,
        filter_lens: impl EditLens,
        on_pick: impl Fn(&mut AppState, Option<&str>) + Clone + 'static,
    ) -> El {
        let theme = &ui.theme;
        let search = TextInput::new(self.filter)
            .label(self.words.search_label)
            .placeholder(self.words.search_placeholder)
            .width(None)
            .on_edit_opt(filter_lens)
            .build(&ui.kit)
            .key(format!("{}-search", self.key));
        let rows: Vec<El> = self
            .choices
            .iter()
            .map(|choice| self.row(ui, choice, on_pick.clone()))
            .collect();
        let list = if rows.is_empty() {
            let words = if self.total == 0 { self.words.none } else { self.words.no_match };
            col()
                .w_full()
                .padding(space::XL)
                .items_center()
                .child(label(words, typography::SMALL, theme.text.label))
                .key(format!("{}-empty", self.key))
        } else {
            col()
                .w_full()
                .max_h(size::PICKER_HEIGHT)
                .scroll(ScrollSpec { stick_bottom: false })
                .role("listbox")
                .label(self.words.heading)
                .children(rows)
                .key(format!("{}-list", self.key))
        };
        col()
            .w_full()
            .gap(space::MD)
            .child(search)
            .child(
                col()
                    .w_full()
                    .radius(radius::MD)
                    .border(size::BORDER, theme.border.hairline.into())
                    .child(list),
            )
    }

    fn row(
        &self,
        ui: &Ui,
        choice: &Choice,
        on_pick: impl Fn(&mut AppState, Option<&str>) + 'static,
    ) -> El {
        let theme = &ui.theme;
        let selected = self.selected == Some(choice.id.as_str());
        let id = choice.id.clone();
        let item = ListRow::new(&choice.title)
            .key(format!("{}-row-{}", self.key, choice.id))
            .selected(selected)
            .on_press(move |app: &mut AppState, _: &mut Tx| {
                on_pick(app, if selected { None } else { Some(&id) });
            });
        let item = if choice.detail.is_empty() {
            item
        } else {
            item.description(&choice.detail)
        };
        let item = match &choice.initials {
            Some(initials) => item.leading(
                row()
                    .w(size::ICON_LARGE)
                    .h(size::ICON_LARGE)
                    .center()
                    .radius(radius::SM)
                    .fill(theme.surface.raised.into())
                    .child(label(initials, typography::SMALL_STRONG, theme.text.label)),
            ),
            None => item,
        };
        let item = if choice.changed_at.is_empty() {
            item
        } else {
            item.trailing_accessory(ui::timestamp(ui, &choice.changed_at))
        };
        if selected {
            item.trailing(
                rune::icon(&icons::CHECK, size::ICON).color(theme.accent.fill.into()),
            )
        } else {
            item
        }
        .build(&ui.kit)
    }
}

/// Whether `text` matches what was typed in a picker's search box. Every
/// word typed must appear somewhere, in any order and any case.
#[must_use]
pub fn matches(filter: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    filter
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}

/// The two letters drawn for an owner with no picture.
#[must_use]
pub fn initials(name: &str) -> String {
    name.chars()
        .filter(|letter| letter.is_alphanumeric())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}
