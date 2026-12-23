//! Every change to History's own state.

use super::state::Filter;
use crate::state::AppState;

#[derive(Debug, Clone, Copy)]
pub enum Msg {
    Show(Filter),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Show(filter) => app.screens.history.filter = filter,
    }
}
