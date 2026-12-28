use std::borrow::Cow;

use archductor_core::text_search::TextSearchCut;
use rune::{El, GrowthSpec, Key, KeyEvent, ScrollSpec, TextEdit, TextHighlight, Tx, col, icon, row};
use rune_kit::TextInput;

use super::state::{Choice, Search};
use super::update::{Msg, step, update};
use crate::domain::text_search::{Found, Hit, Row};
use crate::state::AppState;
use crate::strings::search as copy;
use crate::theme::{Theme, radius, size, space, typography};
use crate::ui::{self, Ui, icons};

pub(super) const TEXT_KEY: &str = "search-text";
const LIST_KEY: &str = "search-results";

/// The key of the line at `hit` in the list.
pub(super) fn hit_key(hit: usize) -> String {
    format!("search-hit-{hit}")
}

/// The search field, and the rest of the question while there is one.
pub fn form(app: &AppState, ui: &Ui, workspace: &str) -> El {
    let search = app.screens.workspace.search.of(workspace);
    let fields = col()
        .w_full()
        .px(space::LG)
        .pt(space::MD)
        .pb(space::XS)
        .gap(space::SM)
        .child(text_field(ui, workspace, search));
    if search.is_open() {
        fields
            .child(toggles(ui, workspace, search))
            .child(files_field(ui, workspace, search))
    } else {
        fields
    }
}

/// How the search stands and the lines it found, or nothing while there is
/// no text to look for.
pub fn results(app: &AppState, ui: &Ui, workspace: &str) -> Option<El> {
    let search = app.screens.workspace.search.of(workspace);
    if !search.is_open() {
        return None;
    }
    let body = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(status(ui, search))
        .children(notes(ui, search));
    let body = match search.listed() {
        Some(found) if !found.rows.is_empty() => body.child(list(ui, workspace, search, found)),
        _ => body,
    };
    Some(body.role("search").label(copy::TEXT).key("search"))
}

fn toggles(ui: &Ui, workspace: &str, search: &Search) -> El {
    let toggles = Choice::ALL.into_iter().map(|choice| {
        let toggle = Msg::Toggle {
            workspace: workspace.to_owned(),
            choice,
        };
        ui::toggle_button(ui, copy::choice(choice), search.has(choice), move |app| {
            update(app, toggle.clone());
        })
        .key(match choice {
            Choice::MatchCase => "search-match-case",
            Choice::WholeWord => "search-whole-word",
            Choice::Expression => "search-expression",
        })
    });
    row().w_full().gap(space::XS).wrap().children(toggles)
}

fn text_field(ui: &Ui, workspace: &str, search: &Search) -> El {
    let active = search
        .listed()
        .filter(|found| !found.hits.is_empty())
        .map(|_| hit_key(search.cursor));
    let text = field(workspace, &search.text, |search| &mut search.text)
        .label(copy::TEXT)
        .placeholder(copy::TEXT)
        .leading_icon(&icons::SEARCH);
    let text = if search.is_open() {
        let clear = Msg::Clear(workspace.to_owned());
        text.trailing(
            ui::icon_button(&icons::X, copy::CLEAR)
                .on_press(move |app: &mut AppState| update(app, clear.clone()))
                .build(&ui.kit)
                .key("search-clear"),
        )
    } else {
        text
    };
    let text = text.build(&ui.kit).key(TEXT_KEY);
    match active {
        Some(active) => text.controls(LIST_KEY).active_descendant(active),
        None => text,
    }
}

fn files_field(ui: &Ui, workspace: &str, search: &Search) -> El {
    field(workspace, &search.files, |search| &mut search.files)
        .label(copy::FILES)
        .placeholder(copy::FILES_HINT)
        .leading_icon(&icons::FOLDER)
        .build(&ui.kit)
        .key("search-files")
}

/// A field whose edits are searched for, with the list's keys: the arrows
/// walk it and Return opens from it, without leaving the field.
fn field(workspace: &str, edit: &TextEdit, pick: fn(&mut Search) -> &mut TextEdit) -> TextInput {
    let (lens, typed, keys) = (
        workspace.to_owned(),
        workspace.to_owned(),
        workspace.to_owned(),
    );
    TextInput::new(edit)
        .width(None)
        .on_edit(move |app: &mut AppState| pick(app.screens.workspace.search.of_mut(&lens)))
        .on_change(move |app: &mut AppState, _: &mut Tx| update(app, Msg::Typed(typed.clone())))
        .on_key_preview(move |app: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
            match event.key {
                Key::Down => step(app, &keys, 1, tx),
                Key::Up => step(app, &keys, -1, tx),
                Key::Enter => update(app, Msg::Submit(keys.clone())),
                // Back to the files, with the keyboard still here.
                Key::Escape if app.screens.workspace.search.of(&keys).is_open() => {
                    update(app, Msg::Clear(keys.clone()));
                    tx.focus(TEXT_KEY, false);
                }
                _ => return false,
            }
            true
        })
}

/// One line on how the search stands. Always there, so a screen reader hears
/// it change.
fn status(ui: &Ui, search: &Search) -> El {
    let theme = &ui.theme;
    let quiet = |text: String| (text, theme.text.label, "status");
    let (text, color, role) = match &search.found {
        // Typed, and about to be searched for.
        None => quiet(copy::SEARCHING.to_owned()),
        _ if search.is_searching() => quiet(copy::SEARCHING.to_owned()),
        Some(Err(reason)) => (copy::failed(reason), theme.status.error, "alert"),
        Some(Ok(found)) => quiet(copy::found(found.hits.len(), found.files)),
    };
    ui::label(&text, typography::SMALL, color)
        .wrap()
        .w_full()
        .px(space::LG)
        .py(space::SM)
        .role(role)
        .key("search-status")
}

/// What the search did not cover.
fn notes(ui: &Ui, search: &Search) -> Vec<El> {
    let Some(found) = search.listed() else {
        return Vec::new();
    };
    let note = |text: &str, key: &str| {
        row()
            .w_full()
            .px(space::LG)
            .pb(space::SM)
            .gap(space::SM)
            .items_center()
            .child(icon(&icons::ALERT, size::ICON_SM).color(ui.theme.status.warning.into()))
            .child(
                ui::label(text, typography::SMALL, ui.theme.text.label)
                    .wrap()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0),
            )
            .role("note")
            .key(key.to_owned())
    };
    let cut = found.cut.map(|cut: TextSearchCut| note(copy::cut(cut, !found.hits.is_empty()), "search-cut"));
    let skipped = (found.skipped > 0).then(|| note(&copy::skipped(found.skipped), "search-skipped"));
    cut.into_iter().chain(skipped).collect()
}

/// Every line that matched, none folded away. Only the rows in view are
/// built: there can be a thousand.
fn list(ui: &Ui, workspace: &str, search: &Search, found: &Found) -> El {
    let theme = ui.theme;
    let (keys, rows) = (workspace.to_owned(), workspace.to_owned());
    let total = found.hits.len();
    let positions: Vec<Option<usize>> = found
        .rows
        .iter()
        .map(|row| match row {
            Row::File { .. } => None,
            Row::Hit(hit) => Some(hit + 1),
        })
        .collect();
    let list = col()
        .key(LIST_KEY)
        .w_full()
        .role("listbox")
        .label(copy::RESULTS)
        .growth(GrowthSpec::default())
        .virtual_rows(
            found.rows.len(),
            theme.density.row,
            move |app: &AppState, index: usize| -> Cow<'_, str> {
                Cow::Owned(match row_at(app, &keys, index) {
                    Some((_, Row::Hit(hit))) => hit_key(*hit),
                    Some((_, Row::File { path, .. })) => format!("search-file-{path}"),
                    None => String::new(),
                })
            },
            move |app: &AppState, index: usize| {
                let Some((search, this)) = row_at(app, &rows, index) else {
                    return rune::el();
                };
                let drawn = match this {
                    Row::File { path, lines } => file_row(&theme, path, *lines),
                    Row::Hit(at) => match search.listed().and_then(|found| found.hits.get(*at)) {
                        Some(hit) => hit_row(&theme, &rows, hit, *at, *at == search.cursor),
                        None => rune::el(),
                    },
                };
                drawn.h(theme.density.row)
            },
        )
        .virtual_rows_version(search.version)
        .virtual_row_set_pos(move |index| {
            let position = positions.get(index).copied().flatten()?;
            Some((position, Some(total)))
        });
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(space::SM)
        .pb(space::MD)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        // Each workspace's list is drawn in a place of its own.
        .key(format!("search-of-{workspace}"))
        .child(list)
}

fn row_at<'a>(app: &'a AppState, workspace: &str, index: usize) -> Option<(&'a Search, &'a Row)> {
    let search = app.screens.workspace.search.of(workspace);
    Some((search, search.listed()?.rows.get(index)?))
}

/// The file's own name first, since its folders may not fit.
fn file_row(theme: &Theme, path: &str, lines: usize) -> El {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    row()
        .w_full()
        .px(space::SM)
        .gap(space::SM)
        .items_center()
        .child(icon(ui::file_icon(path), size::ICON_SM))
        .child(ui::label(name, typography::SMALL_STRONG, theme.text.heading))
        .child(
            ui::label(folder, typography::CAPTION, theme.text.faint)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(ui::label(&lines.to_string(), typography::CAPTION, theme.text.faint))
        .role("heading")
        .label(copy::file(path, lines))
        .help(path.to_owned())
}

fn hit_row(theme: &Theme, workspace: &str, hit: &Hit, at: usize, active: bool) -> El {
    let marks = hit
        .ranges
        .iter()
        .map(|range| TextHighlight::new(range.clone(), theme.accent.wash.into()));
    let open = Msg::Open {
        workspace: workspace.to_owned(),
        hit: at,
    };
    let line = row()
        .w_full()
        .px(space::SM)
        .gap(space::MD)
        .items_center()
        .radius(radius::SM)
        .hover_fill(theme.overlay.hover.into())
        .on_press(move |app: &mut AppState| update(app, open.clone()))
        .child(
            row()
                .min_w(size::ICON_BUTTON)
                .justify_end()
                .child(ui::label(&hit.line.to_string(), typography::CODE_SMALL, theme.text.faint)),
        )
        .child(
            ui::label(&hit.text, typography::CODE_SMALL, theme.text.body)
                .text_highlights(marks)
                .truncate()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .role("option")
        .label(copy::line(hit.line, &hit.text))
        .a11y_selected(active);
    if active {
        line.fill(theme.overlay.selected.into())
    } else {
        line
    }
}
