//! Edit: the file's text in the kit's code editor, with a footer that says
//! how the file stands and saves it.
//!
//! The kit's editor draws real text, so nothing here repeats Electron's
//! transparent textarea over a highlight layer, which vanished in
//! forced-colours mode.

use rune::{El, Key, KeyEvent, ScrollSpec, TextHighlight, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, CodeEditor};

use super::state::{Editor, Mode, OpenFile, SaveState, TextLoad};
use super::view::{hairline, mode_key};
use super::{Msg, update};
use crate::domain::workspace_file::FileRefusal;
use crate::state::AppState;
use crate::strings::{self, files as copy};
use crate::theme::{size, space, typography};
use crate::ui::{self, EmptyState, Ui, icons};

/// Spaces per indent step. Two, always, as in the Electron app.
const INDENT_SPACES: usize = 2;
/// The mark on the text the editor was opened at.
const FOUND: &str = "file-found";

/// Once a frame: scroll to the text the editor was opened at, once it is
/// here. The keyboard stays where it was, so a list of results can be
/// stepped through. Returns whether it moved.
pub fn on_tick(app: &mut AppState, tx: &mut Tx) -> bool {
    let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
        return false;
    };
    let tab = app.screens.workspace.file_tab.tab_mut(&workspace);
    let arrived = tab
        .open
        .as_mut()
        .is_some_and(|file| file.mode == Mode::Edit && file.editor.take_reveal());
    if arrived {
        tx.scroll_center_unless_visible_in_instant("file-tab", FOUND);
    }
    arrived
}

pub fn view(ui: &Ui, workspace: &str, file: &OpenFile) -> El {
    let editor = &file.editor;
    match &editor.load {
        TextLoad::Unread | TextLoad::Loading => loading(ui),
        TextLoad::Refused(refusal) => refused(ui, workspace, refusal),
        TextLoad::Ready => {
            let pane = col().w_full().grow(1.0).min_h(0.0);
            let pane = if editor.conflict.is_some() {
                pane.child(conflict(ui, workspace))
            } else {
                pane
            };
            pane.child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(code(ui, workspace, file)),
            )
            .child(hairline(ui))
            .child(footer(ui, workspace, file))
        }
    }
}

pub(super) fn loading(ui: &Ui) -> El {
    ui::label(copy::FILE_LOADING, typography::SMALL, ui.theme.text.faint)
        .px(space::LG)
        .py(space::MD)
        .role("status")
        .key("file-loading")
}

/// Why the file's text cannot be shown, in the app's own words, with a way
/// to try again. Electron printed the daemon's error here.
pub(super) fn refused(ui: &Ui, workspace: &str, refusal: &FileRefusal) -> El {
    let retry = Msg::RetryText(workspace.to_owned());
    EmptyState::new(
        &icons::ALERT_CIRCLE,
        copy::refusal_title(refusal),
        &copy::refusal_detail(refusal),
    )
    .action(
        Button::new(strings::connection::RETRY)
            .variant(ButtonVariant::Outline)
            .on_press(move |app: &mut AppState| update(app, retry.clone()))
            .build(&ui.kit)
            .key("file-retry"),
    )
    .build(ui)
    .role("alert")
    .key("file-refused")
}

fn code(ui: &Ui, workspace: &str, file: &OpenFile) -> El {
    let (lens, changed) = (workspace.to_owned(), workspace.to_owned());
    let leave_to = mode_key(file, Mode::Edit);
    let found = file.editor.found().map(|found| {
        TextHighlight::new(found, ui.theme.accent.wash.into()).key(FOUND)
    });
    CodeEditor::new(&file.editor.buffer)
        .text_highlights(found)
        .language_opt(file.language.grammar.map(str::to_owned))
        .syntax_theme(ui::syntax_theme(ui))
        .style(typography::CODE.into())
        .tab_width(INDENT_SPACES)
        .read_only(file.editor.read_only)
        .plain()
        .label(copy::editor(&file.path))
        .description(copy::EDITOR_KEYS)
        .key("file-editor")
        .on_edit_opt(move |app: &mut AppState| {
            app.screens
                .workspace
                .file_tab
                .tab_mut(&lens)
                .open
                .as_mut()
                .map(|file| &mut file.editor.buffer)
        })
        .on_change(move |app: &mut AppState, _: &mut Tx| update(app, Msg::Edited(changed.clone())))
        .on_key(move |_: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
            // Tab indents here, so it cannot be the way out. Escape is.
            if event.key == Key::Escape && event.mods == rune::Mods::NONE {
                tx.focus(leave_to.clone(), true);
                return true;
            }
            false
        })
        .build(&ui.kit)
}

/// The file changed on disk under an unsaved edit. The person decides which
/// text wins; nothing is overwritten until they do.
fn conflict(ui: &Ui, workspace: &str) -> El {
    let tint = ui.theme.tint.warning;
    let (keep, reload) = (
        Msg::KeepMine(workspace.to_owned()),
        Msg::AskReload(workspace.to_owned()),
    );
    row()
        .w_full()
        .px(space::LG)
        .py(space::SM)
        .gap(space::MD)
        .items_center()
        .fill(tint.background.into())
        .child(icon(&icons::ALERT, size::ICON).color(tint.foreground.into()))
        .child(
            ui::label(copy::CHANGED_ON_DISK, typography::SMALL, tint.foreground)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(
            Button::new(copy::KEEP_MINE)
                .variant(ButtonVariant::Outline)
                .on_press(move |app: &mut AppState| update(app, keep.clone()))
                .build(&ui.kit)
                .key("file-conflict-keep"),
        )
        .child(
            Button::new(copy::RELOAD)
                .variant(ButtonVariant::Outline)
                .on_press(move |app: &mut AppState| update(app, reload.clone()))
                .build(&ui.kit)
                .key("file-conflict-reload"),
        )
        .role("alert")
        .key("file-conflict")
}

/// What the footer says about the file, most pressing first.
fn status(ui: &Ui, editor: &Editor) -> El {
    let theme = &ui.theme;
    let (text, color, live) = match &editor.save {
        SaveState::Saving => (copy::SAVING.to_owned(), theme.text.label, true),
        SaveState::Saved if !editor.dirty => (copy::SAVED.to_owned(), theme.status.success, true),
        SaveState::Failed(reason) => (copy::save_failed(reason), theme.status.error, true),
        SaveState::Idle | SaveState::Saved if editor.dirty => {
            (copy::UNSAVED.to_owned(), theme.text.body, false)
        }
        SaveState::Idle | SaveState::Saved if editor.read_only => {
            (copy::READ_ONLY_LARGE.to_owned(), theme.text.label, false)
        }
        SaveState::Idle | SaveState::Saved => {
            (copy::EDITOR_KEYS.to_owned(), theme.text.faint, false)
        }
    };
    let status = ui::label(&text, typography::SMALL, color)
        .truncate()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .role("status")
        .key("file-status");
    if live {
        status.live_region(rune::LiveRegion::Polite)
    } else {
        status
    }
}

fn footer(ui: &Ui, workspace: &str, file: &OpenFile) -> El {
    let editor = &file.editor;
    let can_save = editor.dirty
        && !editor.read_only
        && editor.conflict.is_none()
        && editor.save != SaveState::Saving;
    let save = Msg::Save(workspace.to_owned());
    let language = file.language.name.unwrap_or(copy::PLAIN_TEXT);
    let kind = if editor.read_only {
        copy::READ_ONLY
    } else {
        language
    };
    row()
        .w_full()
        .px(space::LG)
        .py(space::SM)
        .gap(space::MD)
        .items_center()
        .child(status(ui, editor))
        .child(ui::label(kind, typography::SMALL, ui.theme.text.label).key("file-language"))
        .child(
            Button::new(copy::SAVE)
                .variant(ButtonVariant::Contrast)
                .disabled(!can_save)
                .on_press(move |app: &mut AppState| update(app, save.clone()))
                .build(&ui.kit)
                .key("file-save"),
        )
        .key("file-footer")
}
