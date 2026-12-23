use archductor_core::workspace_intel::SessionOverlap;
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, TextArea};

use super::super::{Read, chrome, seams};
use super::{Job, Msg, State, update, work};
use crate::domain::context::SummaryAuthor;
use crate::state::AppState;
use crate::strings::summary as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons, label};

/// The editor's height in lines: what it opens at, and where it starts to
/// scroll.
const EDITOR_ROWS: (usize, usize) = (6, 18);

pub(super) fn send(workspace: &str, msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    let workspace = workspace.to_owned();
    move |app| update(app, &workspace, msg.clone())
}

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let panels = app.screens.workspace.panels.of(workspace);
    let state = &panels.summary;
    let busy = match state.job {
        Job::Refresh => copy::REFRESHING,
        Job::Draft => copy::DRAFTING,
        Job::Save => copy::SAVING,
        Job::Task => copy::UPDATING,
    };
    let work = work::section(app, ui, workspace, state, &panels.todos.list);
    let body = col()
        .w_full()
        .gap(space::XL)
        .child(summary_section(ui, state, workspace))
        .child(chat_section(ui, state, workspace))
        .child(work)
        .children(overlaps_section(ui, state));
    chrome::panel(
        "panel-summary",
        vec![
            status_line(ui, state, workspace),
            chrome::feedback(ui, "summary-feedback", &state.action, busy),
        ],
        body,
    )
}

/// Who wrote the summary and when, with the refresh and edit buttons.
fn status_line(ui: &Ui, state: &State, workspace: &str) -> El {
    let theme = &ui.theme;
    let author = match state.summary.value() {
        Some(Some(summary)) => {
            let author = match SummaryAuthor::of(summary) {
                SummaryAuthor::Agent => copy::BY_AGENT,
                SummaryAuthor::Person => copy::BY_PERSON,
                SummaryAuthor::Draft => copy::BY_DRAFT,
            };
            row()
                .items_center()
                .gap(space::MD)
                .child(label(author, typography::SMALL_STRONG, theme.text.label))
                .child(ui::timestamp(ui, &summary.updated_at))
        }
        // The body says there is none; the heading need not say it again.
        _ => row(),
    };
    let editing = state.editor.is_some();
    let refresh = ui::icon_button(&icons::REFRESH, copy::REFRESH)
        .disabled(state.action.is_busy())
        .on_press(send(workspace, Msg::Refresh))
        .build(&ui.kit)
        .key("summary-refresh");
    let edit = ui::icon_toggle(
        ui,
        &icons::PENCIL,
        if editing { copy::STOP_EDITING } else { copy::EDIT },
        editing,
        send(workspace, Msg::ToggleEditor),
    )
    .key("summary-edit");
    row()
        .w_full()
        .items_center()
        .gap(space::SM)
        .child(author.grow(1.0).key("summary-author"))
        .child(refresh)
        .child(edit)
}

fn summary_section(ui: &Ui, state: &State, workspace: &str) -> El {
    if let Some(editor) = &state.editor {
        return editor_view(ui, state, editor, workspace);
    }
    let reload = send(workspace, Msg::Load);
    match state.summary.read() {
        Read::Loading => chrome::loading(ui, "summary-loading"),
        Read::Failed(reason) => chrome::failed(ui, "summary-failed", reason, reload),
        Read::Ready { value, stale } => {
            let body = match value.as_ref().map(|summary| summary.body_markdown.trim()) {
                Some(text) if !text.is_empty() => seams::prose(ui, workspace, "summary-body", text),
                _ => chrome::empty(
                    ui,
                    "summary-empty",
                    &icons::FILE_TEXT,
                    copy::NO_SUMMARY,
                    copy::NO_SUMMARY_DETAIL,
                ),
            };
            let notice = stale.map(|reason| chrome::stale(ui, "summary-stale", reason, reload));
            col().w_full().gap(space::LG).children(notice).child(body)
        }
    }
}

fn editor_view(ui: &Ui, state: &State, editor: &rune::TextEdit, workspace: &str) -> El {
    let idle = !state.action.is_busy();
    let area = TextArea::new(editor)
        .label(copy::EDITOR)
        .placeholder(copy::EDITOR_PLACEHOLDER)
        .width(None)
        .auto_grow(EDITOR_ROWS.0, EDITOR_ROWS.1)
        .on_edit_opt(chrome::lens(workspace, |panels| panels.summary.editor.as_mut()))
        .build(&ui.kit)
        .key("summary-editor");
    let button = |title: &str, variant: ButtonVariant, msg: Msg, key: &str| {
        Button::new(title)
            .variant(variant)
            .disabled(!idle)
            .on_press(send(workspace, msg))
            .build(&ui.kit)
            .key(key)
    };
    col().w_full().gap(space::MD).child(area).child(
        row()
            .gap(space::MD)
            .child(button(copy::SAVE, ButtonVariant::Contrast, Msg::Save, "summary-save"))
            .child(button(copy::DRAFT, ButtonVariant::Neutral, Msg::Draft, "summary-draft"))
            .child(button(
                crate::strings::dialog::CANCEL,
                ButtonVariant::Ghost,
                Msg::ToggleEditor,
                "summary-cancel",
            )),
    )
}

/// What the workspace's open chat is keeping track of.
fn chat_section(ui: &Ui, state: &State, workspace: &str) -> El {
    let theme = &ui.theme;
    let note = |words: &str, key: &str| label(words, typography::SMALL, theme.text.label).wrap().key(key);
    let reload = send(workspace, Msg::Load);
    let body = if state.chat_id.is_none() {
        note(copy::NO_CHAT, "summary-no-chat")
    } else {
        match state.chat.read() {
            Read::Loading => chrome::loading(ui, "summary-chat-loading"),
            Read::Failed(reason) => chrome::failed(ui, "summary-chat-failed", reason, reload),
            Read::Ready { value: Some(context), .. } => seams::prose(ui, workspace, "summary-chat", context),
            Read::Ready { value: None, .. } => note(copy::NO_CHAT_CONTEXT, "summary-chat-empty"),
        }
    };
    col()
        .w_full()
        .gap(space::MD)
        .child(chrome::section(ui, copy::CURRENT_CHAT))
        .child(body)
}

/// Agent sessions aiming at the same files; nothing when there are none.
fn overlaps_section(ui: &Ui, state: &State) -> Option<El> {
    let overlaps = state.overlaps.value().filter(|overlaps| !overlaps.is_empty())?;
    let rows = overlaps.iter().map(|overlap| overlap_row(ui, overlap)).collect();
    Some(
        col()
            .w_full()
            .gap(space::MD)
            .child(chrome::section(ui, copy::OVERLAPS))
            .child(chrome::list("summary-overlaps", copy::OVERLAPS, rows)),
    )
}

fn overlap_row(ui: &Ui, overlap: &SessionOverlap) -> El {
    let theme = &ui.theme;
    let sessions = copy::overlap(&overlap.session_title, &overlap.other_session_title);
    let files = copy::shared_files(overlap.paths.len());
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .role("listitem")
        .label(copy::facts(&[sessions.clone(), files.clone()]))
        .child(rune::icon(&icons::USERS, crate::theme::size::ICON).color(theme.status.warning.into()))
        .child(
            label(&sessions, typography::BODY, theme.text.body)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .child(label(&files, typography::SMALL, theme.text.label))
        .key(format!(
            "summary-overlap-{}-{}",
            overlap.session_id, overlap.other_session_id
        ))
}
