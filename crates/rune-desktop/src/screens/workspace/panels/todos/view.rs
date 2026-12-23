use archductor_core::workspace::Todo;
use rune::{El, col, icon, row};

use super::super::{Read, chrome};
use super::{Msg, State, update};
use crate::domain::work_items::{TodoOrigin, TodoStatus};
use crate::state::AppState;
use crate::strings::todos as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons, label};

fn send(workspace: &str, msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    let workspace = workspace.to_owned();
    move |app| update(app, &workspace, msg.clone())
}

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let state = &app.screens.workspace.panels.of(workspace).todos;
    let body = match state.list.read() {
        Read::Loading => chrome::loading(ui, "todos-loading"),
        Read::Failed(reason) => chrome::failed(ui, "todos-failed", reason, send(workspace, Msg::Load)),
        Read::Ready { value, stale } => {
            let list = if value.is_empty() {
                chrome::empty(ui, "todos-empty", &icons::CIRCLE_CHECK, copy::EMPTY, copy::EMPTY_DETAIL)
            } else {
                chrome::list("todos", copy::LIST, value.iter().map(|todo| todo_row(ui, todo)).collect())
            };
            let notice = stale.map(|reason| chrome::stale(ui, "todos-stale", reason, send(workspace, Msg::Load)));
            col().w_full().gap(space::LG).children(notice).child(list)
        }
    };
    chrome::panel(
        "panel-todos",
        vec![
            add_form(ui, state, workspace),
            chrome::feedback(ui, "todos-feedback", &state.adding, copy::ADDING),
        ],
        body,
    )
}

fn add_form(ui: &Ui, state: &State, workspace: &str) -> El {
    let field = chrome::text_field(
        ui,
        &state.draft,
        copy::NEW,
        copy::PLACEHOLDER,
        chrome::lens(workspace, |panels| Some(&mut panels.todos.draft)),
        send(workspace, Msg::Add),
    )
    .key("todo-draft");
    let ready = !state.draft.text.trim().is_empty() && !state.adding.is_busy();
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(col().grow(1.0).shrink().min_w(0.0).child(field))
        .child(chrome::action_button(ui, copy::ADD, ready, send(workspace, Msg::Add)).key("todo-add"))
}

fn todo_row(ui: &Ui, todo: &Todo) -> El {
    let theme = &ui.theme;
    let (glyph, color, status, text) = match TodoStatus::parse(&todo.status) {
        TodoStatus::Open => (&icons::CIRCLE_DASHED, theme.text.faint, copy::OPEN, theme.text.body),
        TodoStatus::Done => (&icons::CIRCLE_CHECK, theme.status.success, copy::DONE, theme.text.label),
    };
    let origin = (TodoOrigin::parse(&todo.source) == TodoOrigin::Chat)
        .then(|| label(copy::FROM_CHAT, typography::CAPTION, theme.text.faint));
    row()
        .w_full()
        .gap(space::MD)
        .role("listitem")
        .label(copy::row(status, &todo.text))
        .child(col().pt(space::HAIR).child(icon(glyph, size::ICON).color(color.into())))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(space::HAIR)
                .child(label(&todo.text, typography::BODY, text).wrap())
                .children(origin),
        )
        .child(ui::timestamp(ui, &todo.created_at))
        .key(format!("todo-{}", todo.id))
}
