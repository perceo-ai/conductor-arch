use rune::{El, PointerPress, Tx, col, row};
use rune_kit::{Button, ButtonVariant, FileNode, Tree, TreeItem, TreeStyle};

use super::super::{Fetch, file_tab, search};
use super::{Msg, TREE_KEY, update};
use crate::os::open::{self, Opener, PathKind};
use crate::state::AppState;
use crate::strings::{self, files as copy};
use crate::theme::{size, space, typography};
use crate::ui::menu::{ContextMenu, Entry, Item};
use crate::ui::{self, Ui, icons, overlay};

pub fn view(app: &AppState, ui: &Ui, workspace: &str) -> El {
    let listing = app.screens.workspace.files.listing(workspace);
    let body = match &listing.load {
        Fetch::Loading => ui::label(copy::LOADING, typography::SMALL, ui.theme.text.faint)
            .px(space::LG)
            .py(space::MD)
            .role("status")
            .key("files-loading"),
        Fetch::Failed(reason) => failed(ui, workspace, reason),
        Fetch::Ready(()) if listing.tree.is_empty() => {
            ui::empty_state(ui, &icons::FOLDER, copy::NO_FILES, copy::NO_FILES_DETAIL)
                .key("files-empty")
        }
        Fetch::Ready(()) => tree(app, ui, workspace),
    };
    let cut = (matches!(listing.load, Fetch::Ready(())) && listing.truncated).then(|| {
        ui::label(
            &copy::first_files(listing.paths.len()),
            typography::SMALL,
            ui.theme.text.label,
        )
        .wrap()
        .px(space::LG)
        .pb(space::XS)
        .role("status")
        .key("files-cut")
    });
    let heading = ui::label(copy::PANEL, typography::SMALL, ui.theme.text.label)
        .px(space::LG)
        .pt(space::MD)
        .pb(space::XS)
        .a11y_hidden();
    let panel = col()
        .h_full()
        .min_h(0.0)
        .fill(ui.theme.surface.panel.into())
        .child(heading)
        .child(search::form(app, ui, workspace));
    let panel = match search::results(app, ui, workspace) {
        Some(results) => panel.child(results),
        None => panel.children(cut).child(body),
    };
    panel
        .role("region")
        .label(copy::PANEL)
        .key("files-panel")
}

fn tree(app: &AppState, ui: &Ui, workspace: &str) -> El {
    let theme = &ui.theme;
    let mut style = TreeStyle::from_kit(&ui.kit).label(
        typography::BODY.into(),
        theme.text.body.into(),
        theme.text.heading.into(),
    );
    style.row_height = theme.density.row;
    style.indent = size::TREE_INDENT;
    style.padding = space::MD;

    let (reader, writer, opener, menu) = (
        workspace.to_owned(),
        workspace.to_owned(),
        workspace.to_owned(),
        workspace.to_owned(),
    );
    let tree = Tree::new(
        move |app: &AppState| &app.screens.workspace.files.listing(&reader).tree,
        move |app: &mut AppState| &mut app.screens.workspace.files.listing_mut(&writer).tree,
        FileNode::<()>::label,
    )
    .row(|node, row| {
        let glyph = if node.dir {
            ui::folder_icon(&node.path, row.expanded == Some(true))
        } else {
            ui::file_icon(&node.path)
        };
        TreeItem::new(node.name.clone()).icon(glyph)
    })
    .open_on_click(true)
    .on_open(move |app: &mut AppState, path: &str, tx: &mut Tx| {
        file_tab::update(
            app,
            file_tab::Msg::Open {
                workspace: opener.clone(),
                path: path.to_owned(),
            },
        );
        // Opening a file hands the keyboard to it. Electron revealed the
        // file and left focus behind in the tree.
        tx.focus(file_tab::FOCUS_KEY, true);
    })
    .on_menu(
        move |app: &mut AppState, path: &str, at: PointerPress, _: &mut Tx| {
            open_menu(app, &menu, path, at);
        },
    )
    .name(copy::PANEL)
    .style(style)
    .scroll_bar(true)
    .build(app, &ui.kit);
    // The kit remembers drawn rows by where they sit in the element tree, so
    // each workspace's tree gets a place of its own.
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .py(space::XS)
        .key(format!("files-of-{workspace}"))
        .child(tree.grow(1.0).min_h(0.0))
}

/// The "open with" menu for a row: the operating system's own way first,
/// then each editor. Nothing opens while the workspace has no folder.
fn open_menu(app: &mut AppState, workspace: &str, path: &str, at: PointerPress) {
    let Some(folder) = app
        .inventory
        .workspace_summary(workspace)
        .map(|summary| summary.path.clone())
        .filter(|folder| !folder.is_empty())
    else {
        return;
    };
    let listing = app.screens.workspace.files.listing(workspace);
    let kind = if listing.tree.is_branch(path) {
        PathKind::Folder
    } else {
        PathKind::File
    };
    let target = open::absolute_path(&folder, path);
    let entries = open::entries(app, kind)
        .into_iter()
        .map(|entry| {
            let (target, opener) = (target.clone(), entry.opener);
            Entry::Item(
                Item::new(opener_key(opener), &entry.label, move |app| {
                    open::open_path(app, target.clone(), opener);
                })
                .disabled(!entry.availability.is_available()),
            )
        })
        .collect();
    let menu = ContextMenu::new(copy::OPEN_MENU, at, entries).opener(TREE_KEY);
    overlay::update(app, overlay::Msg::OpenContextMenu(menu));
}

const fn opener_key(opener: Opener) -> &'static str {
    match opener {
        Opener::FileManager => "file-manager",
        Opener::DefaultApp => "default-app",
        Opener::Reveal => "reveal",
        Opener::Editor(editor) => editor.spec().command,
    }
}

fn failed(ui: &Ui, workspace: &str, reason: &str) -> El {
    let retry = Msg::Retry(workspace.to_owned());
    col()
        .w_full()
        .px(space::LG)
        .py(space::MD)
        .gap(space::MD)
        .child(ui::label(
            copy::NOT_LISTED,
            typography::BODY_STRONG,
            ui.theme.text.heading,
        ))
        .child(ui::label(reason, typography::SMALL, ui.theme.text.label).wrap())
        .child(
            row().child(
                Button::new(strings::connection::RETRY)
                    .variant(ButtonVariant::Outline)
                    .on_press(move |app: &mut AppState| update(app, retry.clone()))
                    .build(&ui.kit)
                    .key("files-retry"),
            ),
        )
        .role("alert")
        .key("files-failed")
}
