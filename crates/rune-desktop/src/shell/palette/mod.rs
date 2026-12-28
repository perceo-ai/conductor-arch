//! The command palette: one search field over every command that can run
//! now, every workspace in the sidebar and its open chats, every Archductor,
//! the settings pages, and the files of the workspace on screen. A
//! workspace is also found by its pull request's number or link.
//!
//! The state is the query and a cursor; the list is worked out from the
//! inventory each frame, so it is never stale. The inventory does not hold
//! the chats, so they are read each time the palette opens.

mod model;
#[cfg(test)]
mod tests;
mod view;

use rune::{TextEdit, Tx};

use crate::commands;
use crate::domain::ChatId;
use crate::screens::archductor::catalog;
use crate::screens::settings;
use crate::screens::workspace::{chat_tabs, file_tab};
use crate::state::{AppState, Route};
use crate::update::{Msg, update};

pub use model::{Entry, Model, Target};
pub use view::view;

/// How many things the palette remembers running, newest first.
const RECENTS: usize = 5;
/// The key of the search field.
pub const INPUT: &str = "palette-input";
/// The key of the list of results.
pub const LIST: &str = "palette-results";

/// The key of the result at `index`.
#[must_use]
pub fn option_key(index: usize) -> String {
    format!("palette-option-{index}")
}

#[derive(Default)]
pub struct State {
    pub open: bool,
    pub query: TextEdit,
    cursor: usize,
    /// The query the cursor was placed under. Typing changes the query, so
    /// the cursor goes back to the best match without a handler per edit.
    cursor_query: String,
    /// What was run from the palette this session, newest first.
    recents: Vec<Target>,
}

impl State {
    /// The highlighted result, before clamping to the list's length.
    #[must_use]
    pub fn cursor(&self) -> usize {
        if self.cursor_query == self.query.text {
            self.cursor
        } else {
            0
        }
    }

    #[must_use]
    pub fn recents(&self) -> &[Target] {
        &self.recents
    }

    fn remember(&mut self, target: Target) {
        self.recents.retain(|have| *have != target);
        self.recents.insert(0, target);
        self.recents.truncate(RECENTS);
    }
}

/// Open the palette with an empty query, or close it when it is open.
pub fn toggle(app: &mut AppState, tx: &mut Tx) {
    if app.shell.palette.open {
        app.shell.palette.open = false;
    } else {
        open(app, tx);
    }
}

/// Open the palette with an empty query and the caret in its field. Open
/// already, it stays as it is.
pub fn open(app: &mut AppState, tx: &mut Tx) {
    let palette = &mut app.shell.palette;
    if palette.open {
        return;
    }
    palette.query = TextEdit::default();
    palette.cursor = 0;
    palette.cursor_query.clear();
    palette.open = true;
    tx.focus(INPUT, false);
    catalog::load(app);
}

pub fn close(app: &mut AppState) {
    app.shell.palette.open = false;
}

/// Move the highlight `step` results down (up when negative), wrapping.
pub fn step(app: &mut AppState, tx: &mut Tx, step: isize) {
    let model = Model::build(app);
    let (Ok(count), Ok(cursor)) = (
        isize::try_from(model.entries.len()),
        isize::try_from(model.cursor),
    ) else {
        return;
    };
    if count == 0 {
        return;
    }
    let Ok(next) = usize::try_from((cursor + step).rem_euclid(count)) else {
        return;
    };
    let palette = &mut app.shell.palette;
    palette.cursor = next;
    palette.cursor_query.clone_from(&palette.query.text);
    tx.scroll_into_view(option_key(next));
}

/// Run the highlighted result.
pub fn run_active(app: &mut AppState, tx: &mut Tx) {
    let cursor = Model::build(app).cursor;
    run(app, tx, cursor);
}

/// Run the result at `index` and close the palette.
pub fn run(app: &mut AppState, tx: &mut Tx, index: usize) {
    let Some(entry) = Model::build(app).entries.into_iter().nth(index) else {
        return;
    };
    close(app);
    app.shell.palette.remember(entry.target.clone());
    match entry.target {
        Target::Command(id) => {
            commands::invoke(app, tx, id);
        }
        Target::Workspace(name) => update(app, Msg::Navigate(Route::Workspace { name })),
        Target::Chat { workspace, chat } => {
            chat_tabs::go_to(app, &workspace, ChatId(chat));
        }
        Target::Settings(section) => {
            settings::update(app, settings::Msg::Jump(section, None));
            update(app, Msg::Navigate(Route::Settings));
        }
        Target::Archductor(id) => update(app, Msg::Navigate(Route::Archductor { id })),
        Target::File { workspace, path } => {
            file_tab::update(app, file_tab::Msg::Open { workspace, path });
        }
    }
}
