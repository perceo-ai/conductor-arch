//! Preview: the file rendered. Markdown is the one kind with a preview.
//!
//! It draws the text in the editor, not a second read of the file, so an
//! unsaved edit previews as written and the file is loaded by one path.

use rune::{El, ScrollSpec, Tx, col};
use rune_kit::Markdown;

use super::state::{OpenFile, TextLoad};
use super::{Msg, editor, update};
use crate::os;
use crate::state::AppState;
use crate::strings::files as copy;
use crate::theme::{size, space};
use crate::ui::Ui;

pub fn view(ui: &Ui, workspace: &str, file: &OpenFile) -> El {
    match &file.editor.load {
        TextLoad::Unread | TextLoad::Loading => editor::loading(ui),
        TextLoad::Refused(refusal) => editor::refused(ui, workspace, refusal),
        TextLoad::Ready => {
            let workspace = workspace.to_owned();
            let document = Markdown::new(file.editor.buffer.text.clone())
                .selectable(true)
                .on_link_tx(move |app: &mut AppState, href: &str, tx: &mut Tx| {
                    follow(app, tx, &workspace, href);
                })
                .key("file-preview")
                .build(&ui.kit);
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(
                    col()
                        .w_full()
                        .max_w(size::PROSE_MAX)
                        .px(space::PAGE)
                        .py(space::XL)
                        .child(document),
                )
                .role("document")
                .label(copy::PREVIEW_LABEL)
                .key("file-preview-pane")
        }
    }
}

/// A link in the document: web and mail links open outside the app, and a
/// link to another file in the workspace opens that file here.
fn follow(app: &mut AppState, tx: &mut Tx, workspace: &str, href: &str) {
    let folder = app
        .inventory
        .workspace_summary(workspace)
        .map(|summary| summary.path.clone());
    if let Some(link) = os::open::follow_link(app, tx, href, folder.as_deref()) {
        update(
            app,
            Msg::Open {
                workspace: workspace.to_owned(),
                path: link.path,
            },
        );
    }
}
