//! What the Electron file tab did that no other test here drives
//! (`docs/rune/parity/04-panels.md`, section 2): what a file asks the daemon
//! for and when, the editor's Tab key, the footer's words, drafts across
//! workspaces and machines, the comment form's edges, and preview links.
//!
//! Files are opened by message, not through the Files tree, so these tests
//! do not depend on which panel the layout shows first.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{Key, Mods};

use super::{EDIT_TAB, PREVIEW_TAB, file, file_changed, save_key, writes};
use crate::daemon::DaemonId;
use crate::domain::workspace_file::FileRefusal;
use crate::screens::workspace::file_tab::{self, Mode, Msg, SaveState, TextLoad};
use crate::screens::workspace::file_tests::{
    OTHER_WORKSPACE, README, RETRY, WORKSPACE, asked, start,
};
use crate::state::Route;
use crate::strings::files as copy;
use crate::testing::Harness;
use crate::update::Msg as ShellMsg;

const LIB: &str = "src/lib.rs";
const LIB_TEXT: &str = "pub mod retry;\n";

fn show(app: &mut Harness, path: &str) {
    let path = path.to_owned();
    app.change(move |state| {
        file_tab::update(
            state,
            Msg::Open {
                workspace: WORKSPACE.to_owned(),
                path,
            },
        );
    });
    assert!(app.has("file-tab"), "have {:?}", app.keys());
}

fn edit(app: &mut Harness, path: &str) {
    show(app, path);
    app.click(EDIT_TAB);
    assert!(app.has("file-editor"), "have {:?}", app.keys());
}

/// Put the keyboard in the editor with the caret (or a selection) where the
/// test wants it.
fn select(app: &mut Harness, anchor: usize, focus: usize) {
    app.click("file-editor");
    app.change(move |state| {
        let tab = state.screens.workspace.file_tab.tab_mut(WORKSPACE);
        if let Some(file) = &mut tab.open {
            file.editor.buffer.set_selection(anchor, focus);
        }
    });
}

fn text(app: &Harness) -> &str {
    &file(app).editor.buffer.text
}

fn reads(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::ReadWorkspaceFile { .. })
    })
}

fn diffs(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::GetWorkspaceDiff { .. })
    })
}

fn comments_sent(app: &Harness) -> usize {
    asked(app, |request| {
        matches!(request, ArchcarRequest::AddReviewComment { .. })
    })
}

/// Whether the footer's status line reads `words`.
fn says(app: &Harness, words: &str) -> bool {
    app.has("file-status") && app.has_text(words)
}

fn refuse(app: &Harness, wanted: fn(&ArchcarRequest) -> bool, message: &'static str) {
    app.daemon.respond(move |request| {
        wanted(request).then(|| ArchcarResponse::Error {
            message: message.to_owned(),
        })
    });
}

#[test]
fn opening_another_file_takes_the_first_ones_place() {
    let (mut app, _) = start();
    show(&mut app, RETRY);
    show(&mut app, README);
    assert_eq!(file(&app).path, README);
    assert!(app.has("file-path"));
    assert!(app.has_text(README), "the header names the file");
}

#[test]
fn every_file_opens_on_its_diff_whatever_view_the_last_one_was_in() {
    let (mut app, _) = start();
    edit(&mut app, RETRY);
    show(&mut app, README);
    assert_eq!(file(&app).mode, Mode::Diff);
    show(&mut app, RETRY);
    assert_eq!(file(&app).mode, Mode::Diff, "and so does one opened before");
}

#[test]
fn the_text_is_not_read_until_edit_or_preview_is_chosen() {
    let (mut app, _) = start();
    show(&mut app, README);
    assert_eq!(reads(&app), 0, "Diff needs only the diff");
    assert_eq!(file(&app).editor.load, TextLoad::Unread);

    app.click(PREVIEW_TAB);
    assert_eq!(reads(&app), 1);
    app.click(EDIT_TAB);
    assert_eq!(reads(&app), 1, "one read serves both views");
    assert_eq!(file(&app).editor.load, TextLoad::Ready);
}

#[test]
fn a_view_the_file_does_not_have_cannot_be_chosen() {
    let (mut app, _) = start();
    show(&mut app, RETRY);
    assert!(!app.has(PREVIEW_TAB), "Rust has no preview tab");
    app.change(|state| {
        file_tab::update(
            state,
            Msg::SetMode {
                workspace: WORKSPACE.to_owned(),
                mode: Mode::Preview,
            },
        );
    });
    assert_eq!(file(&app).mode, Mode::Diff);
    assert_eq!(reads(&app), 0);
}

#[test]
fn git_activity_rereads_the_diff_and_a_failed_reread_keeps_it() {
    let (mut app, _) = start();
    show(&mut app, RETRY);
    let before = diffs(&app);
    file_changed(&mut app);
    assert_eq!(diffs(&app), before + 1);
    assert!(app.has("diff"));

    refuse(
        &app,
        |request| matches!(request, ArchcarRequest::GetWorkspaceDiff { .. }),
        "git is busy",
    );
    file_changed(&mut app);
    assert_eq!(diffs(&app), before + 2);
    assert!(app.has("diff"), "the diff already here stays");
    assert!(!app.has("diff-viewer-failed"));
}

#[test]
fn a_diff_that_cannot_be_read_says_so() {
    let (mut app, _) = start();
    refuse(
        &app,
        |request| matches!(request, ArchcarRequest::GetWorkspaceDiff { .. }),
        "git is busy",
    );
    show(&mut app, RETRY);
    let tree = app.tree();
    let failed = tree.find("diff-viewer-failed").expect("the failure is on screen");
    assert_eq!(failed.role, "alert");
    assert!(app.has_text(crate::strings::diff_viewer::FAILED));
    assert!(app.has("file-comments"), "comments are still offered");
}

#[test]
fn a_file_that_is_gone_says_so_and_can_be_read_again() {
    let (mut app, disk) = start();
    show(&mut app, "docs/guide.md");
    app.click(EDIT_TAB);
    assert!(app.has("file-refused"), "have {:?}", app.keys());
    assert!(app.has_text(copy::refusal_title(&FileRefusal::NotAFile)));
    assert_eq!(
        file(&app).editor.load,
        TextLoad::Refused(FileRefusal::NotAFile)
    );

    disk.write("docs/guide.md", "# Guide\n");
    app.click("file-retry");
    assert!(app.has("file-editor"), "have {:?}", app.keys());
    assert_eq!(text(&app), "# Guide\n");
}

#[test]
fn tab_indents_by_two_spaces_and_shift_tab_takes_them_back() {
    let (mut app, _) = start();
    edit(&mut app, LIB);
    select(&mut app, 0, 0);
    app.press(Key::Tab, Mods::default());
    assert_eq!(text(&app), "  pub mod retry;\n");
    assert!(file(&app).editor.dirty);

    // The keyboard is still in the editor: Tab did not move on.
    app.press(Key::Tab, Mods::SHIFT);
    assert_eq!(text(&app), LIB_TEXT);
    assert!(!file(&app).editor.dirty, "the text is what is on disk again");
    assert!(!app.has("file-dirty"));
}

#[test]
fn tab_with_a_selection_indents_every_line_it_touches() {
    let (mut app, disk) = start();
    disk.write(LIB, "one\ntwo\nthree\n");
    edit(&mut app, LIB);
    // From inside "one" to inside "two".
    select(&mut app, 1, 5);
    app.press(Key::Tab, Mods::default());
    assert_eq!(text(&app), "  one\n  two\nthree\n");

    app.press(Key::Tab, Mods::SHIFT);
    assert_eq!(text(&app), "one\ntwo\nthree\n");
}

#[test]
fn shift_tab_removes_a_leading_tab_character() {
    let (mut app, disk) = start();
    disk.write(LIB, "\tone\n      two\n");
    edit(&mut app, LIB);
    select(&mut app, 2, 2);
    app.press(Key::Tab, Mods::SHIFT);
    assert_eq!(text(&app), "one\n      two\n");

    // Spaces go two at a time, never the whole run.
    let second = "one\n   ".len();
    select(&mut app, second, second);
    app.press(Key::Tab, Mods::SHIFT);
    assert_eq!(text(&app), "one\n    two\n");
}

#[test]
fn an_edit_typed_back_out_is_no_longer_unsaved() {
    let (mut app, _) = start();
    edit(&mut app, LIB);
    select(&mut app, 0, 0);
    app.press(Key::Text("x".to_owned()), Mods::default());
    assert!(file(&app).editor.dirty);
    assert!(app.has("file-dirty"));

    app.press(Key::Backspace, Mods::default());
    assert_eq!(text(&app), LIB_TEXT);
    assert!(!file(&app).editor.dirty);
    assert!(!app.has("file-dirty"));
    save_key(&mut app);
    assert_eq!(writes(&app), 0, "nothing to save");
}

#[test]
fn the_save_button_is_off_until_there_is_something_to_save() {
    let (mut app, _) = start();
    edit(&mut app, LIB);
    let save = |app: &Harness| {
        let tree = app.tree();
        tree.find("file-save").expect("the save button").has_state("disabled")
    };
    assert!(save(&app), "a clean file has nothing to save");
    app.click("file-save");
    assert_eq!(writes(&app), 0);

    app.type_into("file-editor", "// more\n");
    assert!(!save(&app));
    app.click("file-save");
    assert_eq!(writes(&app), 1);
    assert!(save(&app), "saved: off again");
}

#[test]
fn the_footer_says_how_the_file_stands() {
    let (mut app, _) = start();
    edit(&mut app, LIB);
    assert!(says(&app, copy::EDITOR_KEYS), "have {:?}", app.texts());

    app.type_into("file-editor", "// one\n");
    assert!(says(&app, copy::UNSAVED), "have {:?}", app.texts());
    assert!(!says(&app, copy::EDITOR_KEYS));

    app.click("file-save");
    assert!(says(&app, copy::SAVED), "have {:?}", app.texts());
    assert!(!says(&app, copy::UNSAVED));
    assert_eq!(file(&app).editor.save, SaveState::Saved);

    // The next edit takes "Saved" away.
    app.type_into("file-editor", "// two\n");
    assert!(says(&app, copy::UNSAVED), "have {:?}", app.texts());
    assert!(!says(&app, copy::SAVED));
    assert_eq!(file(&app).editor.save, SaveState::Idle);
}

#[test]
fn a_save_that_fails_says_why_and_keeps_the_edit() {
    let (mut app, disk) = start();
    edit(&mut app, LIB);
    app.type_into("file-editor", "// mine\n");
    refuse(
        &app,
        |request| matches!(request, ArchcarRequest::WriteWorkspaceFile { .. }),
        "disk is full",
    );
    app.click("file-save");
    assert!(
        says(&app, &copy::save_failed("disk is full")),
        "have {:?}",
        app.texts()
    );
    assert_eq!(
        file(&app).editor.save,
        SaveState::Failed("disk is full".to_owned())
    );
    assert!(file(&app).editor.dirty, "the edit is still unsaved");
    assert!(app.has("file-dirty"));
    assert!(text(&app).contains("// mine"));
    assert_eq!(disk.read(LIB).as_deref(), Some(LIB_TEXT));
}

#[test]
fn a_file_with_no_known_language_is_called_plain_text() {
    let (mut app, disk) = start();
    disk.write(".gitignore", "target\n");
    edit(&mut app, ".gitignore");
    assert!(app.has("file-language"));
    assert!(app.has_text(copy::PLAIN_TEXT), "have {:?}", app.texts());
}

#[test]
fn a_draft_is_dropped_once_it_is_saved() {
    let (mut app, _) = start();
    edit(&mut app, LIB);
    app.type_into("file-editor", "// kept\n");
    app.click("file-save");
    show(&mut app, README);
    let tab = app.state().screens.workspace.file_tab.tab(WORKSPACE);
    assert!(!tab.has_draft(LIB), "a saved file leaves no draft behind");

    edit(&mut app, LIB);
    assert!(!file(&app).editor.dirty);
    assert!(text(&app).contains("// kept"), "it shows what was saved");
}

#[test]
fn a_draft_outlives_a_visit_to_another_workspace() {
    let (mut app, disk) = start();
    edit(&mut app, LIB);
    app.type_into("file-editor", "// draft\n");
    app.dispatch(ShellMsg::Navigate(Route::Workspace {
        name: OTHER_WORKSPACE.to_owned(),
    }));
    let other = app.state().screens.workspace.file_tab.tab(OTHER_WORKSPACE);
    assert!(other.open.is_none(), "the other workspace has its own tab");

    app.dispatch(ShellMsg::Navigate(Route::Workspace {
        name: WORKSPACE.to_owned(),
    }));
    assert!(text(&app).contains("// draft"));
    assert!(file(&app).editor.dirty);
    assert_eq!(disk.read(LIB).as_deref(), Some(LIB_TEXT), "and it is still unsaved");
}

#[test]
fn a_draft_outlives_a_visit_to_another_machine() {
    let (mut app, _) = start();
    edit(&mut app, LIB);
    app.type_into("file-editor", "// draft\n");

    let devbox = DaemonId::Saved("devbox".into());
    app.daemon.set_identity(devbox.clone());
    app.dispatch(ShellMsg::SwitchMachine(devbox));
    let away = app.state().screens.workspace.file_tab.tab(WORKSPACE);
    assert!(
        away.open.is_none(),
        "the same workspace name on another machine is another workspace"
    );

    app.daemon.set_identity(DaemonId::Local);
    app.dispatch(ShellMsg::SwitchMachine(DaemonId::Local));
    app.dispatch(ShellMsg::Navigate(Route::Workspace {
        name: WORKSPACE.to_owned(),
    }));
    app.change(|state| {
        file_tab::update(
            state,
            Msg::Open {
                workspace: WORKSPACE.to_owned(),
                path: LIB.to_owned(),
            },
        );
        file_tab::update(
            state,
            Msg::SetMode {
                workspace: WORKSPACE.to_owned(),
                mode: Mode::Edit,
            },
        );
    });
    assert!(
        text(&app).contains("// draft"),
        "the edit made on this machine is still here: {:?}",
        text(&app)
    );
}

#[test]
fn a_comment_with_no_line_is_about_the_whole_file() {
    let (mut app, _) = start();
    show(&mut app, RETRY);
    app.type_into("file-comment-body", "  Explain the cap.  ");
    app.click("file-comment-add");
    let sent = app.daemon.requests().into_iter().any(|request| {
        matches!(
            request,
            ArchcarRequest::AddReviewComment { line_number: None, ref file_path, ref body, ref workspace }
                if file_path == RETRY && body == "Explain the cap." && workspace == WORKSPACE
        )
    });
    assert!(sent, "the words are trimmed and no line is sent");
    assert!(app.has("file-comment-4"));
}

#[test]
fn enter_in_the_comment_box_adds_the_comment() {
    let (mut app, _) = start();
    show(&mut app, RETRY);
    app.type_into("file-comment-line", "3");
    app.type_into("file-comment-body", "Say what unit this is.");
    app.press(Key::Enter, Mods::default());
    assert_eq!(comments_sent(&app), 1);
    assert!(app.has("file-comment-4"));
    assert!(app.has_text(&copy::line(3)));
    assert!(file(&app).comments.line.text.is_empty(), "both fields are cleared");
    assert!(file(&app).comments.body.text.is_empty(), "nothing is there");
}

#[test]
fn a_comment_with_no_words_is_not_sent() {
    let (mut app, _) = start();
    show(&mut app, RETRY);
    let add = |app: &Harness| {
        let tree = app.tree();
        tree.find("file-comment-add").expect("the add button").has_state("disabled")
    };
    assert!(add(&app), "an empty form has nothing to add");
    app.type_into("file-comment-body", "   ");
    assert!(add(&app), "spaces are not words");
    app.press(Key::Enter, Mods::default());
    app.click("file-comment-add");
    assert_eq!(comments_sent(&app), 0);
    assert!(!app.has("file-comment-4"));
}

#[test]
fn a_comment_that_cannot_be_added_says_so_and_keeps_the_words() {
    let (mut app, _) = start();
    show(&mut app, RETRY);
    refuse(
        &app,
        |request| matches!(request, ArchcarRequest::AddReviewComment { .. }),
        "the workspace is archived",
    );
    app.type_into("file-comment-line", "4");
    app.type_into("file-comment-body", "Worth a note.");
    app.click("file-comment-add");
    assert_eq!(comments_sent(&app), 1);
    assert!(!app.has("file-comment-4"));
    let toasts = app.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(copy::COMMENT_NOT_ADDED), "{toasts}");
    assert_eq!(file(&app).comments.body.text, "Worth a note.");
    assert_eq!(file(&app).comments.line.text, "4");
    assert!(!file(&app).comments.adding, "the form can be sent again");
}

#[test]
fn each_comment_says_whether_it_is_open_or_resolved() {
    let (mut app, _) = start();
    show(&mut app, RETRY);
    let tree = app.tree();
    for key in ["file-comment-1", "file-comment-2"] {
        let row = tree.find(key).unwrap_or_else(|| panic!("{key} is listed"));
        assert_eq!(row.role, "list-item");
    }
    // One of the file's two comments is resolved and one is open.
    let shown = app.texts();
    assert!(shown.iter().any(|text| text == copy::COMMENT_RESOLVED), "{shown:?}");
    assert!(shown.iter().any(|text| text == copy::COMMENT_OPEN), "{shown:?}");
}

#[test]
fn a_file_with_no_comments_says_so() {
    let (mut app, _) = start();
    show(&mut app, LIB);
    let tree = app.tree();
    let none = tree.find("file-comments-none").expect("the empty line");
    assert_eq!(none.role, "status");
    assert!(app.has_text(copy::NO_COMMENTS));
    assert!(!app.has("file-comments-list"));
}

#[test]
fn comments_that_cannot_be_read_say_so() {
    let (mut app, _) = start();
    refuse(
        &app,
        |request| matches!(request, ArchcarRequest::ListReviewComments { .. }),
        "the database is locked",
    );
    show(&mut app, RETRY);
    let tree = app.tree();
    let failed = tree.find("file-comments-failed").expect("the failure is on screen");
    assert_eq!(failed.role, "alert");
    assert!(app.has_text(copy::COMMENTS_NOT_LOADED));
    assert!(app.has("file-comment-body"), "a comment can still be written");
}

#[test]
fn a_preview_link_to_a_file_opens_it_and_a_web_link_leaves_the_app() {
    let (mut app, _) = start();
    show(&mut app, README);
    app.click(PREVIEW_TAB);
    assert!(app.has("file-preview"), "have {:?}", app.keys());

    // The kit keys each link by where it points.
    app.click("https://example.com/docs");
    assert_eq!(
        app.runtime().take_url_requests(),
        ["https://example.com/docs"]
    );
    assert_eq!(file(&app).path, README, "a web link opens nothing here");

    app.click(RETRY);
    assert_eq!(file(&app).path, RETRY);
    assert_eq!(file(&app).mode, Mode::Diff);
    assert_eq!(app.runtime().take_url_requests(), [] as [String; 0]);
}
