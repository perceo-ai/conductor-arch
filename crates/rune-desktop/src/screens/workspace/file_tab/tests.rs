//! The file tab through the real window: its three views, saving, the draft
//! that outlives a switch, a file that changed on disk, and review comments.

mod parity;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};
use rune::{Key, Mods};
use rune_kit::diff::{LineRange, LineRef, Side};

use super::super::file_tests::{
    DUMP, Disk, LEGACY, LOGO, OTHER_WORKSPACE, README, RETRY, WORKSPACE, asked, comment, open, start, start_with,
};
use super::{Mode, Msg, OpenFile, Place};
use crate::screens::workspace::file_tab;
use crate::os::Platform;
use crate::state::Route;
use crate::update::Msg as ShellMsg;
use crate::domain::workspace_file::FileRefusal;
use crate::strings::files as copy;
use crate::testing::Harness;

const DIFF_TAB: &str = "file-mode-0";
const EDIT_TAB: &str = "file-mode-1";
const PREVIEW_TAB: &str = "file-mode-2";

fn file(app: &Harness) -> &OpenFile {
    let tab = app.state().screens.workspace.file_tab.tab(WORKSPACE);
    tab.open.as_ref().expect("a file is open")
}

fn edit(app: &mut Harness, path: &str) {
    open(app, path);
    app.click(EDIT_TAB);
    assert!(app.has("file-editor"), "have {:?}", app.keys());
}

fn save_key(app: &mut Harness) {
    let mods = Mods {
        cmd: true,
        ..Mods::NONE
    };
    app.press(Key::Command('s'), mods);
}

fn writes(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::WriteWorkspaceFile { .. })
    })
}

fn file_changed(app: &mut Harness) {
    app.emit(ArchcarEvent::WorkspaceGitChanged {
        workspace: WORKSPACE.to_owned(),
    });
}

#[test]
fn a_file_opens_on_its_changes_with_its_comments() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    assert_eq!(file(&app).mode, Mode::Diff);
    assert!(app.has("diff"));
    assert!(app.has("file-comment-1"));
    assert!(app.has("file-comment-2"));
    assert!(!app.has("file-comment-3"), "that one is on another file");
    assert!(app.has_text(&copy::line(5)));
    assert!(app.has_text(copy::WHOLE_FILE));

    let tree = app.dump_tree("file-diff");
    let modes = tree.find_role("tab-list", copy::MODES).expect("the view switch");
    let names: Vec<&str> = modes
        .walk()
        .filter(|node| node.role == "tab")
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert_eq!(names, [copy::DIFF, copy::EDIT], "Rust has no preview");
    assert!(tree.find("file-comments-list").is_some_and(|list| list.role == "list"));

    app.assert_accessible();
    app.snapshot("file-diff-dark");
    let (mut light, _) = start_with(true);
    open(&mut light, RETRY);
    light.snapshot("file-diff-light");
}

#[test]
fn a_file_with_no_changes_says_so() {
    let (mut app, _) = start();
    open(&mut app, README);
    assert!(app.has("diff-viewer-no-diff"));
    assert!(app.has_text(crate::strings::diff_viewer::NO_DIFF));
}

#[test]
fn the_editor_is_named_for_its_file_and_shows_the_language() {
    let (mut app, _) = start();
    edit(&mut app, RETRY);
    let tree = app.dump_tree("file-edit");
    let editor = tree
        .find_role("multiline-text-input", &copy::editor(RETRY))
        .expect("the editor is named for its file");
    assert_eq!(editor.description.as_deref(), Some(copy::EDITOR_KEYS));
    assert!(app.has_text("Rust"));
    assert!(!app.has("file-dirty"));

    app.assert_accessible();
    app.snapshot("file-edit-dark");
    let (mut light, _) = start_with(true);
    edit(&mut light, RETRY);
    light.snapshot("file-edit-light");
}

#[test]
fn an_edit_marks_the_file_and_saving_clears_the_mark() {
    let (mut app, disk) = start();
    edit(&mut app, RETRY);
    app.type_into("file-editor", "// capped\n");
    assert!(file(&app).editor.dirty);
    assert!(app.has("file-dirty"));
    app.assert_accessible();
    app.snapshot("file-dirty-dark");

    app.click("file-save");
    assert!(!file(&app).editor.dirty);
    assert!(!app.has("file-dirty"));
    assert!(app.has_text(copy::SAVED));
    assert!(disk.read(RETRY).is_some_and(|text| text.contains("// capped")));
    assert_eq!(writes(&app), 1);
}

#[test]
fn the_save_shortcut_saves_and_escape_leaves_the_editor() {
    let (mut app, disk) = start();
    edit(&mut app, RETRY);
    app.type_into("file-editor", "// keyed\n");
    save_key(&mut app);
    assert!(disk.read(RETRY).is_some_and(|text| text.contains("// keyed")));
    assert!(!file(&app).editor.dirty);

    // Saving an unchanged file writes nothing.
    save_key(&mut app);
    assert_eq!(writes(&app), 1);

    app.press(Key::Escape, Mods::default());
    assert_eq!(app.focused().as_deref(), Some(EDIT_TAB));
}

#[test]
fn a_draft_outlives_a_change_of_view_and_a_change_of_file() {
    let (mut app, disk) = start();
    edit(&mut app, RETRY);
    app.type_into("file-editor", "// draft\n");

    app.click(DIFF_TAB);
    app.click(EDIT_TAB);
    assert!(file(&app).editor.buffer.text.contains("// draft"));

    open(&mut app, README);
    assert!(!app.has("file-dirty"), "the other file is clean");
    open(&mut app, RETRY);
    app.click(EDIT_TAB);
    assert!(file(&app).editor.buffer.text.contains("// draft"));
    assert!(app.has("file-dirty"));
    assert!(!disk.read(RETRY).is_some_and(|text| text.contains("// draft")));

    // Closing the tab keeps it too.
    app.click("file-close");
    assert!(!app.has("file-tab"));
    edit(&mut app, RETRY);
    assert!(file(&app).editor.buffer.text.contains("// draft"));
}

#[test]
fn markdown_previews_the_text_being_edited() {
    let (mut app, _) = start();
    open(&mut app, README);
    app.click(PREVIEW_TAB);
    assert!(app.has("file-preview"), "have {:?}", app.keys());
    assert!(app.has_text("Payments retry"));
    app.dump_tree("file-preview");
    app.assert_accessible();
    app.snapshot("file-preview-dark");

    app.click(EDIT_TAB);
    app.type_into("file-editor", "Unsaved words. ");
    app.click(PREVIEW_TAB);
    let shown = app.texts().join(" ");
    assert!(shown.contains("Unsaved words."), "the preview shows the draft: {shown}");
}

#[test]
fn a_file_that_cannot_be_edited_says_why_in_plain_words() {
    for (path, title, name) in [
        (LOGO, copy::refusal_title(&FileRefusal::Binary), "file-refused-binary"),
        (
            DUMP,
            copy::refusal_title(&FileRefusal::TooLarge(None)),
            "file-refused-large",
        ),
        (LEGACY, copy::refusal_title(&FileRefusal::NotUtf8), "file-refused-encoding"),
    ] {
        let (mut app, _) = start();
        edit_refused(&mut app, path);
        assert!(app.has_text(title), "{path}: have {:?}", app.texts());
        let shown = app.texts().join(" ");
        assert!(!shown.contains("cannot be edited:"), "no daemon wording: {shown}");
        assert!(!app.has("file-save"));
        app.assert_accessible();
        app.snapshot(&format!("{name}-dark"));
    }
}

fn edit_refused(app: &mut Harness, path: &str) {
    open(app, path);
    app.click(EDIT_TAB);
    assert!(app.has("file-refused"), "have {:?}", app.keys());
}

#[test]
fn a_clean_file_follows_the_disk() {
    let (mut app, disk) = start();
    edit(&mut app, RETRY);
    disk.write(RETRY, "pub fn rewritten() {}\n");
    file_changed(&mut app);
    assert_eq!(file(&app).editor.buffer.text, "pub fn rewritten() {}\n");
    assert!(!app.has("file-conflict"));
}

#[test]
fn an_edited_file_that_changed_on_disk_asks_what_to_do() {
    let (mut app, disk) = start();
    edit(&mut app, RETRY);
    app.type_into("file-editor", "// mine\n");
    disk.write(RETRY, "pub fn theirs() {}\n");
    file_changed(&mut app);
    assert!(app.has("file-conflict"));
    assert!(app.has_text(copy::CHANGED_ON_DISK));
    assert!(file(&app).editor.buffer.text.contains("// mine"), "nothing is lost");
    app.assert_accessible();
    app.snapshot("file-conflict-dark");

    // Reloading discards the edit, so it asks first.
    app.click("file-conflict-reload");
    assert!(app.has_text(copy::RELOAD_TITLE));
    app.click_role("button", copy::RELOAD_CONFIRM);
    assert_eq!(file(&app).editor.buffer.text, "pub fn theirs() {}\n");
    assert!(!app.has("file-conflict"));
    assert!(!app.has("file-dirty"));
}

#[test]
fn keeping_my_changes_saves_over_the_disk() {
    let (mut app, disk) = start();
    edit(&mut app, RETRY);
    app.type_into("file-editor", "// mine\n");
    disk.write(RETRY, "pub fn theirs() {}\n");
    file_changed(&mut app);
    app.click("file-conflict-keep");
    assert!(!app.has("file-conflict"));
    app.click("file-save");
    assert!(disk.read(RETRY).is_some_and(|text| text.contains("// mine")));
}

#[test]
fn saving_over_a_file_that_just_changed_stops_and_asks() {
    let (mut app, disk) = start();
    edit(&mut app, RETRY);
    app.type_into("file-editor", "// mine\n");
    // No event arrived: the save itself notices.
    disk.write(RETRY, "pub fn theirs() {}\n");
    app.click("file-save");
    assert!(app.has("file-conflict"));
    assert_eq!(writes(&app), 0);
    assert_eq!(disk.read(RETRY).as_deref(), Some("pub fn theirs() {}\n"));
}

#[test]
fn a_comment_can_be_added_on_a_line_or_on_the_whole_file() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    app.type_into("file-comment-line", "seven");
    app.type_into("file-comment-body", "Name the constant.");
    assert!(app.has("file-comment-line-problem"));
    app.assert_accessible();
    // Enter in the comment box asks to add, as the button does. Pressing the
    // button here, where nothing then changes, trips a debug assertion in
    // Rune's paint cache while the diff view is on show: issue 433.
    app.press(Key::Enter, Mods::default());
    assert!(!app.has("file-comment-4"), "a bad line number adds nothing");

    app.change(|app| {
        let tab = app.screens.workspace.file_tab.tab_mut(WORKSPACE);
        if let Some(file) = &mut tab.open {
            file.comments.line.clear();
        }
    });
    app.type_into("file-comment-line", "7");
    app.click("file-comment-add");
    assert!(app.has("file-comment-4"));
    assert!(app.has_text("Name the constant."));
    assert!(app.has_text(&copy::line(7)));
    assert!(file(&app).comments.body.text.is_empty(), "the form is ready for the next");
    let sent = app.daemon.requests().into_iter().any(|request| {
        matches!(
            request,
            ArchcarRequest::AddReviewComment { line_number: Some(7), ref file_path, .. }
                if file_path == RETRY
        )
    });
    assert!(sent);
    app.snapshot("file-comments-dark");
}

fn open_in(app: &mut Harness, path: &str, scope: WorkspaceChangeScope) {
    let path = path.to_owned();
    app.change(move |state| {
        file_tab::update(
            state,
            Msg::OpenIn {
                workspace: WORKSPACE.to_owned(),
                path,
                scope,
            },
        );
    });
}

fn diffs(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::GetWorkspaceDiff { .. })
    })
}

#[test]
fn choosing_an_open_file_in_changes_shows_its_diff_in_the_same_scope() {
    let (mut app, _) = start();
    for view in [EDIT_TAB, PREVIEW_TAB] {
        open(&mut app, README);
        app.click(view);
        assert_ne!(file(&app).mode, Mode::Diff);
        let scope = file(&app).scope.clone();
        open_in(&mut app, README, scope);
        assert_eq!(file(&app).mode, Mode::Diff, "from {view}");
        assert!(app.has("diff-viewer-no-diff"), "the diff view is on show");
    }
}

#[test]
fn opening_an_open_file_again_keeps_its_view() {
    let (mut app, _) = start();
    open(&mut app, README);
    app.click(PREVIEW_TAB);
    open(&mut app, README);
    assert_eq!(file(&app).mode, Mode::Preview);
}

#[test]
fn a_diff_left_behind_is_read_again_on_return() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    assert_eq!(file(&app).mode, Mode::Diff);
    app.dispatch(ShellMsg::Navigate(Route::Workspace {
        name: OTHER_WORKSPACE.to_owned(),
    }));
    let away = diffs(&app);
    file_changed(&mut app);
    assert_eq!(diffs(&app), away, "not while it is off screen");
    app.dispatch(ShellMsg::Navigate(Route::Workspace {
        name: WORKSPACE.to_owned(),
    }));
    assert_eq!(diffs(&app), away + 1, "the patch it shows may be out of date");
    assert!(app.has("diff"));
}

fn open_at(app: &mut Harness, path: &str, place: Place) {
    let path = path.to_owned();
    app.change(move |state| {
        file_tab::update(
            state,
            Msg::OpenAt {
                workspace: WORKSPACE.to_owned(),
                path,
                place,
            },
        );
    });
}

/// Where the marked text is, against the editor's own viewport.
fn found_in_view(app: &Harness) -> bool {
    let (Some(found), Some(tab), Some(footer)) =
        (app.rect("file-found"), app.rect("file-tab"), app.rect("file-status"))
    else {
        return false;
    };
    // The mark is painted a little past its letters.
    let slack = 1.0;
    found[0] >= tab[0]
        && found[0] + found[2] <= tab[0] + tab[2] + slack
        && found[1] >= tab[1]
        && found[1] + found[3] <= footer[1]
}

/// A file far taller and wider than the window, with `needle` on two lines.
fn tall(disk: &Disk) {
    let mut lines: Vec<String> = (1..=900).map(|line| format!("line {line}")).collect();
    lines[699] = format!("{} é needle", "wide ".repeat(100));
    lines[9] = "a needle".to_owned();
    disk.write(RETRY, &lines.join("\n"));
}

const FAR: Place = Place {
    line: 700,
    column: 504,
    length: 6,
};

#[test]
fn a_file_opened_at_a_place_shows_it_marked_and_in_view() {
    let (mut app, disk) = start();
    tall(&disk);
    open_at(&mut app, RETRY, FAR);
    app.settle();
    let editor = &file(&app).editor;
    assert_eq!(file(&app).mode, Mode::Edit);
    assert_eq!(editor.buffer.selected(), "needle");
    assert_eq!(&editor.buffer.text[editor.found().unwrap()], "needle");
    app.snapshot("file-opened-at-a-place");
    assert!(found_in_view(&app), "{:?}", app.rect("file-found"));

    // The same file again, at another place: nothing is read twice.
    open_at(
        &mut app,
        RETRY,
        Place {
            line: 10,
            column: 3,
            length: 6,
        },
    );
    app.settle();
    assert!(found_in_view(&app), "{:?}", app.rect("file-found"));
    let reads = asked(&app, |request| {
        matches!(request, ArchcarRequest::ReadWorkspaceFile { .. })
    });
    assert_eq!(reads, 1);

    // It is gone to once: scrolling away stays away.
    app.wheel("file-tab", 4000.0);
    app.settle();
    assert!(!found_in_view(&app));
}

#[test]
fn a_comment_stands_under_its_lines_and_can_be_resolved_there() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    assert!(!app.has("diff-comment-1"), "that one is resolved already");
    app.type_into("file-comment-line", "4-5");
    app.type_into("file-comment-body", "Why sixty? Name the constant.");
    app.click("file-comment-add");
    let tree = app.tree();
    let first = tree.find("diff-comment-4").expect("drawn in the diff");
    assert!(first.walk().any(|node| node.name.as_deref() == Some(copy::place(Some(4), Some(5)).as_str())));
    app.assert_accessible();
    app.snapshot("diff-comments-dark");

    // By key, not by mouse: Rune's paint cache, issue 433.
    app.focus("diff-comment-resolve-4");
    app.press(Key::Enter, Mods::default());
    assert!(!app.has("diff-comment-4"), "a resolved one leaves the diff");
    assert!(app.has("file-comment-4") && !app.has("file-comment-resolve-4"));
}

#[test]
fn lines_picked_in_the_diff_are_the_ones_commented_on() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    let at = |side, line| LineRef { side, line };
    app.change_with(|state, tx| {
        let lines = LineRange {
            file: 0,
            start: at(Side::New, 6),
            end: at(Side::New, 4),
        };
        file_tab::begin(state, WORKSPACE, lines, tx);
    });
    assert_eq!(file(&app).comments.line.text, "4-6");
    app.type_into("file-comment-body", "Split this up.");
    app.click("file-comment-add");
    let sent = app.daemon.requests().into_iter().any(|request| {
        matches!(
            request,
            ArchcarRequest::AddReviewComment { line_number: Some(4), end_line: Some(6), .. }
        )
    });
    assert!(sent);
    assert!(app.has("diff-comment-4") && app.has_text(&copy::place(Some(4), Some(6))));
}

#[test]
fn a_comment_an_agent_leaves_shows_at_once() {
    let (mut app, _) = start();
    open(&mut app, RETRY);
    app.daemon.respond(|request| match request {
        ArchcarRequest::ListReviewComments { workspace, .. } => Some(ArchcarResponse::ReviewComments {
            workspace: workspace.clone(),
            comments: vec![comment(9, RETRY, Some(6), "This can overflow.", "open")],
        }),
        _ => None,
    });
    app.emit(ArchcarEvent::ReviewCommentsChanged {
        workspace: WORKSPACE.to_owned(),
    });
    assert!(app.has("diff-comment-9") && app.has_text("This can overflow."));
}

#[test]
fn a_commits_diff_takes_no_comments() {
    let (mut app, _) = start();
    app.change(|state| {
        let open = Msg::OpenIn {
            workspace: WORKSPACE.to_owned(),
            path: RETRY.to_owned(),
            scope: WorkspaceChangeScope::Commit { sha: "c7fec7f".to_owned() },
        };
        file_tab::update(state, open);
    });
    assert!(app.has("file-comment-1") && !app.has("diff-comment-1"));
}

#[test]
fn saving_right_after_reading_the_diff_keeps_the_keyboard_in_the_text() {
    let (mut app, _) = start();
    // Its window bar puts enough on screen for the rows kept to matter.
    app.change(|state| state.os.platform = Platform::Linux);
    edit(&mut app, RETRY);
    for _ in 0..3 {
        app.type_into("file-editor", "// capped\n");
        app.click("file-save");
        assert!(!file(&app).editor.dirty);
        app.press(Key::Text("x".to_owned()), Mods::default());
        assert!(file(&app).editor.dirty, "typing goes on in the text");
        app.click("file-save");
        app.click(DIFF_TAB);
        app.click(EDIT_TAB);
    }
}
