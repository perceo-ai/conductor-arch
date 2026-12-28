use rune::{El, col, el, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::super::{Fetch, file_tab};
use super::{Msg, Target, Viewer, update};
use crate::state::AppState;
use crate::strings::{self, diff_viewer as copy};
use crate::theme::{size, space, typography};
use crate::ui::diff::DiffPaneView;
use crate::ui::{self, Ui, icons};

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let viewer = app.screens.workspace.diff_viewer.viewer(workspace);
    let Some(target) = &viewer.target else {
        return ui::empty_state(
            ui,
            &icons::GIT_COMPARE,
            copy::NOTHING_OPEN,
            copy::NOTHING_OPEN_DETAIL,
        )
        .key("diff-viewer-empty");
    };
    col()
        .h_full()
        .min_h(0.0)
        .fill(ui.theme.surface.content.into())
        .child(header(ui, workspace, target))
        .child(
            el().w_full()
                .h(size::BORDER)
                .fill(ui.theme.border.hairline.into()),
        )
        .child(content(app, ui, workspace, viewer))
        .role("region")
        .label(copy::LABEL)
        .key("diff-viewer")
}

fn header(ui: &Ui, workspace: &str, target: &Target) -> El {
    let theme = &ui.theme;
    let (glyph, title, scope) = match target {
        Target::File { path, scope } => (
            &icons::FILE,
            path.clone(),
            Some(strings::changes::scope(scope)),
        ),
        Target::Commit { sha } => (&icons::GIT_COMMIT, strings::changes::commit(sha), None),
    };
    let close = Msg::Close(workspace.to_owned());
    let header = row()
        .w_full()
        .px(space::LG)
        .py(space::SM)
        .gap(space::MD)
        .items_center()
        .child(icon(glyph, size::ICON).color(theme.text.label.into()))
        .child(
            ui::path(&title, typography::BODY_STRONG, theme.text.heading)
                .grow(1.0)
                .key("diff-viewer-title"),
        );
    let header = match scope {
        Some(scope) => header
            .child(ui::label(&scope, typography::SMALL, theme.text.label).key("diff-viewer-scope")),
        None => header,
    };
    header.child(
        ui::icon_button(&icons::X, copy::CLOSE)
            .on_press(move |app: &mut AppState| update(app, close.clone()))
            .build(&ui.kit)
            .key("diff-viewer-close"),
    )
}

/// The diff alone, with no bar of its own: what the file tab shows as its
/// Diff view.
pub fn body(app: &AppState, ui: &Ui, workspace: &str) -> El {
    let viewer = app.screens.workspace.diff_viewer.viewer(workspace);
    content(app, ui, workspace, viewer)
}

fn content(app: &AppState, ui: &Ui, workspace: &str, viewer: &Viewer) -> El {
    let content = match &viewer.load {
        Fetch::Loading => ui::label(copy::LOADING, typography::SMALL, ui.theme.text.faint)
            .px(space::LG)
            .py(space::MD)
            .role("status")
            .key("diff-viewer-loading"),
        Fetch::Failed(reason) => failed(ui, workspace, reason),
        Fetch::Ready(()) if viewer.pane.has_files() || viewer.pane.commit().is_some() => {
            pane(app, ui, workspace)
        }
        Fetch::Ready(()) if viewer.ignore_whitespace && viewer.open_file().is_some() => {
            ui::empty_state(
                ui,
                &icons::PILCROW,
                copy::ONLY_WHITESPACE,
                copy::ONLY_WHITESPACE_DETAIL,
            )
            .key("diff-viewer-only-whitespace")
        }
        Fetch::Ready(()) => ui::empty_state(
            ui,
            &icons::CIRCLE_CHECK,
            copy::NO_DIFF,
            copy::NO_DIFF_DETAIL,
        )
        .key("diff-viewer-no-diff"),
    };
    col().w_full().grow(1.0).min_h(0.0).child(content)
}

fn pane(app: &AppState, ui: &Ui, workspace: &str) -> El {
    let viewer = app.screens.workspace.diff_viewer.viewer(workspace);
    let (reader, writer, fetcher) = (
        workspace.to_owned(),
        workspace.to_owned(),
        workspace.to_owned(),
    );
    let pane = DiffPaneView::new(
        "diff",
        move |app: &AppState| &app.screens.workspace.diff_viewer.viewer(&reader).pane,
        move |app: &mut AppState| {
            &mut app
                .screens
                .workspace
                .diff_viewer
                .viewer_mut(&writer)
                .pane
        },
    )
    .on_fetch_text(move |app: &mut AppState, file| {
        update(
            app,
            Msg::FetchText {
                workspace: fetcher.clone(),
                file,
            },
        );
    });
    let file = app.screens.workspace.file_tab.tab(workspace).open.as_ref();
    let pane = if viewer.open_file().is_some() && file.is_some_and(file_tab::commentable) {
        let (begins, draws, own) = (workspace.to_owned(), workspace.to_owned(), Ui::new(ui.theme));
        pane.comments(
            move |app, lines, tx| file_tab::begin(app, &begins, lines, tx),
            move |app, id| file_tab::draw(app, &own, &draws, id),
        )
    } else {
        pane
    };
    let pane = pane.build(app, ui);
    // Each workspace keeps its own diff, and the kit remembers drawn rows
    // by where they sit in the tree and a revision each diff counts for
    // itself. A place per workspace and per diff shown keeps one's rows
    // out of another's.
    let shown = viewer.shown;
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .key(format!("diff-of-{workspace}-{shown}"))
        .child(pane)
}

fn failed(ui: &Ui, workspace: &str, reason: &str) -> El {
    let retry = Msg::Retry(workspace.to_owned());
    col()
        .w_full()
        .px(space::LG)
        .py(space::MD)
        .gap(space::MD)
        .child(ui::label(
            copy::FAILED,
            typography::BODY_STRONG,
            ui.theme.text.heading,
        ))
        .child(ui::label(reason, typography::SMALL, ui.theme.text.label).wrap())
        .child(
            row().child(
                Button::new(strings::connection::RETRY)
                    .variant(ButtonVariant::Outline)
                    .on_press(move |app: &mut AppState| update(app, retry.clone()))
                    .build(&ui.kit)
                    .key("diff-viewer-retry"),
            ),
        )
        .role("alert")
        .key("diff-viewer-failed")
}
