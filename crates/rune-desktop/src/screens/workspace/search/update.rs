use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::text_search::TextSearchResult;
use rune::Tx;

use super::super::file_tab;
use super::state::Choice;
use super::view::{TEXT_KEY, hit_key};
use crate::daemon::DaemonError;
use crate::domain::text_search::Found;
use crate::expect_response;
use crate::state::AppState;

/// How long to wait after a keystroke before searching, in seconds.
const SEARCH_DEBOUNCE: f32 = 0.25;

/// Something that happened in the search of a workspace.
#[derive(Debug, Clone)]
pub enum Msg {
    /// The text or the files to look in were edited.
    Typed(String),
    Toggle { workspace: String, choice: Choice },
    /// Return: search for what is typed now, or open the line the arrow
    /// keys are on when that search is already done.
    Submit(String),
    /// The arrow keys, `step` lines down (up when negative).
    Step { workspace: String, step: isize },
    /// Open the found line at this place in the list.
    Open { workspace: String, hit: usize },
    /// Forget the text, and show the files again.
    Clear(String),
    Searched {
        number: u64,
        result: Result<TextSearchResult, DaemonError>,
    },
}

pub fn update(app: &mut AppState, msg: Msg) {
    let state = &mut app.screens.workspace.search;
    match msg {
        Msg::Typed(workspace) => state.of_mut(&workspace).typing.set(SEARCH_DEBOUNCE),
        Msg::Toggle { workspace, choice } => {
            state.of_mut(&workspace).toggle(choice);
            search(app, &workspace);
        }
        Msg::Submit(workspace) => {
            let search = state.of(&workspace);
            let done = search.query() == search.asked && !search.is_searching();
            if done && search.listed().is_some_and(|found| !found.hits.is_empty()) {
                let hit = search.cursor;
                update(app, Msg::Open { workspace, hit });
            } else {
                self::search(app, &workspace);
            }
        }
        Msg::Step { workspace, step } => {
            let search = state.of_mut(&workspace);
            let count = search.listed().map_or(0, |found| found.hits.len());
            if let Some(last) = count.checked_sub(1) {
                search.cursor = search.cursor.saturating_add_signed(step).min(last);
            }
        }
        Msg::Open { workspace, hit } => {
            let search = state.of_mut(&workspace);
            let Some(found) = search.listed().and_then(|found| found.hits.get(hit)) else {
                return;
            };
            let open = file_tab::Msg::OpenAt {
                path: found.path.clone(),
                place: file_tab::Place {
                    line: found.line,
                    column: found.column,
                    length: found.length,
                },
                workspace,
            };
            search.cursor = hit;
            file_tab::update(app, open);
        }
        Msg::Clear(workspace) => {
            state.of_mut(&workspace).text.replace_text("");
            search(app, &workspace);
        }
        Msg::Searched { number, result } => {
            let Some(search) = state.running(number) else {
                return;
            };
            search.running = None;
            let result = match result {
                Ok(result) => Ok(Found::new(result)),
                // About the machine the app has left.
                Err(DaemonError::Superseded) => return,
                Err(error) => Err(error.to_string()),
            };
            search.found = Some(result);
            search.version += 1;
            search.cursor = 0;
        }
    }
}

/// Ask for what is typed now. An older search still under way is stopped by
/// the service, which knows both are this window's, and its answer dropped.
fn search(app: &mut AppState, workspace: &str) {
    let state = &mut app.screens.workspace.search;
    let number = state.next_number();
    let place = state.place.clone();
    let search = state.of_mut(workspace);
    search.typing.clear();
    search.asked = search.query();
    let Some(query) = search.asked.clone() else {
        search.running = None;
        search.found = None;
        search.version += 1;
        return;
    };
    search.running = Some(number);
    let request = ArchcarRequest::SearchWorkspaceText {
        workspace: workspace.to_owned(),
        query,
        place: Some(place),
    };
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceTextSearch { result, .. } => result)
        });
        update(app, Msg::Searched { number, result });
    });
}

/// Put the keyboard in the search field. What is there is selected, so
/// typing replaces it.
pub fn open(app: &mut AppState, tx: &mut Tx) {
    let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
        return;
    };
    let text = &mut app.screens.workspace.search.of_mut(&workspace).text;
    let end = text.text.len();
    text.set_selection(0, end);
    tx.focus(TEXT_KEY, false);
}

/// Move the arrow keys' line and keep it in view.
pub(super) fn step(app: &mut AppState, workspace: &str, step: isize, tx: &mut Tx) {
    let workspace = workspace.to_owned();
    update(app, Msg::Step { workspace: workspace.clone(), step });
    let cursor = app.screens.workspace.search.of(&workspace).cursor;
    tx.scroll_into_view(hit_key(cursor));
}

/// Once a frame: search for what was typed, once the typing has stopped.
/// True when something a view reads changed.
pub fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let Some(workspace) = app.nav.workspace().map(str::to_owned) else {
        return false;
    };
    let state = &mut app.screens.workspace.search;
    if !state.of_mut(&workspace).typing.poll(now, tx) {
        return false;
    }
    search(app, &workspace);
    true
}
