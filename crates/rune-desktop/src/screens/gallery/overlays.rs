//! Menus, the context menu, dialogs, prompts and the peek card.

use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Field, TextInput};

use super::view::{examples, section};
use super::{Msg, SAMPLE_BRANCH, SAMPLE_WORKSPACE, did, send, update, Toggle};
use crate::state::AppState;
use crate::strings::gallery as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::dialog::Dialog;
use crate::ui::prompt::Prompt;
use crate::ui::menu::{Entry, Item, Menu, context};
use crate::ui::overlay::{self, Msg as Overlay};
use crate::ui::{self, PeekCard, Select, Ui, icons, label};

const DIALOG: &str = "new-workspace";

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    new_workspace(app, ui);
    let menus = menus(app, ui);
    let peeks = peeks(app, ui);
    col()
        .w_full()
        .gap(space::XL)
        .child(section(ui, copy::MENUS, menus))
        .child(section(ui, copy::DIALOGS, dialogs(ui)))
        .child(section(ui, copy::PEEKS, peeks))
}

/// The entries both the button menu and the context menu show.
fn workspace_entries(app: &AppState) -> Vec<Entry> {
    vec![
        Item::new("rename", copy::RENAME, ask_rename)
            .icon(&icons::PENCIL)
            .shortcut("F2")
            .into(),
        Item::new("duplicate", copy::DUPLICATE, did(copy::DUPLICATE)).into(),
        Item::new("open", copy::OPEN_IN_EDITOR, did(copy::OPEN_IN_EDITOR))
            .icon(&icons::EXTERNAL)
            .disabled(true)
            .into(),
        Entry::Separator,
        Item::new("hidden", copy::SHOW_HIDDEN, send(Msg::Flip(Toggle::ShowHidden)))
            .checked(app.screens.gallery.is_on(Toggle::ShowHidden))
            .into(),
        Entry::Separator,
        Entry::Heading(copy::DANGER_ZONE.to_owned()),
        Item::new("archive", copy::ARCHIVE, ask_archive)
            .destructive()
            .into(),
    ]
}

fn menus(app: &AppState, ui: &mut Ui) -> El {
    let trigger = Button::new(copy::ACTIONS)
        .variant(ButtonVariant::Neutral)
        .build(&ui.kit);
    let menu = Menu::new("actions", copy::WORKSPACE_ACTIONS)
        .entries(workspace_entries(app))
        .build(app, ui, trigger);
    let row_with_menu = |key: &'static str, title: &str, ui: &Ui| {
        let theme = &ui.theme;
        let body = row()
            .items_center()
            .gap(space::MD)
            .px(space::LG)
            .py(space::MD)
            .radius(radius::MD)
            .border(size::BORDER, theme.border.hairline.into())
            .role("button")
            .label(title)
            .description(copy::CONTEXT_HINT)
            .help(copy::CONTEXT_HINT)
            .focusable(true)
            .child(ui::git_glyph(
                theme,
                crate::domain::GitStateKind::ChecksRunning,
                crate::domain::Tone::Pending,
            ))
            .child(label(title, typography::BODY_STRONG, theme.text.heading));
        context(body, key, copy::WORKSPACE_ACTIONS, workspace_entries).key(key)
    };
    let first = row_with_menu("context-row", SAMPLE_WORKSPACE, ui);
    let edge = row_with_menu("edge-row", copy::EDGE_ROW, ui);
    col()
        .w_full()
        .gap(space::LG)
        .child(examples(vec![menu, first]))
        .child(row().w_full().child(row().grow(1.0)).child(edge))
}

fn ask_rename(app: &mut AppState) {
    let prompt = Prompt::input(
        copy::RENAME_TITLE,
        copy::NAME,
        SAMPLE_WORKSPACE,
        copy::RENAME_CONFIRM,
        |app, name| update(app, Msg::Did(copy::renamed(&name))),
    )
    .opener("ask-rename");
    overlay::ask(app, prompt);
}

fn ask_archive(app: &mut AppState) {
    let prompt = Prompt::confirm(
        copy::ARCHIVE_TITLE,
        copy::ARCHIVE_DETAIL,
        copy::ARCHIVE_CONFIRM,
        did(copy::ARCHIVE_CONFIRM),
    )
    .opener("ask-archive");
    overlay::ask(app, prompt);
}

fn ask_delete(app: &mut AppState) {
    let prompt = Prompt::confirm(
        copy::DELETE_TITLE,
        copy::DELETE_DETAIL,
        copy::DELETE_CONFIRM,
        did(copy::DELETE_CONFIRM),
    )
    .destructive()
    .opener("ask-delete");
    overlay::ask(app, prompt);
}

fn dialogs(ui: &Ui) -> El {
    let open = |key: &'static str, title: &str, run: fn(&mut AppState)| {
        Button::new(title)
            .variant(ButtonVariant::Neutral)
            .on_press(run)
            .build(&ui.kit)
            .key(key)
    };
    examples(vec![
        open("open-dialog", copy::OPEN_DIALOG, |app| {
            overlay::update(app, Overlay::OpenDialog(DIALOG.to_owned()));
        }),
        open("ask-archive", copy::ASK_CONFIRM, ask_archive),
        open("ask-delete", copy::ASK_DELETE, ask_delete),
        open("ask-rename", copy::ASK_RENAME, ask_rename),
    ])
}

/// A dialog a screen owns: a form with a text field and a select inside it.
fn new_workspace(app: &AppState, ui: &mut Ui) {
    if !app.overlays.is_open(DIALOG) {
        return;
    }
    let state = &app.screens.gallery;
    let name = TextInput::new(&state.name)
        .label(copy::NAME)
        .placeholder(SAMPLE_WORKSPACE)
        .width(None)
        .autofocus()
        .on_edit(|app: &mut AppState| -> &mut TextEdit { &mut app.screens.gallery.name })
        .build(&ui.kit)
        .key("dialog-name");
    let branch = Select::new("base-branch", copy::BASE_BRANCH)
        .choices(copy::BRANCHES)
        .current(Some(&state.branch))
        .build(app, ui, |app, id| update(app, Msg::Branch(id.to_owned())));
    let cancel = Button::new(crate::strings::dialog::CANCEL)
        .variant(ButtonVariant::Ghost)
        .on_press(overlay::close(DIALOG))
        .build(&ui.kit)
        .key("dialog-cancel");
    let create = Button::new(copy::CREATE)
        .variant(ButtonVariant::Contrast)
        .disabled(state.name.text.trim().is_empty())
        .on_press(|app: &mut AppState| {
            overlay::update(app, Overlay::Close(DIALOG.to_owned()));
            update(app, Msg::Did(copy::chose(copy::CREATE)));
        })
        .build(&ui.kit)
        .key("dialog-create");
    let form = col()
        .w_full()
        .gap(space::LG)
        .child(Field::new().label(copy::NAME).control(name).build(&ui.kit))
        .child(Field::new().label(copy::BASE_BRANCH).control(branch).build(&ui.kit));
    Dialog::new(DIALOG, copy::DIALOG_TITLE)
        .description(copy::DIALOG_DETAIL)
        .opener("open-dialog")
        .child(form)
        .action(cancel)
        .action(create)
        .build(app, ui);
}

fn peeks(app: &AppState, ui: &mut Ui) -> El {
    let theme = ui.theme;
    let trigger = row()
        .items_center()
        .gap(space::MD)
        .px(space::LG)
        .py(space::MD)
        .radius(radius::MD)
        .border(size::BORDER, theme.border.hairline.into())
        .role("button")
        .label(SAMPLE_BRANCH)
        .focusable(true)
        .child(label(SAMPLE_BRANCH, typography::BODY_STRONG, theme.text.heading))
        .key("peek-row");
    let card = |ui: &Ui| {
        col()
            .w_full()
            .padding(space::LG)
            .gap(space::SM)
            .child(label(SAMPLE_WORKSPACE, typography::HEADING, ui.theme.text.heading))
            .child(label(SAMPLE_BRANCH, typography::CODE_SMALL, ui.theme.text.label))
            .child(label(copy::PEEK_DETAIL, typography::SMALL, ui.theme.text.label).wrap())
    };
    examples(vec![
        PeekCard::new("peek", copy::PEEK_LABEL)
            .anchor("peek-row")
            .build(app, ui, trigger, card),
    ])
}
