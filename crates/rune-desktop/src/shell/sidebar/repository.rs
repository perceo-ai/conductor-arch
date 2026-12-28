//! A repository in the sidebar: its heading, and its workspaces under it.
//!
//! The heading folds the group on a click. It cannot take keyboard focus
//! (the arrow keys step through rows, and would fold every group they
//! passed), so the two buttons on it are the keyboard's way in: one starts a
//! workspace, the other opens the menu a right-click opens, which can also
//! fold the group.

use std::collections::BTreeSet;

use rune::{El, SurfaceFit, el, row};

use super::arrange::Landing;
use super::drag;
use super::handoff::{self, Handoff};
use super::heading::{self, Heading, Level};
use super::model::RepositoryGroup;
use super::{menus, peeks, rows};
use crate::state::AppState;
use crate::strings::sidebar as copy;
use crate::strings::{sidebar_menus, sidebar_peeks};
use crate::theme::{radius, size, space, typography};
use crate::ui::menu::{Menu, context};
use crate::ui::{self, PeekCard, Ui, icons};

/// The key of a repository's group, as saved in `collapsed_sections`.
pub fn key(repository: &str) -> String {
    format!("repository-{repository}")
}

/// The key of the "New workspace" button on a repository's heading.
pub fn new_workspace_key(repository: &str) -> String {
    format!("{}-new-workspace", key(repository))
}

pub fn section(
    app: &AppState,
    ui: &mut Ui,
    group: &RepositoryGroup,
    collapsed: &BTreeSet<String>,
) -> El {
    let key = key(&group.name);
    let folded = collapsed.contains(&key);
    let heading = heading(app, ui, group, &key, folded);
    let rows = if folded {
        Vec::new()
    } else {
        group
            .rows
            .iter()
            .map(|workspace| rows::workspace(app, ui, workspace))
            .collect()
    };
    heading::group(ui, &group.name, Level::Repository, heading, rows).key(key)
}

fn heading(app: &AppState, ui: &mut Ui, group: &RepositoryGroup, key: &str, folded: bool) -> El {
    let header = Heading::new(&group.name, Level::Repository)
        .folds(key, folded)
        .lead(avatar(app, ui, group));
    // A workspace whose repository the daemon no longer lists is still
    // shown, but there is nothing to do to the repository itself.
    if !group.listed {
        return header.build(ui).key(format!("{key}-heading"));
    }
    let header = header.action(actions(app, ui, group, key, folded));
    let heading_key = format!("{key}-heading");
    let (name, section) = (group.name.clone(), key.to_owned());
    let landing = Landing::Repository(group.name.clone());
    let built = drag::heading(app, ui, header.build(ui), landing);
    let built = context(
        built,
        &format!("{key}-menu-button"),
        sidebar_menus::REPOSITORY_MENU,
        move |app| menus::repository(app, &name, &section, folded),
    )
    .key(heading_key.clone());
    PeekCard::new(&format!("peek-{key}"), sidebar_peeks::REPOSITORY_DETAILS)
        .anchor(&heading_key)
        .build(app, ui, built, |ui| peeks::repository(app, ui, &group.name))
}

/// What leads a repository's heading: the picture of the account that owns
/// it, or the repository's first letter on a tile until there is one.
/// Decoration only: the heading is named by the repository.
fn avatar(app: &AppState, ui: &Ui, group: &RepositoryGroup) -> El {
    let theme = &ui.theme;
    let side = ui.kit.text_size(size::AVATAR);
    match app.shell.avatars.ready(&group.name) {
        Some(picture) => el()
            .size(side, side)
            .radius(radius::XS)
            .pixels_fit(picture.pixels(), SurfaceFit::Fit)
            .a11y_hidden()
            .key("avatar-picture"),
        None => row()
            .size(side, side)
            .center()
            .radius(radius::XS)
            .fill(theme.surface.raised.into())
            .child(ui::label(
                &group.monogram,
                typography::MICRO,
                theme.text.label,
            ))
            .a11y_hidden()
            .key("avatar-monogram"),
    }
}

/// The buttons at the end of a repository's heading.
fn actions(app: &AppState, ui: &mut Ui, group: &RepositoryGroup, key: &str, folded: bool) -> El {
    let new_workspace = ui::icon_button(&icons::PLUS, copy::NEW_WORKSPACE)
        .on_press(handoff::ask(Handoff::NewWorkspace {
            repository: group.name.clone(),
        }))
        .build(&ui.kit)
        .key(format!("{key}-new-workspace"))
        .no_focus_follows();
    // The arrow keys pass over these buttons on their way through the
    // list. Passing is not pressing: only rows follow the keyboard.
    let trigger = ui::icon_button(&icons::ELLIPSIS, sidebar_menus::REPOSITORY_MENU)
        .build(&ui.kit)
        .no_focus_follows();
    let menu = Menu::new(&format!("{key}-menu"), sidebar_menus::REPOSITORY_MENU)
        .entries(menus::repository(app, &group.name, key, folded))
        .build(app, ui, trigger);
    row()
        .items_center()
        .gap(space::HAIR)
        .child(new_workspace)
        .child(menu)
}
