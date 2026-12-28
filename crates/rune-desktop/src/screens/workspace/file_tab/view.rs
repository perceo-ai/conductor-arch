use rune::{El, col, el, icon, row};

use super::state::{Mode, OpenFile};
use super::super::{changes, diff_viewer};
use super::{Msg, comments, editor, preview, update};
use crate::state::AppState;
use crate::strings::changes as changes_copy;
use crate::strings::diff_viewer as diff_copy;
use crate::strings::files as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Segments, Ui, icons};

const MODE_KEY: &str = "file-mode";
/// Where the keyboard goes when a file opens: the view switch, which is
/// always there and always first. A file opens in Diff, its first segment.
pub const FOCUS_KEY: &str = "file-mode-0";

/// The key of the switch's segment for `mode`, for handing focus back to it.
pub(super) fn mode_key(file: &OpenFile, mode: Mode) -> String {
    let index = file
        .modes()
        .iter()
        .position(|have| *have == mode)
        .unwrap_or_default();
    format!("{MODE_KEY}-{index}")
}

/// Whether `workspace` has a file open in its tab.
#[must_use]
pub fn is_open(app: &AppState, workspace: &str) -> bool {
    app.screens.workspace.file_tab.tab(workspace).open.is_some()
}

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let tab = app.screens.workspace.file_tab.tab(workspace);
    let Some(file) = &tab.open else {
        return ui::empty_state(
            ui,
            &icons::FILE,
            copy::NOTHING_OPEN,
            copy::NOTHING_OPEN_DETAIL,
        )
        .key("file-tab-empty");
    };
    let body = match file.mode {
        Mode::Diff => col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(diff_viewer::body(app, ui, workspace)),
            )
            .child(hairline(ui))
            .child(comments::view(ui, workspace, &file.comments)),
        Mode::Edit => editor::view(ui, workspace, file),
        Mode::Preview => preview::view(ui, workspace, file),
    };
    col()
        .h_full()
        .min_h(0.0)
        .fill(ui.theme.surface.content.into())
        .child(header(app, ui, workspace, file))
        .child(hairline(ui))
        // Each workspace's file is drawn in a place of its own, so the kit
        // never carries one file's drawn rows over to another's.
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .key(format!("file-of-{workspace}"))
                .child(body),
        )
        .role("region")
        .label(copy::TAB)
        .key("file-tab")
}

pub(super) fn hairline(ui: &Ui) -> El {
    el().w_full()
        .h(size::BORDER)
        .fill(ui.theme.border.hairline.into())
}

const fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Diff => copy::DIFF,
        Mode::Edit => copy::EDIT,
        Mode::Preview => copy::PREVIEW,
    }
}

/// What helps to read the file's changes, while they are on show.
fn review_tools(app: &AppState, ui: &Ui, workspace: &str, file: &OpenFile) -> Vec<El> {
    if file.mode != Mode::Diff {
        return Vec::new();
    }
    let state = &app.screens.workspace;
    let panel = state.changes.panel(workspace);
    let next = changes::next_button(ui, workspace, panel, "file-next-comment");
    let on = state.diff_viewer.viewer(workspace).ignore_whitespace;
    let spaces = diff_viewer::Msg::IgnoreWhitespace {
        workspace: workspace.to_owned(),
        on: !on,
    };
    let spaces = ui::icon_toggle(
        ui,
        &icons::PILCROW,
        diff_copy::IGNORE_WHITESPACE,
        on,
        move |app| diff_viewer::update(app, spaces.clone()),
    )
    .key("file-ignore-whitespace");
    let viewed = panel.viewed(&file.path).map(|viewed| {
        let mark = changes::Msg::SetViewed {
            workspace: workspace.to_owned(),
            path: file.path.clone(),
            viewed: !viewed,
        };
        ui::toggle_button(ui, changes_copy::VIEWED, viewed, move |app| {
            changes::update(app, mark.clone());
        })
        .help(changes_copy::VIEWED_HELP)
        .key("file-viewed")
    });
    next.into_iter().chain([spaces]).chain(viewed).collect()
}

fn header(app: &AppState, ui: &Ui, workspace: &str, file: &OpenFile) -> El {
    let theme = &ui.theme;
    let modes = file.modes();
    let selected = modes
        .iter()
        .position(|mode| *mode == file.mode)
        .unwrap_or_default();
    let switch = modes
        .iter()
        .fold(Segments::tabs(MODE_KEY, copy::MODES), |switch, mode| {
            switch.option(mode_label(*mode))
        })
        .selected(selected);
    let pick = workspace.to_owned();
    let switch = switch.build(ui, move |app: &mut AppState, index| {
        if let Some(mode) = modes.get(index) {
            update(
                app,
                Msg::SetMode {
                    workspace: pick.clone(),
                    mode: *mode,
                },
            );
        }
    });
    let close = Msg::Close(workspace.to_owned());
    let header = row()
        .w_full()
        .px(space::LG)
        .py(space::SM)
        .gap(space::MD)
        .items_center()
        .child(icon(ui::file_icon(&file.path), size::ICON))
        .child(
            ui::path(&file.path, typography::BODY_STRONG, theme.text.heading)
                .shrink()
                .min_w(0.0)
                .key("file-path"),
        );
    // Which changes Diff is showing: all of them, or the list's scope.
    let header = if file.mode == Mode::Diff {
        header.child(
            ui::label(&changes_copy::scope(&file.scope), typography::SMALL, theme.text.label)
                .key("file-scope"),
        )
    } else {
        header
    };
    let header = if file.has_unsaved() {
        header.child(
            el().w(size::DOT)
                .h(size::DOT)
                .radius(radius::PILL)
                .fill(theme.accent.fill.into())
                .role("img")
                .label(copy::UNSAVED)
                .help(copy::UNSAVED)
                .key("file-dirty"),
        )
    } else {
        header
    };
    header
        .child(el().grow(1.0))
        .children(review_tools(app, ui, workspace, file))
        .child(switch)
        .child(
            ui::icon_button(&icons::X, copy::CLOSE)
                .on_press(move |app: &mut AppState| update(app, close.clone()))
                .build(&ui.kit)
                .key("file-close"),
        )
}
