//! Searching in files through the real window: what it asks for and when, the
//! list, the keyboard, and opening a line.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::text_search::{
    TextSearchCut, TextSearchLine, TextSearchQuery, TextSearchResult,
};
use rune::{Key, Mods};

use super::super::file_tab::Mode;
use super::super::file_tests::{README, RETRY, WORKSPACE, daemon};
use super::super::workbench::{self, model::PanelId};
use crate::state::Route;
use crate::strings::search as copy;
use crate::testing::Harness;

/// What the fake service answers a search with.
type Answer = Arc<Mutex<Result<TextSearchResult, String>>>;

fn line(path: &str, number: u32, text: &str, found: &str) -> TextSearchLine {
    let at = |byte: usize| u32::try_from(text[..byte].chars().count()).unwrap();
    let ranges: Vec<[u32; 2]> = text
        .match_indices(found)
        .map(|(start, found)| [at(start), at(start + found.len())])
        .collect();
    TextSearchLine {
        path: path.to_owned(),
        line: number,
        column: ranges[0][0] + 1,
        text: text.to_owned(),
        ranges,
    }
}

fn backoff() -> TextSearchResult {
    TextSearchResult {
        lines: vec![
            line(README, 3, "Retries a failed payment with **exponential backoff**.", "backoff"),
            line(README, 11, "let wait = backoff(3);", "backoff"),
            line(RETRY, 4, "pub fn backoff(attempt: u32) -> Duration {", "backoff"),
        ],
        cut: None,
        skipped: 0,
    }
}

fn start_with(light: bool, answer: Result<TextSearchResult, String>) -> (Harness, Answer) {
    let answer = Arc::new(Mutex::new(answer));
    let (daemon, _) = daemon();
    let served = answer.clone();
    daemon.respond(move |request| match request {
        ArchcarRequest::SearchWorkspaceText {
            workspace, query, ..
        } => {
            let answer = served.lock().unwrap_or_else(PoisonError::into_inner).clone();
            Some(match answer {
                Ok(result) => ArchcarResponse::WorkspaceTextSearch {
                    workspace: workspace.clone(),
                    query: query.clone(),
                    result,
                },
                Err(message) => ArchcarResponse::Error { message },
            })
        }
        _ => None,
    });
    let builder = Harness::builder().daemon(daemon).route(Route::Workspace {
        name: WORKSPACE.to_owned(),
    });
    let mut app = if light {
        builder.light().start()
    } else {
        builder.start()
    };
    app.click("dock-toggle");
    (app, answer)
}

fn start(answer: Result<TextSearchResult, String>) -> (Harness, Answer) {
    start_with(false, answer)
}

/// Every search asked for, with the place it was asked from.
fn searches(app: &Harness) -> Vec<(TextSearchQuery, Option<String>)> {
    app.daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::SearchWorkspaceText { query, place, .. } => Some((query, place)),
            _ => None,
        })
        .collect()
}

fn shortcut(app: &mut Harness) {
    let mods = Mods {
        cmd: true,
        shift: true,
        ..Mods::NONE
    };
    app.press(Key::Command('f'), mods);
}

fn search_for(app: &mut Harness, text: &str) {
    shortcut(app);
    app.type_into("search-text", text);
    app.press(Key::Enter, Mods::NONE);
}

fn text(app: &Harness) -> String {
    let search = app.state().screens.workspace.search.of(WORKSPACE);
    search.text.text.clone()
}

#[test]
fn the_shortcut_shows_the_files_with_the_keyboard_in_the_search() {
    let (mut app, _) = start(Ok(backoff()));
    assert!(!app.has("search-text"), "Changes is the tab on show");
    shortcut(&mut app);
    assert!(app.has("files-tree"), "the files, until something is typed");
    app.press(Key::Text("x".to_owned()), Mods::NONE);
    assert_eq!(text(&app), "x", "focus is on {:?}", app.focused());
    assert!(!app.state().shell.palette.open);

    // Again, with something typed: typing replaces it.
    shortcut(&mut app);
    app.press(Key::Text("y".to_owned()), Mods::NONE);
    assert_eq!(text(&app), "y");
}

#[test]
fn typing_searches_once_it_stops_and_lists_every_line_under_its_file() {
    let (mut app, _) = start(Ok(backoff()));
    shortcut(&mut app);
    app.type_into("search-text", "backoff");
    app.advance(1.0);
    let asked = searches(&app);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0.text, "backoff");
    assert!(asked[0].1.as_deref().is_some_and(|place| place.starts_with("desktop-")));

    assert!(app.has_text(&copy::found(3, 2)));
    let tree = app.dump_tree("search");
    let list = tree.find("search-results").expect("the list is on screen");
    assert_eq!(list.role, "list-box");
    let names: Vec<&str> = list.walk().filter_map(|node| node.name.as_deref()).collect();
    for name in [
        copy::file(README, 2),
        copy::file(RETRY, 1),
        copy::line(11, "let wait = backoff(3);"),
    ] {
        assert!(names.contains(&name.as_str()), "no {name} in {names:?}");
    }
    app.assert_accessible();
    app.snapshot("search-dark");

    let (mut light, _) = start_with(true, Ok(backoff()));
    search_for(&mut light, "backoff");
    light.snapshot("search-light");
}

#[test]
fn the_choices_and_the_files_are_part_of_the_question() {
    let (mut app, _) = start(Ok(backoff()));
    search_for(&mut app, "backoff");
    for toggle in ["search-match-case", "search-whole-word", "search-expression"] {
        app.click(toggle);
    }
    app.type_into("search-files", " src/** ");
    app.advance(1.0);
    let asked = searches(&app);
    let (last, place) = asked.last().unwrap();
    assert_eq!(
        last,
        &TextSearchQuery {
            text: "backoff".to_owned(),
            match_case: true,
            whole_word: true,
            regex: true,
            path_filter: Some("src/**".to_owned()),
        }
    );
    assert_eq!(asked.len(), 5, "one for each change");
    assert!(asked.iter().all(|(_, other)| other == place), "one window, one place");
}

#[test]
fn the_arrows_walk_the_lines_and_return_opens_one() {
    let (mut app, _) = start(Ok(backoff()));
    search_for(&mut app, "backoff");
    app.press(Key::Down, Mods::NONE);
    app.press(Key::Down, Mods::NONE);
    app.press(Key::Down, Mods::NONE);
    app.press(Key::Enter, Mods::NONE);
    let tab = app.state().screens.workspace.file_tab.tab(WORKSPACE);
    let file = tab.open.as_ref().expect("a file is open");
    assert_eq!((file.path.as_str(), file.mode), (RETRY, Mode::Edit));
    assert_eq!(file.editor.buffer.selected(), "backoff");
    assert_eq!(searches(&app).len(), 1, "opening is not searching");

    // The keyboard is still in the search, so the next one is a key away.
    app.press(Key::Up, Mods::NONE);
    app.press(Key::Enter, Mods::NONE);
    let tab = app.state().screens.workspace.file_tab.tab(WORKSPACE);
    assert_eq!(tab.open.as_ref().unwrap().path, README);
    app.snapshot("search-opened");
}

#[test]
fn a_line_opens_where_it_is_pressed() {
    let (mut app, _) = start(Ok(backoff()));
    search_for(&mut app, "backoff");
    app.click("search-hit-2");
    let tab = app.state().screens.workspace.file_tab.tab(WORKSPACE);
    assert_eq!(tab.open.as_ref().unwrap().path, RETRY);
}

#[test]
fn an_answer_to_an_older_search_is_dropped() {
    let (mut app, _) = start(Ok(backoff()));
    search_for(&mut app, "backoff");
    app.change(|state| {
        let result = Ok(TextSearchResult::default());
        super::update(state, super::Msg::Searched { number: 0, result });
    });
    assert!(app.has_text(&copy::found(3, 2)));

}

#[test]
fn escape_or_the_button_brings_the_files_back() {
    let (mut app, _) = start(Ok(backoff()));
    search_for(&mut app, "backoff");
    assert!(!app.has("files-tree"));
    app.press(Key::Escape, Mods::NONE);
    assert!(app.has("files-tree") && !app.has("search-results"));
    app.press(Key::Text("w".to_owned()), Mods::NONE);
    assert_eq!(text(&app), "w", "the keyboard stayed in the field");
    app.click("search-clear");
    app.advance(1.0);
    assert!(app.has("files-tree") && !app.has("search"));
    let asked = searches(&app);
    assert!(asked.iter().all(|(query, _)| !query.text.is_empty()), "{asked:?}");
}

#[test]
fn what_was_not_searched_is_said() {
    let mut partial = backoff();
    partial.cut = Some(TextSearchCut::Time);
    partial.skipped = 2;
    let (mut app, answer) = start(Ok(partial));
    search_for(&mut app, "backoff");
    assert!(app.has_text(copy::cut(TextSearchCut::Time, true)));
    assert!(app.has_text(&copy::skipped(2)));
    app.snapshot("search-partial");

    *answer.lock().unwrap() = Err("this expression is too long or too complex".to_owned());
    app.click("search-expression");
    assert!(app.has_text("This expression is too long or too complex"));
    assert!(!app.has("search-results"));

    *answer.lock().unwrap() = Ok(TextSearchResult::default());
    app.click("search-expression");
    assert!(app.has_text(&copy::found(0, 0)));
}

#[test]
fn return_is_offered_only_when_it_searches_again() {
    let mut stopped = backoff();
    stopped.cut = Some(TextSearchCut::Replaced);
    let (mut app, answer) = start(Ok(stopped));
    search_for(&mut app, "backoff");
    assert!(app.has_text("A newer search stopped this one. Edit the text to search again."));
    assert!(!app.has_text(copy::cut(TextSearchCut::Replaced, false)));

    *answer.lock().unwrap() = Ok(TextSearchResult {
        cut: Some(TextSearchCut::Replaced),
        ..TextSearchResult::default()
    });
    app.click("search-expression");
    assert!(app.has_text("A newer search stopped this one. Press Return to search again."));
    let before = searches(&app).len();
    app.click("search-text");
    app.press(Key::Enter, Mods::NONE);
    assert_eq!(searches(&app).len(), before + 1);
}

#[test]
fn a_thousand_lines_build_only_the_rows_in_view() {
    let lines = (1..=1000)
        .map(|number| line(&format!("src/f{}.rs", number / 50), number, "a needle", "needle"))
        .collect();
    let (mut app, _) = start(Ok(TextSearchResult {
        lines,
        cut: Some(TextSearchCut::Lines),
        skipped: 0,
    }));
    search_for(&mut app, "needle");
    let built = app.keys().iter().filter(|key| key.contains("search-hit-")).count();
    assert!((5..200).contains(&built), "{built} rows are built");
    app.press(Key::Up, Mods::NONE);
    for _ in 0..60 {
        app.press(Key::Down, Mods::NONE);
    }
    app.settle();
    assert!(app.has("search-hit-60"), "the arrows bring their line into view");
}

#[test]
fn each_workspace_keeps_its_own_search_under_its_name() {
    let (mut app, _) = start(Ok(backoff()));
    search_for(&mut app, "backoff");
    app.change(|state| {
        let search = &mut state.screens.workspace.search;
        assert_eq!(search.of("sidebar-polish").text.text, "");
        search.rename(WORKSPACE, "renamed");
        assert_eq!(search.of("renamed").text.text, "backoff");
        search.rename("renamed", WORKSPACE);
    });
    app.change(|app| workbench::update(app, workbench::Msg::Activate(PanelId::Changes)));
    shortcut(&mut app);
    assert!(app.has_text(&copy::found(3, 2)), "it is still there");
}
