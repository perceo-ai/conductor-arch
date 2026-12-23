//! Stand-ins for what other work packages own. Each is one function, so the
//! swap is one place.

use rune::{El, Tx, col};
use rune_kit::{Markdown, MissingImage};

use super::super::{chats, file_tab};
use crate::domain::ChatId;
use crate::os;
use crate::state::AppState;
use crate::strings::checkpoints as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{Ui, label};

/// The chat a workspace's pane shows (WP-07): the one it was left on, or
/// its first. Before the chat list has been read, the one remembered.
pub fn current_chat(app: &AppState, workspace: &str) -> Option<ChatId> {
    let id = app.inventory.workspace(workspace)?.id;
    let listed = app.screens.workspace.chats.get(&id);
    if let Some(chat) = listed.and_then(|chats| chats::selected(app, chats, id)) { Some(chat.id) } else {
        let view = app.prefs.view(&app.daemon.identity());
        view.last_chats.get(&id).copied()
    }
}

/// Agent-written markdown, drawn as the chat draws it: headings, lists,
/// emphasis, code and links. A link to a file in the workspace opens that
/// file; a web link opens outside the app.
pub fn prose(ui: &Ui, workspace: &str, key: &str, markdown: &str) -> El {
    let workspace = workspace.to_owned();
    Markdown::new(markdown)
        .hard_breaks(true)
        .html_as_text(true)
        .selectable(true)
        .tasks_read_only()
        .missing_image(MissingImage::AltText)
        .on_link_tx(move |app: &mut AppState, href: &str, tx: &mut Tx| {
            let folder = app
                .inventory
                .workspace_summary(&workspace)
                .map(|summary| summary.path.clone());
            if let Some(link) = os::open::follow_link(app, tx, href, folder.as_deref()) {
                file_tab::update(
                    app,
                    file_tab::Msg::Open {
                        workspace: workspace.clone(),
                        path: link.path,
                    },
                );
            }
        })
        .key(key)
        .build(&ui.kit)
}

/// How many lines of a comparison are drawn. A checkpoint's diff is capped
/// at 64 KiB by the daemon; this keeps the stand-in's element count sane.
const DIFF_LINES: usize = 400;

/// A unified diff as coloured lines of code.
/// replace with WP-15 diff (`ui::diff`: folds, word-level changes, syntax
/// colours, copy with signs).
pub fn diff(ui: &Ui, key: &str, diff: &str) -> El {
    let theme = &ui.theme;
    let total = diff.lines().count();
    let lines = diff.lines().take(DIFF_LINES).enumerate().map(|(index, line)| {
        let header = line.starts_with("+++") || line.starts_with("---");
        let (color, fill, name) = match line.as_bytes().first() {
            Some(b'+') if !header => (
                theme.diff.added.foreground,
                Some(theme.diff.added.background),
                Some(copy::ADDED_LINE),
            ),
            Some(b'-') if !header => (
                theme.diff.removed.foreground,
                Some(theme.diff.removed.background),
                Some(copy::REMOVED_LINE),
            ),
            Some(b'@') => (theme.diff.hunk_foreground, Some(theme.diff.hunk_background), None),
            _ => (theme.code.foreground, None, None),
        };
        let text = label(line, typography::CODE_SMALL, color).w_full().px(space::MD);
        // Added and removed are told apart by more than colour.
        let text = match name {
            Some(name) => text.description(name),
            None => text,
        };
        match fill {
            Some(fill) => text.fill(fill.into()),
            None => text,
        }
        .key(format!("{key}-{index}"))
    });
    let body = col()
        .w_full()
        .py(space::MD)
        .radius(radius::MD)
        .fill(theme.surface.code.into())
        .border(size::BORDER, theme.code.border.into())
        .role("group")
        .label(copy::COMPARISON)
        .children(lines);
    let body = if total > DIFF_LINES {
        body.child(
            label(
                &copy::more_lines(total - DIFF_LINES),
                typography::SMALL,
                theme.text.label,
            )
            .px(space::MD)
            .pt(space::SM),
        )
    } else {
        body
    };
    body.key(key)
}
