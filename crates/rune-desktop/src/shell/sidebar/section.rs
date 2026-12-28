//! A section of the person's own: its heading, and the workspaces filed in
//! it from any repository.

use std::collections::BTreeSet;

use rune::{El, icon};

use super::arrange::{Landing, Msg, send};
use super::drag;
use super::heading::{self, Heading, Level};
use super::model::SectionGroup;
use super::rows;
use crate::settings::SectionId;
use crate::state::AppState;
use crate::strings::{sidebar_arrange as copy, sidebar_menus};
use crate::theme::size;
use crate::ui::menu::{Entry, Item, Menu, context};
use crate::ui::{self, Ui, icons};
use crate::update as shell;

/// The key of a section's group, as saved in `collapsed_sections`.
pub fn key(section: SectionId) -> String {
    format!("section-{}", section.0)
}

pub fn view(app: &AppState, ui: &mut Ui, group: &SectionGroup, collapsed: &BTreeSet<String>) -> El {
    let key = key(group.id);
    let folded = collapsed.contains(&key);
    let heading = title(app, ui, group, &key, folded);
    let rows = if folded {
        Vec::new()
    } else if group.rows.is_empty() {
        vec![rows::note(ui, copy::EMPTY_SECTION, "section-empty")]
    } else {
        group
            .rows
            .iter()
            .map(|workspace| rows::workspace(app, ui, workspace))
            .collect()
    };
    heading::group(ui, &group.name, Level::Repository, heading, rows).key(key)
}

fn title(app: &AppState, ui: &mut Ui, group: &SectionGroup, key: &str, folded: bool) -> El {
    let id = group.id;
    let trigger = ui::icon_button(&icons::ELLIPSIS, copy::SECTION_MENU)
        .build(&ui.kit)
        .no_focus_follows();
    let menu = Menu::new(&format!("{key}-menu"), copy::SECTION_MENU)
        .entries(menu(app, id, folded))
        .build(app, ui, trigger);
    let side = ui.kit.text_size(size::AVATAR);
    let lead = icon(&icons::FOLDER, side)
        .color(ui.theme.text.faint.into())
        .a11y_hidden();
    let built = Heading::new(&group.name, Level::Repository)
        .folds(key, folded)
        .lead(lead)
        .action(menu)
        .build(ui);
    let built = context(
        built,
        &format!("{key}-menu-button"),
        copy::SECTION_MENU,
        move |app| self::menu(app, id, folded),
    );
    drag::heading(app, ui, built, Landing::Section(id)).key(format!("{key}-heading"))
}

/// Everything that can be done to a section from its heading.
fn menu(app: &AppState, section: SectionId, folded: bool) -> Vec<Entry> {
    let sections = &app.prefs.view(&app.daemon.identity()).sections;
    let ends = |end: Option<&crate::settings::Section>| end.is_some_and(|end| end.id == section);
    let fold = if folded {
        sidebar_menus::EXPAND
    } else {
        sidebar_menus::COLLAPSE
    };
    vec![
        Item::new(
            "rename",
            sidebar_menus::RENAME,
            send(Msg::AskRenameSection(section)),
        )
        .icon(&icons::PENCIL)
        .into(),
        Item::new(
            "fold",
            fold,
            shell::send(shell::Msg::ToggleSection(key(section))),
        )
        .into(),
        Item::new(
            "move-up",
            copy::MOVE_UP,
            send(Msg::MoveSection { section, up: true }),
        )
        .disabled(ends(sections.first()))
        .into(),
        Item::new(
            "move-down",
            copy::MOVE_DOWN,
            send(Msg::MoveSection { section, up: false }),
        )
        .disabled(ends(sections.last()))
        .into(),
        Entry::Separator,
        // Takes nothing away but the heading, so it does not ask.
        Item::new(
            "remove",
            copy::REMOVE_SECTION,
            send(Msg::RemoveSection(section)),
        )
        .into(),
    ]
}
