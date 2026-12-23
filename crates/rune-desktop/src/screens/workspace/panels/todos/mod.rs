//! The Todos panel: what is left to do in the workspace, and a field to add
//! to it. Todos cannot be ticked off here: the daemon has no request for
//! that yet.

#[cfg(test)]
mod tests;
mod view;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::workspace::Todo;
use rune::TextEdit;

use super::{Resource, read};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::todos as copy;
use crate::ui::AsyncAction;

pub use view::view;

#[derive(Default)]
pub struct State {
    pub list: Resource<Vec<Todo>>,
    /// What is typed in the "new todo" field.
    pub draft: TextEdit,
    pub adding: AsyncAction,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Load,
    /// Add what is typed.
    Add,
    Added(Result<Todo, DaemonError>),
}

pub fn update(app: &mut AppState, workspace: &str, msg: Msg) {
    match msg {
        Msg::Load => read(
            app,
            workspace,
            ArchcarRequest::ListTodos {
                workspace: workspace.to_owned(),
            },
            |panels| &mut panels.todos.list,
            |response| expect_response!(response, ArchcarResponse::Todos { todos, .. } => todos),
        ),
        Msg::Add => add(app, workspace),
        Msg::Added(result) => {
            let Some(panels) = app.screens.workspace.panels.of_mut(workspace) else {
                return;
            };
            let state = &mut panels.todos;
            match result {
                Ok(todo) => {
                    state.draft = TextEdit::new("");
                    state.adding = AsyncAction::Idle;
                    if let Some(todos) = state.list.value_mut() {
                        todos.push(todo);
                    }
                    update(app, workspace, Msg::Load);
                }
                Err(DaemonError::Superseded) => state.adding = AsyncAction::Idle,
                // What was typed stays in the field, to send again.
                Err(error) => {
                    state.adding = AsyncAction::Failed(copy::not_added(&error.to_string()));
                }
            }
        }
    }
}

fn add(app: &mut AppState, workspace: &str) {
    let Some(panels) = app.screens.workspace.panels.of_mut(workspace) else {
        return;
    };
    let state = &mut panels.todos;
    let text = state.draft.text.trim().to_owned();
    if text.is_empty() || state.adding.is_busy() {
        return;
    }
    state.adding = AsyncAction::Busy;
    let request = ArchcarRequest::AddTodo {
        workspace: workspace.to_owned(),
        text,
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::TodoAdded { todo } => todo)
        });
        update(app, &workspace, Msg::Added(result));
    });
}
