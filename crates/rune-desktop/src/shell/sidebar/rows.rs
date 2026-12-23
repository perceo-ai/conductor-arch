//! The kinds of row the sidebar draws.

use rune::{El, Icon, Tx};
use rune_kit::shell::{RowStatus, SidebarRow};

use super::model::{ArchductorRow, Watch, WorkspaceRow};
use crate::domain::WorkspaceDrag;
use crate::state::{AppState, Route};
use crate::strings::sidebar as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons};
use crate::update::{Msg, update};

fn go(route: Route) -> impl Fn(&mut AppState, &mut Tx) + 'static {
    move |state, _| update(state, Msg::Navigate(route.clone()))
}

/// A top-level page: Dashboard, Settings and the like.
pub fn page(ui: &Ui, current: &Route, route: Route, label: &str, icon: &'static Icon) -> El {
    let key = match route {
        Route::Dashboard => "page-dashboard",
        Route::Attention => "page-attention",
        Route::History => "page-history",
        Route::Settings => "page-settings",
        Route::Achievements => "page-achievements",
        Route::Workspace { .. }
        | Route::Archductor { .. }
        | Route::Gallery
        | Route::HostSetup => "page-other",
    };
    SidebarRow::new(label)
        .icon(icon)
        .height(ui.theme.density.nav_row)
        .selected(*current == route)
        .on_select(go(route))
        .build(&ui.kit)
        .key(key)
}

pub fn archductor(ui: &Ui, row: &ArchductorRow) -> El {
    let (paused, targets) = match row.watch {
        Watch::Paused => (true, 0),
        Watch::Nothing => (false, 0),
        Watch::Targets(count) => (false, count),
    };
    let summary = copy::archductor_summary(paused, targets, row.needs_input);
    let built = SidebarRow::new(&row.name)
        .icon(&icons::RADAR)
        .height(ui.theme.density.row)
        .selected(row.selected)
        .on_select(go(Route::Archductor { id: row.id }));
    let built = match row.watch {
        Watch::Paused => built.detail(copy::WATCH_PAUSED),
        Watch::Nothing => built,
        Watch::Targets(count) => built.detail(count.to_string()),
    };
    let built = if row.needs_input {
        built.status(RowStatus::Attention)
    } else {
        built
    };
    built
        .build(&ui.kit)
        .description(summary.clone())
        .help(summary)
        .key(format!("archductor-{}", row.id))
}

pub fn workspace(ui: &Ui, row: &WorkspaceRow) -> El {
    let summary = copy::workspace_summary(row.git, row.awaiting_input, row.activity);
    let built = SidebarRow::new(&row.title)
        .avatar(ui::git_glyph(&ui.theme, row.git.kind))
        .height(ui.theme.density.row)
        .selected(row.selected)
        .on_select(go(Route::Workspace {
            name: row.name.clone(),
        }));
    let built = if row.additions + row.deletions > 0 {
        built.detail(copy::diff_stat(row.additions, row.deletions))
    } else {
        built
    };
    let built = if row.awaiting_input {
        built.status(RowStatus::Attention)
    } else if row.activity.is_some() {
        built.status(RowStatus::Busy)
    } else {
        built
    };
    built
        .build(&ui.kit)
        .description(summary.clone())
        .help(summary)
        // Dropped on a workspace pane, it opens there or beside it.
        .drag_payload(WorkspaceDrag {
            name: row.name.clone(),
        })
        .drag_preview_label(row.title.clone())
        .key(format!("workspace-{}", row.name))
}

/// A quiet line where a list would be: loading, empty, or filtered away.
pub fn note(ui: &Ui, text: &str, key: &'static str) -> El {
    ui::label(text, typography::SMALL, ui.theme.text.faint)
        .px(space::MD)
        .py(space::XS)
        .key(key)
}
