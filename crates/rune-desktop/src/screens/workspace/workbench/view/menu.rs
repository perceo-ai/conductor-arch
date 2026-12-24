//! The layout menu: which preset the workspace is drawn in, and everything
//! that can be done to it.

use rune::{El, icon};
use rune_kit::{Button, ButtonVariant};

use super::super::model::Preset;
use super::super::registry;
use super::super::state;
use super::super::update::{Msg, send};
use crate::domain::LayoutPresetId;
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::theme::size;
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::{Ui, icons};

/// The key of the menu. Its button is `layout-menu-button`, which is
/// `update::MENU_OPENER`.
pub const KEY: &str = "layout-menu";

/// What can be done to one preset from its own menu, whether or not it is
/// the one on show. A built-in can only be made the default.
fn preset_entries(app: &AppState, id: &LayoutPresetId) -> Vec<Entry> {
    let Some(preset) = app.screens.workspace.workbench.preset(id) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = Vec::new();
    if !preset.builtin {
        entries.push(
            Item::new("rename", copy::RENAME, send(Msg::AskRenameOf(id.clone())))
                .icon(&icons::PENCIL)
                .into(),
        );
        entries.push(
            Item::new("delete", copy::DELETE, send(Msg::AskDeleteOf(id.clone())))
                .icon(&icons::X)
                .destructive()
                .into(),
        );
    }
    if state::workspace(app).is_some() {
        entries.push(
            Item::new("set-default", copy::SET_DEFAULT, send(Msg::SetRepositoryDefaultOf(id.clone())))
                .icon(&icons::CIRCLE_CHECK)
                .disabled(state::repository_default(app) == Some(id))
                .into(),
        );
    }
    entries
}

fn preset_item(preset: &Preset, active: &Preset, default: bool) -> Entry {
    let name = if default {
        copy::default_preset(&preset.name)
    } else {
        preset.name.clone()
    };
    Item::new(
        &format!("preset-{}", preset.id.0),
        &name,
        send(Msg::Select(preset.id.clone())),
    )
    .checked(preset.id == active.id)
    .context({
        let id = preset.id.clone();
        move |app| preset_entries(app, &id)
    })
    .into()
}

fn entries(app: &AppState) -> Vec<Entry> {
    let workbench = &app.screens.workspace.workbench;
    let active = state::active(app);
    let default = state::repository_default(app);
    let mut entries: Vec<Entry> = vec![
        Item::new("edit", copy::EDIT_LAYOUT, send(Msg::Edit(!workbench.editing())))
            .icon(&icons::WRENCH)
            .checked(workbench.editing())
            .into(),
        Entry::Separator,
    ];
    let item = |preset: &Preset| preset_item(preset, active, default == Some(&preset.id));
    entries.push(Entry::Heading(copy::BUILT_IN.to_owned()));
    entries.extend(workbench.presets.iter().filter(|preset| preset.builtin).map(item));
    if workbench.presets.iter().any(|preset| !preset.builtin) {
        entries.push(Entry::Heading(copy::SAVED.to_owned()));
        entries.extend(workbench.presets.iter().filter(|preset| !preset.builtin).map(item));
    }
    entries.push(Entry::Separator);
    entries.push(Item::new("save-as", copy::SAVE_AS_NEW, send(Msg::AskSaveCopy)).icon(&icons::PLUS).into());
    if !active.builtin {
        entries.push(Item::new("rename", copy::RENAME, send(Msg::AskRename)).icon(&icons::PENCIL).into());
        entries.push(
            Item::new("delete", copy::DELETE, send(Msg::AskDelete))
                .icon(&icons::X)
                .destructive()
                .into(),
        );
    }
    if state::workspace(app).is_some() {
        entries.push(
            Item::new("set-default", copy::SET_DEFAULT, send(Msg::SetRepositoryDefault))
                .icon(&icons::CIRCLE_CHECK)
                .disabled(default == Some(&active.id))
                .into(),
        );
    }
    let hidden = active.layout.hidden();
    if !hidden.is_empty() {
        entries.push(Entry::Separator);
        entries.push(Entry::Heading(copy::HIDDEN_PANELS.to_owned()));
        entries.extend(hidden.into_iter().map(|panel| {
            Item::new(
                &format!("show-{}", panel.id()),
                &copy::show(registry::title(panel)),
                send(Msg::Reveal(panel)),
            )
            .icon(registry::glyph(panel))
            .into()
        }));
    }
    entries.push(Entry::Separator);
    entries.push(
        Item::new(
            "reset",
            &copy::reset_to(copy::PRESET_CODE),
            send(Msg::Select(LayoutPresetId(super::super::model::presets::CODE.to_owned()))),
        )
        .icon(&icons::REFRESH)
        .into(),
    );
    entries
}

/// The button that names the preset on show and opens the menu.
pub fn button(app: &AppState, ui: &mut Ui) -> El {
    let active = state::active(app);
    let name = copy::layout_button(&active.name);
    let trigger = Button::new(&active.name)
        .variant(ButtonVariant::Ghost)
        .leading(icon(&icons::LAYOUT_DASHBOARD, size::ICON).color(ui.theme.text.label.into()))
        .trailing(icon(&icons::CHEVRON_DOWN, size::ICON_SM).color(ui.theme.text.faint.into()))
        .help(&name)
        .build(&ui.kit)
        .label(name);
    Menu::new(KEY, copy::LAYOUT).entries(entries(app)).build(app, ui, trigger)
}
