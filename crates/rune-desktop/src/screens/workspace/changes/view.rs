use archductor_core::archcar::protocol::WorkspaceChangeScope;
use archductor_core::workspace_start::WorkspacePreparing;
use rune::{El, Tx, col, row};
use rune_kit::shell::SidebarRow;
use rune_kit::{Button, ButtonVariant};

use super::super::{Fetch, diff_viewer, file_tab};
use super::{Msg, Panel, scope_picker, update};
use crate::domain::changes::{ChangedFile, LineCounts};
use crate::state::AppState;
use crate::strings::{self, changes as copy};
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons};
use crate::ui::ScrollFaded as _;

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let state = &app.screens.workspace;
    let panel = state.changes.panel(workspace);
    let open = state.diff_viewer.viewer(workspace).open_file();
    let body = match &panel.files {
        Fetch::Loading => note(ui, copy::LOADING).key("changes-loading"),
        // Its files are on their way, and so is another look at them.
        Fetch::Failed(_) if being_made(app, workspace) => {
            note(ui, copy::LOADING).key("changes-loading")
        }
        Fetch::Failed(reason) => failed(ui, workspace, reason),
        Fetch::Ready(files) if files.is_empty() => {
            note(ui, copy::none(&panel.scope)).key("changes-empty")
        }
        Fetch::Ready(files) => list(ui, workspace, panel, files, open),
    };
    col()
        .h_full()
        .min_h(0.0)
        .fill(ui.theme.surface.panel.into())
        .child(header(ui, workspace, panel))
        .child(body)
        .role("region")
        .label(copy::TITLE)
        .key("changes-panel")
}

fn being_made(app: &AppState, workspace: &str) -> bool {
    let facts = app.inventory.workspace(workspace);
    facts.is_some_and(|facts| {
        matches!(
            facts.preparing,
            Some(WorkspacePreparing::Creating | WorkspacePreparing::SettingUp)
        )
    })
}

fn header(ui: &mut Ui, workspace: &str, panel: &Panel) -> El {
    let theme = ui.theme;
    let title = row()
        .gap(space::SM)
        .items_center()
        .child(ui::label(copy::TITLE, typography::HEADING, theme.text.heading));
    let title = match panel.files.ready() {
        Some(files) if !files.is_empty() => title.child(
            ui::label(
                &copy::file_count(files.len()),
                typography::CAPTION,
                theme.text.faint,
            )
            .key("changes-count"),
        ),
        _ => title,
    };
    let header = row()
        .w_full()
        .px(space::LG)
        .py(space::MD)
        .gap(space::XS)
        .items_center()
        .child(title)
        // The picker takes what the title leaves and shortens its label
        // to fit: a commit's subject can be longer than the panel is wide.
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .justify_end()
                .child(scope_picker::view(ui, workspace, panel)),
        );
    match &panel.scope {
        WorkspaceChangeScope::Commit { sha } => {
            let open = diff_viewer::Msg::OpenCommit {
                workspace: workspace.to_owned(),
                sha: sha.clone(),
            };
            header.child(
                ui::icon_button(&icons::GIT_COMPARE, copy::OPEN_COMMIT)
                    .on_press(move |app: &mut AppState| diff_viewer::update(app, open.clone()))
                    .build(&ui.kit)
                    .key("changes-open-commit"),
            )
        }
        WorkspaceChangeScope::All | WorkspaceChangeScope::Uncommitted => header,
    }
}

fn list(
    ui: &Ui,
    workspace: &str,
    panel: &Panel,
    files: &[ChangedFile],
    open: Option<(&str, &WorkspaceChangeScope)>,
) -> El {
    let rows = files.iter().map(|file| {
        let selected = open == Some((file.path.as_str(), &panel.scope));
        file_row(ui, workspace, &panel.scope, file, selected)
    });
    col()
        .w_full()
        // As tall as the panel leaves it, and no taller: a list that grew
        // with its files would end below the panel and never scroll.
        .grow(1.0)
        .min_h(0.0)
        .px(space::SM)
        .pb(space::MD)
        .children(rows)
        .scroll_faded()
        .role("list")
        .label(copy::FILES)
        .key("changes-list")
}

fn file_row(
    ui: &Ui,
    workspace: &str,
    scope: &WorkspaceChangeScope,
    file: &ChangedFile,
    selected: bool,
) -> El {
    let summary = copy::file_summary(file);
    let open = file_tab::Msg::OpenIn {
        workspace: workspace.to_owned(),
        path: file.path.clone(),
        scope: scope.clone(),
    };
    let mut line = SidebarRow::new(&file.path)
        .icon(ui::file_icon(&file.path))
        .height(ui.theme.density.row)
        .selected(selected)
        .trailing(counts(ui, file))
        .on_select(move |app: &mut AppState, _: &mut Tx| file_tab::update(app, open.clone()))
        .build(&ui.kit)
        .description(summary.clone())
        .help(summary)
        .key(format!("change-{}", file.path));
    // The kit cuts a row's name at the end; a path's end says the most.
    for name in line.children.iter_mut().filter(|child| child.key_ref() == Some("label")) {
        name.set_truncate_middle_options(ui::path_cut());
    }
    line
}

/// `Untracked  +3 −1`: the staging label when there is one, then the counts,
/// each count in its own colour and with its own sign.
fn counts(ui: &Ui, file: &ChangedFile) -> El {
    let theme = &ui.theme;
    let trailing = row().gap(space::SM).items_center();
    let trailing = match copy::staging(file.staging) {
        Some(label) => trailing.child(ui::label(label, typography::CAPTION, theme.text.faint)),
        None => trailing,
    };
    match file.counts {
        // A file that only moved has no lines to count.
        LineCounts::Text {
            added: 0,
            removed: 0,
        } => trailing,
        LineCounts::Text { added, removed } => trailing
            .child(ui::label(
                &copy::added(added),
                typography::CODE_SMALL,
                theme.diff.added.accent,
            ))
            .child(ui::label(
                &copy::removed(removed),
                typography::CODE_SMALL,
                theme.diff.removed.accent,
            )),
        LineCounts::Binary => {
            trailing.child(ui::label(copy::BINARY, typography::CAPTION, theme.text.faint))
        }
    }
}

/// A quiet line where the list would be.
fn note(ui: &Ui, text: &str) -> El {
    ui::label(text, typography::SMALL, ui.theme.text.faint)
        .px(space::LG)
        .py(space::MD)
        .role("status")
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
                    .key("changes-retry"),
            ),
        )
        .role("alert")
        .key("changes-failed")
}
