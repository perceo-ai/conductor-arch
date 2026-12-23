//! The review comments on the open file, under its diff: the list, and a
//! one-line form that adds a comment to a line or to the whole file.

use rune::{El, ScrollSpec, Tx, col, row};
use rune_kit::{Button, ButtonVariant, TextInput};

use super::super::Fetch;
use super::state::Comments;
use super::{Msg, update};
use crate::domain::workspace_file::{CommentState, FileComment, LineEntry};
use crate::state::AppState;
use crate::strings::files as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, StatusTone, Ui};

pub fn view(ui: &Ui, workspace: &str, comments: &Comments) -> El {
    let theme = &ui.theme;
    col()
        .w_full()
        .px(space::LG)
        .py(space::MD)
        .gap(space::MD)
        .child(ui::label(
            copy::COMMENTS,
            typography::SMALL_STRONG,
            theme.text.heading,
        ))
        .child(list(ui, comments))
        .child(form(ui, workspace, comments))
        .role("region")
        .label(copy::COMMENTS)
        .key("file-comments")
}

fn list(ui: &Ui, comments: &Comments) -> El {
    let theme = &ui.theme;
    let quiet = |text: &str, key: &str| {
        ui::label(text, typography::SMALL, theme.text.faint)
            .role("status")
            .key(key.to_owned())
    };
    match &comments.load {
        Fetch::Loading => quiet(copy::COMMENTS_LOADING, "file-comments-loading"),
        Fetch::Failed(reason) => col()
            .gap(space::XS)
            .child(ui::label(
                copy::COMMENTS_NOT_LOADED,
                typography::SMALL_STRONG,
                theme.text.heading,
            ))
            .child(ui::label(reason, typography::SMALL, theme.text.label).wrap())
            .role("alert")
            .key("file-comments-failed"),
        Fetch::Ready(list) if list.is_empty() => quiet(copy::NO_COMMENTS, "file-comments-none"),
        Fetch::Ready(list) => col()
            .w_full()
            .max_h(size::COMMENTS_MAX)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(
                col()
                    .w_full()
                    .gap(space::SM)
                    .children(list.iter().map(|comment| item(ui, comment)))
                    .role("list")
                    .label(copy::COMMENTS)
                    .key("file-comments-list"),
            ),
    }
}

fn item(ui: &Ui, comment: &FileComment) -> El {
    let theme = &ui.theme;
    let place = comment
        .line
        .map_or_else(|| copy::WHOLE_FILE.to_owned(), copy::line);
    let line = row()
        .w_full()
        .gap(space::MD)
        .child(
            ui::label(&place, typography::SMALL, theme.text.label)
                .w(size::COMMENT_PLACE)
                .key("place"),
        )
        .child(
            ui::label(&comment.body, typography::SMALL, theme.text.body)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    let line = match comment.state {
        CommentState::Open => {
            line.child(ui::status_pill(ui, StatusTone::Warning, copy::COMMENT_OPEN))
        }
        CommentState::Resolved => line.child(ui::status_pill(
            ui,
            StatusTone::Success,
            copy::COMMENT_RESOLVED,
        )),
        CommentState::Other => line,
    };
    line.role("listitem")
        .key(format!("file-comment-{}", comment.id))
}

fn form(ui: &Ui, workspace: &str, comments: &Comments) -> El {
    let line_invalid = LineEntry::parse(&comments.line.text) == LineEntry::Invalid;
    let no_words = comments.body.text.trim().is_empty();
    let can_add = !no_words && !line_invalid && !comments.adding;
    // The button stays reachable and says why it does nothing; pressing it
    // then adds nothing (`add_comment` checks again).
    let why_not = if line_invalid {
        Some(copy::LINE_INVALID)
    } else if no_words {
        Some(copy::COMMENT_NEEDS_WORDS)
    } else {
        None
    };
    let (line_lens, body_lens, submit, press) = (
        workspace.to_owned(),
        workspace.to_owned(),
        Msg::AddComment(workspace.to_owned()),
        Msg::AddComment(workspace.to_owned()),
    );
    let line = TextInput::new(&comments.line)
        .label(copy::LINE_LABEL)
        .placeholder(copy::LINE_LABEL)
        .invalid(line_invalid)
        .width(Some(size::COMMENT_PLACE))
        .on_edit_opt(move |app: &mut AppState| {
            form_of(app, &line_lens).map(|comments| &mut comments.line)
        })
        .build(&ui.kit)
        .key("file-comment-line");
    let body = TextInput::new(&comments.body)
        .label(copy::BODY_LABEL)
        .placeholder(copy::BODY_PLACEHOLDER)
        .width(None)
        .on_edit_opt(move |app: &mut AppState| {
            form_of(app, &body_lens).map(|comments| &mut comments.body)
        })
        .on_submit(move |app: &mut AppState, _: &mut Tx| update(app, submit.clone()))
        .build(&ui.kit)
        .key("file-comment-body");
    let fields = row()
        .w_full()
        .gap(space::MD)
        .items_center()
        .child(line)
        .child(col().grow(1.0).shrink().min_w(0.0).child(body))
        .child(
            Button::new(copy::ADD_COMMENT)
                .variant(ButtonVariant::Neutral)
                .on_press(move |app: &mut AppState| update(app, press.clone()))
                .aria_disabled(!can_add)
                .help(why_not.unwrap_or(copy::ADD_COMMENT))
                .build(&ui.kit)
                .key("file-comment-add"),
        );
    let form = col().w_full().gap(space::XS).child(fields);
    if line_invalid {
        form.child(
            ui::label(copy::LINE_INVALID, typography::SMALL, ui.theme.status.error)
                .wrap()
                .role("alert")
                .key("file-comment-line-problem"),
        )
    } else {
        form
    }
}

fn form_of<'a>(app: &'a mut AppState, workspace: &str) -> Option<&'a mut Comments> {
    app.screens
        .workspace
        .file_tab
        .tab_mut(workspace)
        .open
        .as_mut()
        .map(|file| &mut file.comments)
}
