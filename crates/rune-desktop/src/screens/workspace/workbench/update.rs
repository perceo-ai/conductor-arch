//! Every change to the workbench, in one `match`.

use super::model::drop::{self, LeafRect};
use super::model::{Layout, Leaf, Move, PanelId, Preset, presets};
use super::state::{self, Drag, Edit, Target};
use super::{registry, seams, sync};
use crate::domain::LayoutPresetId;
use crate::state::AppState;
use crate::strings::workbench as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;

/// The layout button: what the dialogs give focus back to.
pub const MENU_OPENER: &str = "layout-menu-button";

/// Something that happened in the workbench.
#[derive(Debug, Clone)]
pub enum Msg {
    /// The workspace came on show: read the saved presets and its
    /// repository's default if they are not known yet.
    Enter,
    /// Read the saved presets again: something may have changed them.
    Reload,
    Select(LayoutPresetId),
    AskSaveCopy,
    SaveCopy(String),
    AskRename,
    Rename(String),
    AskDelete,
    Delete,
    SetRepositoryDefault,
    /// The same three for a preset that need not be the one on show: what
    /// a preset's own menu and the dialogs it opens send.
    AskRenameOf(LayoutPresetId),
    RenameOf { id: LayoutPresetId, name: String },
    AskDeleteOf(LayoutPresetId),
    DeleteOf(LayoutPresetId),
    SetRepositoryDefaultOf(LayoutPresetId),
    /// Start or finish editing the layout.
    Edit(bool),
    /// Put the layout back as it was when editing began.
    Revert,
    /// Show this panel's tab.
    Activate(PanelId),
    /// Bring a panel on screen wherever it is: unhide it, select its tab,
    /// expand its group. What shortcuts and "Show" in the layout menu do.
    Reveal(PanelId),
    /// Put a hidden panel back without changing what is showing.
    Add(PanelId),
    Hide(PanelId),
    Collapse { leaf: String, collapsed: bool },
    /// Collapse or expand the last group without chat.
    ToggleSide,
    Ratio { split: String, ratio: f32 },
    Move { panel: PanelId, step: Move },
    /// Show the next or previous panel, across every group.
    Cycle { forward: bool },
    DragStart(PanelId),
    /// The dragged panel is over this point; `leaves` is where each group
    /// is on screen.
    DragOver { x: f32, y: f32, leaves: Vec<LeafRect> },
    DragAway,
    Drop { panel: PanelId, x: f32, y: f32, leaves: Vec<LeafRect> },
    DragEnd,
}

/// A handler that sends `msg`.
pub fn send(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    move |app| update(app, msg.clone())
}

/// Whether a change belongs to the preset or only to how it looks here.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Weight {
    /// Which tab shows, what is collapsed. Kept in memory; stored only
    /// along with the next structural change.
    View,
    /// Changes the preset: saved to the daemon, and a built-in is copied
    /// first.
    Structure,
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Enter => sync::enter(app),
        Msg::Reload => sync::reload(app),
        Msg::Select(id) => select(app, &id),
        Msg::AskSaveCopy => ask_save_copy(app),
        Msg::SaveCopy(name) => save_copy(app, &name),
        Msg::AskRename => update(app, Msg::AskRenameOf(shown(app))),
        Msg::Rename(name) => update(app, Msg::RenameOf { id: shown(app), name }),
        Msg::AskDelete => update(app, Msg::AskDeleteOf(shown(app))),
        Msg::Delete => update(app, Msg::DeleteOf(shown(app))),
        Msg::SetRepositoryDefault => update(app, Msg::SetRepositoryDefaultOf(shown(app))),
        Msg::AskRenameOf(id) => ask_rename(app, &id),
        Msg::RenameOf { id, name } => rename(app, &id, &name),
        Msg::AskDeleteOf(id) => ask_delete(app, &id),
        Msg::DeleteOf(id) => delete(app, &id),
        Msg::SetRepositoryDefaultOf(id) => sync::set_repository_default(app, &id),
        Msg::Edit(on) => edit(app, on),
        Msg::Revert => revert(app),
        Msg::Activate(panel) => {
            change(app, Weight::View, |layout| layout.activate_panel(panel));
            app.screens.workspace.workbench.current = Some(panel);
        }
        Msg::Reveal(panel) => reveal(app, panel),
        Msg::Add(panel) => {
            if change(app, Weight::Structure, |layout| layout.add_panel(panel, None)) {
                say(app, copy::shown(registry::title(panel)));
            }
        }
        Msg::Hide(panel) => {
            if change(app, Weight::Structure, |layout| layout.remove_panel(panel)) {
                say(app, copy::hidden(registry::title(panel)));
            }
        }
        Msg::Collapse { leaf, collapsed } => {
            change(app, collapse_weight(), |layout| layout.set_collapsed(&leaf, collapsed));
        }
        Msg::ToggleSide => toggle_side(app),
        Msg::Ratio { split, ratio } => {
            change(app, Weight::Structure, |layout| layout.set_ratio(&split, f64::from(ratio)));
        }
        Msg::Move { panel, step } => move_panel(app, panel, step),
        Msg::Cycle { forward } => cycle(app, forward),
        Msg::DragStart(panel) => {
            if app.screens.workspace.workbench.editing() {
                app.screens.workspace.workbench.drag = Some(Drag { panel, target: None });
            }
        }
        Msg::DragOver { x, y, leaves } => drag_over(app, x, y, &leaves),
        Msg::DragAway => {
            if let Some(drag) = &mut app.screens.workspace.workbench.drag {
                drag.target = None;
            }
        }
        Msg::Drop { panel, x, y, leaves } => drop_panel(app, panel, x, y, &leaves),
        Msg::DragEnd => app.screens.workspace.workbench.drag = None,
    }
}

const fn collapse_weight() -> Weight {
    if seams::COLLAPSE_EDITS_PRESET {
        Weight::Structure
    } else {
        Weight::View
    }
}

/// The preset on show: what the layout menu's own items act on.
fn shown(app: &AppState) -> LayoutPresetId {
    state::active(app).id.clone()
}

/// A saved preset, by id. `None` for a built-in or one that is gone.
fn saved_preset(app: &AppState, id: &LayoutPresetId) -> Option<Preset> {
    app.screens
        .workspace
        .workbench
        .preset(id)
        .filter(|preset| !preset.builtin)
        .cloned()
}

/// Record what a command did, for the status line and screen readers.
fn say(app: &mut AppState, what: String) {
    app.screens.workspace.workbench.status = Some(what);
}

/// Apply `edit` to the layout on show. Returns whether it changed anything.
fn change(app: &mut AppState, weight: Weight, edit: impl FnOnce(&mut Layout) -> bool) -> bool {
    let active = state::active(app);
    let mut preset = active.clone();
    if !edit(&mut preset.layout) {
        return false;
    }
    match weight {
        Weight::View => keep(app, preset),
        Weight::Structure => {
            let preset = if preset.builtin {
                fork(app, preset)
            } else {
                keep(app, preset.clone());
                preset
            };
            sync::save(app, preset);
        }
    }
    true
}

/// Store `preset` over the one with its id.
fn keep(app: &mut AppState, preset: Preset) {
    let workbench = &mut app.screens.workspace.workbench;
    match workbench.preset_mut(&preset.id) {
        Some(slot) => *slot = preset,
        None => workbench.presets.push(preset),
    }
    presets::order(&mut workbench.presets);
}

/// A built-in cannot be saved over, so a change to one becomes a preset of
/// the person's own, and says so. `changed` is the built-in with the change
/// already made.
fn fork(app: &mut AppState, changed: Preset) -> Preset {
    let workbench = &app.screens.workspace.workbench;
    let taken: Vec<&str> = workbench.presets.iter().map(|preset| preset.name.as_str()).collect();
    let fork = Preset {
        id: seams::new_preset_id(),
        name: presets::free_name(&copy::edited(&changed.name), &taken),
        builtin: false,
        layout: changed.layout,
    };
    keep(app, fork.clone());
    remember(app, &fork.id);
    overlay::toast(app, Toast::info(&copy::forked(&changed.name, &fork.name)));
    fork
}

/// Note that the workspace on show is now drawn in `id`, on this device.
fn remember(app: &mut AppState, id: &LayoutPresetId) {
    let Some(workspace) = state::workspace(app).map(|facts| facts.id) else {
        return;
    };
    let daemon = app.daemon.identity();
    app.prefs
        .view_mut(&daemon)
        .layout_presets
        .insert(workspace, id.clone());
    crate::update::save_prefs(app);
}

fn select(app: &mut AppState, id: &LayoutPresetId) {
    let Some(preset) = app.screens.workspace.workbench.preset(id).cloned() else {
        return;
    };
    remember(app, id);
    let workbench = &mut app.screens.workspace.workbench;
    workbench.drag = None;
    // Reverting goes back to this preset as chosen, not to the last one.
    if let Some(edit) = &mut workbench.edit {
        edit.snapshot = preset.layout;
    }
    let done = if id.0 == presets::CODE {
        copy::reset_done(copy::PRESET_CODE)
    } else {
        copy::selected(&preset.name)
    };
    say(app, done);
}

fn ask_save_copy(app: &mut AppState) {
    let name = copy::copy_of(&state::active(app).name);
    let prompt = Prompt::input(
        copy::SAVE_TITLE,
        copy::LAYOUT_NAME,
        &name,
        copy::SAVE_LAYOUT,
        |app, name| update(app, Msg::SaveCopy(name)),
    );
    overlay::ask(app, prompt.opener(MENU_OPENER));
}

fn save_copy(app: &mut AppState, name: &str) {
    let copy = Preset {
        id: seams::new_preset_id(),
        name: name.trim().to_owned(),
        builtin: false,
        layout: state::active(app).layout.clone(),
    };
    keep(app, copy.clone());
    remember(app, &copy.id);
    say(app, copy::saved(&copy.name));
    sync::save(app, copy);
}

fn ask_rename(app: &mut AppState, id: &LayoutPresetId) {
    let Some(preset) = saved_preset(app, id) else {
        return;
    };
    let id = preset.id;
    let prompt = Prompt::input(
        &copy::rename_title(&preset.name),
        copy::LAYOUT_NAME,
        &preset.name,
        copy::RENAME_CONFIRM,
        move |app, name| update(app, Msg::RenameOf { id: id.clone(), name }),
    );
    overlay::ask(app, prompt.opener(MENU_OPENER));
}

fn rename(app: &mut AppState, id: &LayoutPresetId, name: &str) {
    let Some(mut preset) = saved_preset(app, id) else {
        return;
    };
    let name = name.trim();
    if name.is_empty() || preset.name == name {
        return;
    }
    name.clone_into(&mut preset.name);
    keep(app, preset.clone());
    say(app, copy::renamed(name));
    sync::save(app, preset);
}

fn ask_delete(app: &mut AppState, id: &LayoutPresetId) {
    let Some(preset) = saved_preset(app, id) else {
        return;
    };
    let id = preset.id;
    let prompt = Prompt::confirm(
        &copy::delete_title(&preset.name),
        &copy::delete_message(&preset.name),
        copy::DELETE_LAYOUT,
        move |app| update(app, Msg::DeleteOf(id.clone())),
    );
    overlay::ask(app, prompt.destructive().opener(MENU_OPENER));
}

/// Delete a saved preset. A workspace drawn in it falls back to its
/// repository's default, or Code.
fn delete(app: &mut AppState, id: &LayoutPresetId) {
    let Some(preset) = saved_preset(app, id) else {
        return;
    };
    let was_shown = state::active(app).id == preset.id;
    let workbench = &mut app.screens.workspace.workbench;
    workbench.presets.retain(|have| have.id != preset.id);
    workbench.saving.queued.retain(|queued| queued.id != preset.id);
    workbench.defaults.values_mut().for_each(|default| {
        if default.as_ref() == Some(&preset.id) {
            *default = None;
        }
    });
    workbench.drag = None;
    say(app, copy::deleted(&preset.name));
    // Only when the layout on show went with it is there a new one for
    // Revert to go back to.
    if was_shown {
        let layout = state::active(app).layout.clone();
        if let Some(edit) = &mut app.screens.workspace.workbench.edit {
            edit.snapshot = layout;
        }
    }
    sync::delete(app, preset);
}

fn edit(app: &mut AppState, on: bool) {
    let snapshot = state::active(app).layout.clone();
    let workbench = &mut app.screens.workspace.workbench;
    if workbench.editing() == on {
        return;
    }
    workbench.drag = None;
    workbench.edit = on.then_some(Edit { snapshot });
    say(app, if on { copy::EDITING_ON } else { copy::EDITING_OFF }.to_owned());
}

fn revert(app: &mut AppState) {
    let Some(edit) = app.screens.workspace.workbench.edit.clone() else {
        return;
    };
    let reverted = change(app, Weight::Structure, |layout| {
        let differs = *layout != edit.snapshot;
        *layout = edit.snapshot;
        differs
    });
    if reverted {
        say(app, copy::REVERTED.to_owned());
    }
}

fn reveal(app: &mut AppState, panel: PanelId) {
    let hidden = !state::active(app).layout.visible().contains(&panel);
    let weight = if hidden { Weight::Structure } else { Weight::View };
    if change(app, weight, |layout| layout.activate_panel(panel)) && hidden {
        say(app, copy::shown(registry::title(panel)));
    }
    app.screens.workspace.workbench.current = Some(panel);
}

fn toggle_side(app: &mut AppState) {
    let Some((leaf, collapsed)) = state::active(app)
        .layout
        .side_leaf()
        .map(|leaf| (leaf.id.clone(), leaf.collapsed))
    else {
        return;
    };
    update(app, Msg::Collapse { leaf, collapsed: !collapsed });
}

fn move_panel(app: &mut AppState, panel: PanelId, step: Move) {
    let Some(drop) = state::active(app).layout.keyboard_drop(panel, step) else {
        return;
    };
    if change(app, Weight::Structure, |layout| layout.apply_drop(&drop, panel)) {
        say(app, copy::moved(registry::title(panel)));
    }
}

/// Show the panel after (or before) the one last brought on show, going
/// round every group in order. With none yet, or once that one is hidden,
/// it starts from the panel showing in the first open group.
fn cycle(app: &mut AppState, forward: bool) {
    let layout = &state::active(app).layout;
    let panels = layout.visible();
    let remembered = app
        .screens
        .workspace
        .workbench
        .current
        .filter(|panel| panels.contains(panel));
    let current = remembered.or_else(|| {
        layout
            .leaves()
            .into_iter()
            .find(|leaf| !leaf.collapsed)
            .and_then(Leaf::active_panel)
    });
    let at = current
        .and_then(|current| panels.iter().position(|panel| *panel == current))
        .unwrap_or(0);
    let step = if forward { 1 } else { panels.len().saturating_sub(1) };
    let Some(next) = panels.get((at + step) % panels.len().max(1)).copied() else {
        return;
    };
    update(app, Msg::Activate(next));
}

fn target(panel: PanelId, x: f32, y: f32, leaves: &[LeafRect], layout: &Layout) -> Option<Target> {
    let drop = drop::resolve(leaves, x, y)?;
    // Do not offer a drop that would change nothing.
    if !layout.clone().apply_drop(&drop, panel) {
        return None;
    }
    let leaf = leaves.iter().find(|leaf| leaf.leaf == drop.leaf)?;
    Some(Target {
        preview: drop::preview(leaf, drop.place),
        caret: drop::caret(leaf, drop.place, y),
        drop,
    })
}

fn drag_over(app: &mut AppState, x: f32, y: f32, leaves: &[LeafRect]) {
    let Some(panel) = app.screens.workspace.workbench.drag.as_ref().map(|drag| drag.panel) else {
        return;
    };
    let found = target(panel, x, y, leaves, &state::active(app).layout);
    if let Some(drag) = &mut app.screens.workspace.workbench.drag {
        drag.target = found;
    }
}

fn drop_panel(app: &mut AppState, panel: PanelId, x: f32, y: f32, leaves: &[LeafRect]) {
    let editing = app.screens.workspace.workbench.editing();
    app.screens.workspace.workbench.drag = None;
    if !editing {
        return;
    }
    let Some(found) = target(panel, x, y, leaves, &state::active(app).layout) else {
        return;
    };
    if change(app, Weight::Structure, |layout| layout.apply_drop(&found.drop, panel)) {
        say(app, copy::moved(registry::title(panel)));
    }
}
