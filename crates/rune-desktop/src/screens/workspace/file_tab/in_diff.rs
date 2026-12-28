//! Review comments in the diff itself: each open one under the last line it
//! is about, and the "+" beside a line that starts one.

use archductor_core::archcar::protocol::WorkspaceChangeScope;
use rune::{El, Tx, row};
use rune_kit::diff::{Annotation, LineRange, LineRef, Side};

use super::comments::{BODY_KEY, resolve_button};
use super::state::OpenFile;
use super::update::open_file;
use crate::domain::workspace_file::CommentState;
use crate::state::AppState;
use crate::strings::files as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui};

/// Whether comments point at the lines this diff shows. A commit's lines
/// are where they were then; a comment's are where they are now.
pub fn commentable(file: &OpenFile) -> bool {
    !matches!(file.scope, WorkspaceChangeScope::Commit { .. })
}

/// Put the open file's comments into the diff on show, if it is that file's.
pub fn place(app: &mut AppState, workspace: &str) {
    let screen = &mut app.screens.workspace;
    let Some(file) = &screen.file_tab.tab(workspace).open else {
        return;
    };
    let comments = file.comments.load.ready().filter(|_| commentable(file));
    let marks: Vec<Annotation> = comments
        .into_iter()
        .flatten()
        .filter(|comment| comment.state == CommentState::Open)
        .filter_map(|comment| {
            let line = comment.end.or(comment.line)?;
            let side = Side::New;
            Some(Annotation::new(0, LineRef { side, line }, comment.id.to_string()))
        })
        .collect();
    let viewer = screen.diff_viewer.viewer_mut(workspace);
    if viewer.open_file().is_some_and(|(path, _)| path == file.path) {
        viewer.pane.annotate(marks);
    }
}

/// The comment with this id, as it stands under its line.
pub fn draw(app: &AppState, ui: &Ui, workspace: &str, id: &str) -> El {
    let file = app.screens.workspace.file_tab.tab(workspace).open.as_ref();
    let comment = file
        .and_then(|file| file.comments.load.ready())
        .and_then(|list| list.iter().find(|comment| comment.id.to_string() == id));
    let Some(comment) = comment else {
        return row();
    };
    let theme = &ui.theme;
    row()
        .w_full()
        .px(space::LG)
        .py(space::SM)
        .gap(space::MD)
        .items_center()
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.border.hairline.into())
        .child(ui::label(
            &copy::place(comment.line, comment.end),
            typography::SMALL,
            theme.text.label,
        ))
        .child(
            ui::label(&comment.body, typography::SMALL, theme.text.body)
                .wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(resolve_button(ui, workspace, comment.id, "diff"))
        .role("group")
        .label(copy::COMMENT)
        .key(format!("diff-comment-{id}"))
}

/// Begin a comment on the lines picked in the diff: the form takes them,
/// and the keyboard goes to its words.
pub fn begin(app: &mut AppState, workspace: &str, lines: LineRange, tx: &mut Tx) {
    let Some(file) = open_file(app, workspace) else {
        return;
    };
    let new: Vec<u32> = [lines.start, lines.end]
        .into_iter()
        .filter(|at| at.side == Side::New)
        .map(|at| at.line)
        .collect();
    // Removed lines are not in the file any more; the "+" is not on them.
    let (Some(first), Some(last)) = (new.iter().min(), new.iter().max()) else {
        return;
    };
    file.comments.line.replace_text(copy::entry(*first, *last));
    tx.focus(BODY_KEY, true);
}
