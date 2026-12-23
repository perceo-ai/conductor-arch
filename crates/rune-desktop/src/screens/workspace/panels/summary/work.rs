//! The open work: tasks and todos as one list. A task's status can be
//! changed here; a todo's cannot, because the daemon has no request for it.

use archductor_core::workspace::Todo;
use rune::{El, Icon, col, icon, row};

use super::super::{Read, Resource, chrome};
use super::view::send;
use super::{Msg, State, update};
use crate::domain::work_items::{TaskStatus, WorkItem, WorkKind, merge};
use crate::state::AppState;
use crate::strings::summary as copy;
use crate::theme::{Rgba, Theme, size, space, typography};
use crate::ui::{Select, SelectLook, Ui, icons, label};

fn status_name(status: &TaskStatus) -> &str {
    match status {
        TaskStatus::Todo => copy::TO_DO,
        TaskStatus::InProgress => copy::IN_PROGRESS,
        TaskStatus::Blocked => copy::BLOCKED,
        TaskStatus::Review => copy::REVIEW,
        TaskStatus::Done => copy::DONE,
        TaskStatus::Unknown(name) => name,
    }
}

/// A status's glyph and colour. The glyph alone tells them apart.
const fn status_look(theme: &Theme, status: &TaskStatus) -> (&'static Icon, Rgba) {
    match status {
        TaskStatus::Blocked => (&icons::CIRCLE_X, theme.status.error),
        TaskStatus::InProgress => (&icons::CIRCLE_DOT, theme.text.label),
        TaskStatus::Review => (&icons::EYE, theme.text.label),
        TaskStatus::Done => (&icons::CIRCLE_CHECK, theme.status.success),
        TaskStatus::Todo | TaskStatus::Unknown(_) => (&icons::CIRCLE_DASHED, theme.text.faint),
    }
}

pub fn section(
    app: &AppState,
    ui: &mut Ui,
    workspace: &str,
    state: &State,
    todos: &Resource<Vec<Todo>>,
) -> El {
    let reload = send(workspace, Msg::Load);
    let body = match (state.tasks.read(), todos.read()) {
        (Read::Failed(reason), _) | (_, Read::Failed(reason)) => {
            chrome::failed(ui, "summary-work-failed", reason, reload)
        }
        (Read::Loading, _) | (_, Read::Loading) => chrome::loading(ui, "summary-work-loading"),
        (
            Read::Ready { value: tasks, stale },
            Read::Ready {
                value: todos,
                stale: todos_stale,
            },
        ) => {
            let items = merge(tasks, todos);
            let list = if items.is_empty() {
                label(copy::NO_WORK, typography::SMALL, ui.theme.text.label).key("summary-work-empty")
            } else {
                let busy = state.action.is_busy();
                let rows = items.iter().map(|item| item_row(app, ui, workspace, item, busy)).collect();
                chrome::list("summary-work", copy::WORK, rows)
            };
            let notice = stale
                .or(todos_stale)
                .map(|reason| chrome::stale(ui, "summary-work-stale", reason, reload));
            col().w_full().gap(space::LG).children(notice).child(list)
        }
    };
    col()
        .w_full()
        .gap(space::MD)
        .child(chrome::section(ui, copy::WORK))
        .child(body)
}

fn item_row(app: &AppState, ui: &mut Ui, workspace: &str, item: &WorkItem, busy: bool) -> El {
    let theme = ui.theme;
    let (glyph, color) = status_look(&theme, &item.status);
    let mut facts: Vec<String> = item.owner.iter().cloned().collect();
    if !item.areas.is_empty() {
        facts.push(copy::areas(&item.areas));
    }
    if item.from_chat {
        facts.push(copy::FROM_CHAT.to_owned());
    }
    let facts = (!facts.is_empty())
        .then(|| label(&copy::facts(&facts), typography::CAPTION, theme.text.faint).wrap());
    let blocked = item.blocked_reason.as_deref().map(|reason| {
        label(&copy::blocked_because(reason), typography::SMALL, theme.status.error).wrap()
    });
    let (slug, status) = match item.kind {
        WorkKind::Task if !busy => ("task", status_select(app, ui, workspace, item)),
        WorkKind::Task => (
            "task",
            label(status_name(&item.status), typography::SMALL, theme.text.label),
        ),
        WorkKind::Todo => (
            "todo",
            label(status_name(&item.status), typography::SMALL, theme.text.label),
        ),
    };
    row()
        .w_full()
        .gap(space::MD)
        .role("listitem")
        .label(copy::facts(&[
            status_name(&item.status).to_owned(),
            item.title.clone(),
        ]))
        .child(col().pt(space::HAIR).child(icon(glyph, size::ICON).color(color.into())))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(space::HAIR)
                .child(label(&item.title, typography::BODY, theme.text.body).wrap())
                .children(facts)
                .children(blocked),
        )
        .child(status)
        .key(format!("work-{slug}-{}", item.id))
}

/// The control that changes a task's status.
fn status_select(app: &AppState, ui: &mut Ui, workspace: &str, item: &WorkItem) -> El {
    let task = item.id;
    let name = workspace.to_owned();
    // A status this build does not know is still offered, as the current
    // choice, so the control never shows a blank.
    let unknown = matches!(item.status, TaskStatus::Unknown(_)).then_some(&item.status);
    Select::new(&format!("task-{task}-status"), &copy::status_of(&item.title))
        .choices(
            TaskStatus::CHOICES
                .iter()
                .chain(unknown)
                .map(|status| (status.wire(), status_name(status))),
        )
        .current(Some(item.status.wire()))
        .look(SelectLook::Compact)
        .build(app, ui, move |app, id| {
            let status = TaskStatus::parse(id);
            update(app, &name, Msg::SetStatus { task, status });
        })
}
