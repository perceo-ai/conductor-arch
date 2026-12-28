//! The kinds of row the sidebar draws.

use rune::{El, Icon, Tx, el, icon, row};
use rune_kit::shell::{RowStatus, SidebarRow};

use super::marks::{self, Mark};
use super::model::{ArchductorRow, Watch, WorkspaceRow};
use super::{ask, drag, menus, peeks, selection};
use crate::domain::{Activity, WorkspaceDrag};
use crate::screens::workspace::{alerts, composer};
use crate::state::{AppState, Route};
use crate::strings::{self, sidebar as copy};
use crate::strings::{sidebar_menus, sidebar_peeks};
use crate::theme::{radius, size, space, typography};
use crate::ui::menu::context;
use crate::ui::{self, PeekCard, Ui, icons};
use crate::update::{Msg, update};

fn go(route: Route) -> impl Fn(&mut AppState, &mut Tx) + 'static {
    move |state, _| update(state, Msg::Navigate(route.clone()))
}

/// A click on a workspace opens it. On the one already open, it goes to the
/// chat there that has waited longest for the person. With Command or
/// Shift held it selects.
fn choose(row: &WorkspaceRow) -> impl Fn(&mut AppState, &mut Tx) + 'static {
    let (id, name) = (row.id, row.name.clone());
    move |app, tx| {
        let by_pointer = tx.press_point().is_some();
        selection::choose(app, id, &name, tx.mods(), by_pointer);
    }
}

/// A top-level page: Dashboard, Settings and the like.
pub fn page(ui: &Ui, current: &Route, route: Route, label: &str, icon: &'static Icon) -> El {
    let key = match route {
        Route::Dashboard => "page-dashboard",
        Route::Attention => "page-attention",
        Route::History => "page-history",
        Route::Settings => "page-settings",
        Route::Achievements => "page-achievements",
        Route::Usage => "page-usage",
        Route::Schedules => "page-schedules",
        Route::Workspace { .. } | Route::Archductor { .. } | Route::Gallery | Route::HostSetup => {
            "page-other"
        }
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
        Watch::Targets(count) => built
            .detail(count.to_string())
            .trailing(mark(&icons::EYE, ui.theme.text.faint)),
    };
    let built = if row.needs_input {
        built.status(RowStatus::Attention)
    } else {
        built
    };
    let key = ask::archductor_key(row.id);
    let id = row.id;
    let built = built
        .build(&ui.kit)
        .description(summary.clone())
        .help(summary);
    context(built, &key, sidebar_menus::ARCHDUCTOR_MENU, move |app| {
        menus::archductor(app, id)
    })
    .key(key)
}

pub fn workspace(app: &AppState, ui: &mut Ui, row: &WorkspaceRow) -> El {
    let summary = copy::workspace_summary(
        row.git,
        row.pinned,
        row.mark().map(Mark::sentence),
        row.activity,
    );
    let finished = alerts::workspace_finished(app, &row.name);
    let summary = if finished {
        strings::alerts::with_finished(&summary)
    } else {
        summary
    };
    // The workspace on show says it itself: in the message, or on its tab.
    let unsent = !row.selected && composer::workspace_has_draft(app, row.id);
    let summary = if unsent {
        copy::with_unsent(&summary)
    } else {
        summary
    };
    let chosen = app.shell.sidebar_state.selected.contains(&row.id);
    let summary = if chosen {
        strings::sidebar_arrange::with_selected(&summary)
    } else {
        summary
    };
    // An agent waiting for an answer is not at work: the row keeps its
    // branch glyph and says so with the mark at its end. Nor is one that is
    // alive and parked after its turn: the daemon counts it among the
    // workspace's sessions for as long as its process lives.
    let working = row.activity.is_some_and(Activity::at_work) && !row.awaiting_input;
    // A finished chat nobody has read outranks the git state until it is
    // seen, as in the Electron app: the state is one click away, the reply
    // is what is waiting.
    let unread = finished && !working && !row.awaiting_input;
    let lead = if working {
        spinner(ui)
    } else if unread {
        finished_dot(ui)
    } else {
        ui::git_glyph(&ui.theme, row.git.kind)
    };
    let built = SidebarRow::new(&row.title)
        .avatar(lead)
        .height(ui.theme.density.row)
        .selected(row.selected)
        .on_select(choose(row));
    let built = match extras(ui, row, unsent) {
        Some(extras) => built.trailing(extras),
        None => built,
    };
    let built = match row.mark() {
        Some(mark) => built.status(marks::status(ui, mark)),
        None => built,
    };
    let key = ask::workspace_key(&row.name);
    let name = row.name.clone();
    // No tooltip here: the peek card says the same and more, and the two
    // would open on top of each other.
    let built = built
        .build(&ui.kit)
        .description(summary)
        // Dropped on a workspace pane, it opens there or beside it.
        .drag_payload(WorkspaceDrag {
            name: row.name.clone(),
        })
        .drag_preview_label(row.title.clone());
    let built = drag::row(app, ui, built, row.id);
    let built = if chosen {
        built.fill(ui.theme.accent.wash.into())
    } else {
        built
    };
    let built = context(built, &key, sidebar_menus::WORKSPACE_MENU, move |app| {
        menus::workspace(app, &name)
    })
    .key(key.clone());
    PeekCard::new(&format!("peek-{key}"), sidebar_peeks::WORKSPACE_DETAILS)
        .anchor(&key)
        .build(app, ui, built, |ui| peeks::workspace(app, ui, &row.name))
}

/// What leads a workspace's row while an agent or a script is at work in
/// it, in place of the branch glyph: the spinner a working chat's tab
/// shows too. Decoration only; the row's description says what is at work.
fn spinner(ui: &Ui) -> El {
    ui::working_spinner(ui).key("working")
}

/// What leads a workspace's row while a chat in it has finished unread, in
/// place of the branch glyph: a dot in the accent colour, in the glyph's
/// box so the name beside it stays put. Decoration only; the row's
/// description says a chat finished.
fn finished_dot(ui: &Ui) -> El {
    let dot = el()
        .size(size::DOT_LEAD, size::DOT_LEAD)
        .radius(radius::PILL)
        .fill(ui.theme.accent.fill.into());
    row()
        .size(size::ICON, size::ICON)
        .items_center()
        .justify_center()
        .child(dot)
        .key("finished")
}

/// What sits at the end of a workspace row, before its mark: the pencil of an
/// unsent message, the pin, and how much it changes. Decoration only; the
/// row's description says the same in words.
fn extras(ui: &Ui, workspace: &WorkspaceRow, unsent: bool) -> Option<El> {
    let theme = &ui.theme;
    let pencil = unsent.then(|| mark(&icons::PENCIL, theme.text.faint).key("unsent"));
    let pin = workspace
        .pinned
        .then(|| mark(&icons::ARROW_UP, theme.text.faint));
    let changed = workspace.additions + workspace.deletions > 0;
    let stat = |text: String, color| ui::label(&text, typography::CODE_SMALL, color);
    let added = changed.then(|| {
        stat(
            copy::additions(workspace.additions),
            theme.diff.added.accent,
        )
    });
    let removed = changed.then(|| {
        stat(
            copy::deletions(workspace.deletions),
            theme.diff.removed.accent,
        )
    });
    let parts: Vec<El> = pencil
        .into_iter()
        .chain(pin)
        .chain(added)
        .chain(removed)
        .collect();
    (!parts.is_empty()).then(|| {
        row()
            .items_center()
            .gap(space::XS)
            .children(parts)
            .a11y_hidden()
            .key("marks")
    })
}

fn mark(glyph: &'static Icon, color: crate::theme::Rgba) -> El {
    icon(glyph, size::ICON_SM).color(color.into()).a11y_hidden()
}

/// A quiet line where a list would be: loading or empty.
pub fn note(ui: &Ui, text: &str, key: &'static str) -> El {
    ui::label(text, typography::SMALL, ui.theme.text.faint)
        .px(space::MD)
        .py(space::XS)
        .key(key)
}
