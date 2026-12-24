//! The workbench, driven through the harness: presets, edit mode, moving and
//! hiding panels, and what reaches the daemon.

use std::sync::{Arc, Mutex, PoisonError};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::layout_presets::LayoutPreset as Record;
use rune::{Key, Mods};

use super::model::{Layout, Leaf, Node, PanelId, Preset, presets, wire};
use super::{Msg, active, update};
use crate::daemon::fake::FakeDaemon;
use crate::domain::{LayoutPresetId, WorkspaceId};
use crate::screens::workspace::terminal::tests as terminal;
use crate::state::Route;
use crate::strings::workbench as copy;
use crate::testing::{Harness, fixtures};
use crate::ui::overlay::CONTEXT_MENU_KEY;

mod parity;
mod slow;

/// A fake daemon that keeps layout presets the way the real one does.
#[derive(Clone, Default)]
pub struct Presets {
    saved: Arc<Mutex<Vec<Record>>>,
    /// `repository name -> preset id`.
    defaults: Arc<Mutex<Vec<(String, String)>>>,
    /// Refuse every save while set.
    refuse: Arc<Mutex<bool>>,
}

impl Presets {
    pub fn saved(&self) -> Vec<Record> {
        self.saved.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn put(&self, preset: &Preset) {
        self.put_record(wire::to_record(preset));
    }

    pub fn put_record(&self, record: Record) {
        let mut saved = self.saved.lock().unwrap_or_else(PoisonError::into_inner);
        saved.retain(|have| have.id != record.id);
        saved.push(record);
    }

    pub fn set_default(&self, repository: &str, preset: &str) {
        let mut defaults = self.defaults.lock().unwrap_or_else(PoisonError::into_inner);
        defaults.retain(|(have, _)| have != repository);
        defaults.push((repository.to_owned(), preset.to_owned()));
    }

    /// The default the daemon holds for `repository`.
    pub fn default_of(&self, repository: &str) -> Option<String> {
        let defaults = self.defaults.lock().unwrap_or_else(PoisonError::into_inner);
        defaults
            .iter()
            .find(|(have, _)| have == repository)
            .map(|(_, preset)| preset.clone())
    }

    pub fn refuse_saves(&self, refuse: bool) {
        *self.refuse.lock().unwrap_or_else(PoisonError::into_inner) = refuse;
    }

    fn answer(&self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        // The terminal dock in the Terminal panel asks its own questions.
        self.layouts(request).or_else(|| terminal::answer(request, terminal::SCREEN))
    }

    /// The answers about presets alone, for another package's fake daemon
    /// that wants layout changes kept.
    pub fn layouts(&self, request: &ArchcarRequest) -> Option<ArchcarResponse> {
        match request {
            ArchcarRequest::ListLayoutPresets => Some(ArchcarResponse::LayoutPresets { presets: self.saved() }),
            ArchcarRequest::SaveLayoutPreset { preset } => {
                if *self.refuse.lock().unwrap_or_else(PoisonError::into_inner) {
                    return Some(ArchcarResponse::Error { message: "the disk is full".to_owned() });
                }
                self.put_record(preset.clone());
                Some(ArchcarResponse::LayoutPresetSaved { preset: preset.clone() })
            }
            ArchcarRequest::DeleteLayoutPreset { id } => {
                self.saved.lock().unwrap_or_else(PoisonError::into_inner).retain(|have| have.id != *id);
                Some(ArchcarResponse::Ack)
            }
            ArchcarRequest::SetProjectDefaultPreset { repository, preset_id } => {
                self.set_default(repository, preset_id);
                Some(ArchcarResponse::Ack)
            }
            ArchcarRequest::GetSettings { repository: Some(repository) } => {
                let defaults = self.defaults.lock().unwrap_or_else(PoisonError::into_inner);
                let toml = defaults
                    .iter()
                    .find(|(have, _)| have == repository)
                    .map(|(_, preset)| format!("[customization.view]\ndefault_layout_preset = \"{preset}\"\n"))
                    .unwrap_or_default();
                Some(ArchcarResponse::Settings { scope: repository.clone(), toml })
            }
            _ => None,
        }
    }

    /// A fake daemon serving the fixtures and these presets.
    pub fn daemon(&self) -> FakeDaemon {
        let daemon = FakeDaemon::with_inventory(fixtures::inventory());
        let presets = self.clone();
        daemon.respond(move |request| presets.answer(request));
        daemon
    }
}

/// The first fixture workspace, open, against `presets`.
pub fn open_with(presets: &Presets, dark: bool) -> Harness {
    let builder = Harness::builder()
        .daemon(presets.daemon())
        .route(Route::Workspace { name: fixtures::FIRST_WORKSPACE.to_owned() });
    let builder = if dark { builder } else { builder.light() };
    builder.start()
}

fn open() -> (Harness, Presets) {
    let presets = Presets::default();
    (open_with(&presets, true), presets)
}

pub fn send(harness: &mut Harness, msg: Msg) {
    harness.change(|app| update(app, msg));
}

fn layout(harness: &Harness) -> Layout {
    active(harness.state()).layout.clone()
}

fn active_id(harness: &Harness) -> String {
    active(harness.state()).id.0.clone()
}

fn status(harness: &Harness) -> Option<String> {
    harness.state().screens.workspace.workbench.status.clone()
}

fn root_ratio(layout: &Layout) -> f64 {
    match &layout.root {
        Node::Split(split) => split.ratio,
        Node::Leaf(_) => 0.0,
    }
}

fn press(harness: &mut Harness, key: Key) {
    harness.press(key, Mods::default());
}

fn custom(id: &str, name: &str, layout: Layout) -> Preset {
    Preset { id: LayoutPresetId(id.to_owned()), name: name.to_owned(), builtin: false, layout }
}

fn remembered(harness: &Harness) -> Option<String> {
    let state = harness.state();
    state
        .prefs
        .view(&state.daemon.identity())
        .layout_presets
        .get(&WorkspaceId(1))
        .map(|id| id.0.clone())
}

#[test]
fn a_workspace_opens_in_code_and_switches_preset_from_the_layout_menu() {
    let (mut harness, _) = open();
    assert_eq!(active_id(&harness), presets::CODE);
    let tree = harness.tree();
    let button = tree.find("layout-menu-button").expect("the layout button");
    assert_eq!(button.name.as_deref(), Some(copy::layout_button(copy::PRESET_CODE).as_str()));

    harness.click("layout-menu-trigger");
    let tree = harness.dump_tree("workbench-layout-menu");
    let menu = tree.walk().find(|node| node.role == "menu").expect("the menu is open");
    assert_eq!(menu.name.as_deref(), Some(copy::LAYOUT));
    let code = tree.find("layout-menu-preset-code").expect("the Code item");
    assert!(code.has_state("checked"), "{code:?}");
    assert!(tree.find("layout-menu-rename").is_none(), "a built-in cannot be renamed");

    harness.click("layout-menu-preset-review");
    assert_eq!(active_id(&harness), presets::REVIEW);
    assert_eq!(remembered(&harness).as_deref(), Some(presets::REVIEW));
    assert_eq!(status(&harness), Some(copy::selected(copy::PRESET_REVIEW)));
    assert!(harness.has_text(&copy::selected(copy::PRESET_REVIEW)));
    assert_eq!(harness.focused().as_deref(), Some("layout-menu-button"), "focus goes back to the button");
    let tree = harness.tree();
    assert!(tree.find("tab-changes").is_some_and(|tab| tab.has_state("selected")));
    assert!(tree.find("panel-terminal").is_none(), "Review has no terminal");

    // Another workspace is still in Code: the choice is per workspace.
    harness.dispatch(crate::update::Msg::Navigate(Route::Workspace { name: "sidebar-polish".to_owned() }));
    assert_eq!(active_id(&harness), presets::CODE);
}

#[test]
fn the_repository_default_applies_until_the_workspace_has_a_choice_of_its_own() {
    let presets = Presets::default();
    presets.set_default("conductor", presets::WATCH);
    let mut harness = open_with(&presets, true);
    assert_eq!(active_id(&harness), presets::WATCH);
    harness.click("layout-menu-trigger");
    let tree = harness.tree();
    let watch = tree.find("layout-menu-preset-watch").expect("the Watch item");
    assert_eq!(watch.name.as_deref(), Some(copy::default_preset(copy::PRESET_WATCH).as_str()));
    assert!(tree.find("layout-menu-set-default").is_some_and(|item| item.has_state("disabled")));
    harness.click("layout-menu-preset-wide");
    assert_eq!(active_id(&harness), presets::WIDE);

    harness.click("layout-menu-trigger");
    harness.click("layout-menu-set-default");
    assert_eq!(status(&harness), Some(copy::default_set(copy::PRESET_WIDE, "conductor")));
    assert!(harness.daemon.requests().iter().any(|request| matches!(
        request,
        ArchcarRequest::SetProjectDefaultPreset { repository, preset_id }
            if repository == "conductor" && preset_id == presets::WIDE
    )));
}

#[test]
fn a_split_is_resized_with_the_keyboard_in_edit_mode_and_a_built_in_is_copied_first() {
    let (mut harness, presets) = open();
    let tree = harness.tree();
    let handle = tree.find("split-code-7-handle").expect("the divider");
    assert!(!handle.can("focus"), "outside edit mode the divider is not a control: {handle:?}");

    harness.click("layout-menu-trigger");
    harness.click("layout-menu-edit");
    assert!(harness.state().screens.workspace.workbench.editing());
    let tree = harness.dump_tree("workbench-editing");
    let handle = tree.find("split-code-7-handle").expect("the handle");
    assert_eq!(handle.role, "splitter");
    assert_eq!(handle.name.as_deref(), Some(copy::RESIZE_COLUMNS));
    let bar = tree.find("layout-edit-bar").expect("the edit bar");
    assert_eq!((bar.role.as_str(), bar.name.as_deref()), ("toolbar", Some(copy::EDITING)));

    harness.focus_by_role("separator", copy::RESIZE_COLUMNS);
    press(&mut harness, Key::Right);
    assert!((root_ratio(&layout(&harness)) - 0.64).abs() < 1e-9, "{}", root_ratio(&layout(&harness)));
    // Code itself is untouched: the change went to a copy, which is now
    // what this workspace shows, and the person was told.
    let fork = active(harness.state()).clone();
    assert!(!fork.builtin);
    assert_eq!(fork.name, copy::edited(copy::PRESET_CODE));
    assert_eq!(remembered(&harness), Some(fork.id.0.clone()));
    assert!(harness.has_text(&copy::forked(copy::PRESET_CODE, &fork.name)));
    let code = harness.state().screens.workspace.workbench.preset(&LayoutPresetId(presets::CODE.to_owned())).cloned();
    assert_eq!(code.map(|preset| preset.layout), Some(presets::code_layout()));

    harness.press(Key::Left, Mods { shift: true, ..Mods::default() });
    assert!((root_ratio(&layout(&harness)) - 0.54).abs() < 1e-9, "{}", root_ratio(&layout(&harness)));
    assert_eq!(active_id(&harness), fork.id.0, "a second change does not copy again");
    let saved = presets.saved();
    assert_eq!(saved.len(), 1, "{saved:#?}");
    assert_eq!(saved[0].layout_json, wire::write(&layout(&harness)));

    // Revert goes back to how the layout was when editing began.
    harness.click("layout-revert");
    assert_eq!(layout(&harness), presets::code_layout());
    assert_eq!(status(&harness).as_deref(), Some(copy::REVERTED));
    press(&mut harness, Key::Escape);
    assert!(!harness.state().screens.workspace.workbench.editing(), "Escape leaves edit mode");
}

#[test]
fn a_panel_is_moved_by_keyboard_through_the_move_menu() {
    let (mut harness, presets) = open();
    send(&mut harness, Msg::Edit(true));
    let name = copy::move_panel(copy::CHANGES);
    harness.focus_by_role("button", &name);
    press(&mut harness, Key::Enter);
    let tree = harness.dump_tree("workbench-move-menu");
    let menu = tree.walk().find(|node| node.role == "menu").expect("the move menu");
    assert_eq!(menu.name.as_deref(), Some(name.as_str()));
    assert!(tree.find("move-code-3-earlier").is_some_and(|item| !item.has_state("disabled")));
    // Down to "Move to next group", past "Move left", "Move right" and
    // "Move to previous group".
    for _ in 0..3 {
        press(&mut harness, Key::Down);
    }
    press(&mut harness, Key::Enter);
    let moved = layout(&harness);
    let group = moved.leaf_of(PanelId::Changes).expect("changes is still visible");
    assert_eq!(group.panels, [PanelId::Terminal, PanelId::Changes]);
    assert_eq!(group.active_panel(), Some(PanelId::Changes));
    assert_eq!(status(&harness), Some(copy::moved(copy::CHANGES)));
    assert_eq!(presets.saved().len(), 1, "the move was saved");

    // And into a new group of its own, to the left of the one it is in.
    send(&mut harness, Msg::Move { panel: PanelId::Changes, step: super::model::Move::Split(super::model::Edge::Left) });
    let split = layout(&harness);
    assert_eq!(split.leaf_of(PanelId::Changes).map(|leaf| leaf.panels.clone()), Some(vec![PanelId::Changes]));
    assert_eq!(split.leaves().len(), 5);
    harness.assert_accessible();
}

#[test]
fn a_panel_is_hidden_from_its_tab_and_restored_from_the_layout_menu() {
    let (mut harness, _) = open();
    harness.secondary_click("tab-files");
    let tree = harness.tree();
    let hide = tree.find(&format!("{CONTEXT_MENU_KEY}-hide")).expect("the hide item");
    assert_eq!(hide.name.as_deref(), Some(copy::hide(copy::FILES).as_str()));
    assert!(tree.find(&format!("{CONTEXT_MENU_KEY}-later")).is_none(), "moves are offered only while editing");
    harness.click(&format!("{CONTEXT_MENU_KEY}-hide"));
    assert!(!layout(&harness).visible().contains(&PanelId::Files));
    assert!(!harness.has("tab-files"));
    assert_eq!(status(&harness), Some(copy::hidden(copy::FILES)));

    harness.click("layout-menu-trigger");
    let tree = harness.tree();
    let show = tree.find("layout-menu-show-files").expect("files is listed as hidden");
    assert_eq!(show.name.as_deref(), Some(copy::show(copy::FILES).as_str()));
    harness.click("layout-menu-show-files");
    let restored = layout(&harness);
    assert_eq!(restored.leaf_of(PanelId::Files).and_then(Leaf::active_panel), Some(PanelId::Files));
    assert!(harness.tree().find("tab-files").is_some_and(|tab| tab.has_state("selected")));
    assert!(harness.has("panel-files"));
    assert_eq!(status(&harness), Some(copy::shown(copy::FILES)));
}

#[test]
fn tabs_switch_by_click_and_by_arrow_key_without_touching_the_preset() {
    let (mut harness, presets) = open();
    let tree = harness.tree();
    let tabs = tree.find("tablist-code-3").expect("the inspector's tabs");
    assert_eq!((tabs.role.as_str(), tabs.name.as_deref()), ("tab-list", Some(copy::PANELS)));
    let changes = tree.find("tab-changes").expect("the changes tab");
    assert!(changes.role == "tab" && changes.has_state("selected"), "{changes:?}");
    assert_eq!(changes.name, Some(copy::tab_with_badge(copy::CHANGES, "4")), "four changed files");

    harness.click("tab-summary");
    assert_eq!(layout(&harness).leaf_of(PanelId::Summary).and_then(Leaf::active_panel), Some(PanelId::Summary));
    assert!(harness.has("panel-summary") && !harness.has("panel-changes"), "only the showing panel is drawn");
    press(&mut harness, Key::Right);
    assert_eq!(layout(&harness).leaf_of(PanelId::Files).and_then(Leaf::active_panel), Some(PanelId::Files));
    assert_eq!(harness.focused().as_deref(), Some("tab-files"));

    send(&mut harness, Msg::Cycle { forward: true });
    send(&mut harness, Msg::Cycle { forward: false });
    assert_eq!(active_id(&harness), presets::CODE, "showing a tab is not an edit");
    assert_eq!(presets.saved(), Vec::new());
}

#[test]
fn collapsing_a_group_is_this_windows_business_and_is_not_saved() {
    let (mut harness, presets) = open();
    harness.click("toggle-side");
    let folded = layout(&harness);
    assert!(folded.leaf_of(PanelId::Terminal).is_some_and(|leaf| leaf.collapsed));
    assert!(!harness.has("panel-terminal"));
    assert_eq!(active_id(&harness), presets::CODE, "no copy of Code was made");
    assert!(presets.saved().is_empty(), "and nothing was sent to the daemon");
    let tree = harness.tree();
    assert_eq!(tree.find("toggle-side").and_then(|node| node.name.as_deref()), Some(copy::EXPAND_SIDE));
    let expand = tree.find("collapse-code-4").expect("a collapsed group can be expanded");
    assert_eq!(expand.name.as_deref(), Some(copy::EXPAND));
    harness.click("collapse-code-4");
    assert!(harness.has("panel-terminal"));

    // Collapse the whole side: it stands as a rail, and a panel's button
    // on the rail expands straight to that panel.
    for panel in [PanelId::Pr, PanelId::Summary, PanelId::Terminal] {
        let leaf = layout(&harness).leaf_of(panel).expect("visible").id.clone();
        send(&mut harness, Msg::Collapse { leaf, collapsed: true });
    }
    let tree = harness.dump_tree("workbench-rail");
    let rail = tree.find("leaf-code-3").expect("the inspector's rail");
    assert!(rail.bounds[2] <= super::model::limits::COLLAPSED_RAIL + 0.5, "{:?}", rail.bounds);
    harness.assert_accessible();
    harness.click("rail-files");
    assert!(harness.has("panel-files"));
}

#[test]
fn saving_renaming_and_deleting_a_preset_go_through_the_daemon() {
    let (mut harness, presets) = open();
    harness.click("layout-menu-trigger");
    harness.click("layout-menu-save-as");
    assert!(harness.has("prompt-input"), "asks for a name");
    press(&mut harness, Key::Enter);
    let copy_name = copy::copy_of(copy::PRESET_CODE);
    assert_eq!(active(harness.state()).name, copy_name);
    assert_eq!(presets.saved().iter().map(|record| record.name.clone()).collect::<Vec<_>>(), std::slice::from_ref(&copy_name));
    let id = active_id(&harness);
    assert!(id.starts_with("custom-"), "{id}");

    harness.click("layout-menu-trigger");
    harness.click("layout-menu-rename");
    harness.press(Key::Text("Pairing".to_owned()), Mods::default());
    press(&mut harness, Key::Enter);
    assert_eq!(active(harness.state()).name, "Pairing");
    assert_eq!(presets.saved()[0].name, "Pairing");
    assert_eq!(presets.saved()[0].id, id, "renamed in place");

    harness.click("layout-menu-trigger");
    harness.click("layout-menu-delete");
    let tree = harness.tree();
    let dialog = tree.walk().find(|node| node.role == "alertdialog" || node.role == "alert-dialog" || node.role == "dialog").expect("a confirmation");
    assert_eq!(dialog.name.as_deref(), Some(copy::delete_title("Pairing").as_str()));
    harness.click("prompt-confirm");
    assert_eq!(presets.saved(), Vec::new());
    assert_eq!(active_id(&harness), presets::CODE, "back to Code");
    assert_eq!(status(&harness), Some(copy::deleted("Pairing")));
}

#[test]
fn saved_presets_load_from_the_daemon_and_a_broken_one_says_so() {
    let presets = Presets::default();
    let mut mine = presets::code_layout();
    mine.remove_panel(PanelId::Terminal);
    presets.put(&custom("custom-mine", "Mine", mine.clone()));
    presets.put_record(Record {
        layout_json: r#"{"version":1,"regions":{}}"#.to_owned(),
        ..wire::to_record(&custom("custom-old", "Old", presets::code_layout()))
    });
    // The daemon's own built-in record, in its pre-tree format, is ignored.
    presets.put_record(Record {
        builtin: true,
        ..wire::to_record(&custom("code", "Code", mine.clone()))
    });
    let mut harness = open_with(&presets, true);
    let names: Vec<String> = harness.state().screens.workspace.workbench.presets.iter().map(|preset| preset.name.clone()).collect();
    assert_eq!(names, ["Code", "Wide", "Review", "Watch", "Mine", "Old"]);
    assert!(harness.has_text(&copy::invalid("Old")));
    send(&mut harness, Msg::Select(LayoutPresetId("custom-mine".to_owned())));
    assert_eq!(layout(&harness), mine);
    assert!(!harness.has("panel-terminal"));
    send(&mut harness, Msg::Select(LayoutPresetId(presets::CODE.to_owned())));
    assert_eq!(layout(&harness), presets::code_layout());
    assert_eq!(status(&harness).as_deref(), Some(copy::reset_done(copy::PRESET_CODE).as_str()));
}

#[test]
fn a_save_that_fails_keeps_the_layout_and_offers_to_try_again() {
    let presets = Presets::default();
    presets.put(&custom("custom-mine", "Mine", presets::code_layout()));
    let mut harness = open_with(&presets, true);
    send(&mut harness, Msg::Select(LayoutPresetId("custom-mine".to_owned())));
    presets.refuse_saves(true);
    send(&mut harness, Msg::Hide(PanelId::Terminal));
    assert!(!layout(&harness).visible().contains(&PanelId::Terminal), "the change is kept here");
    assert!(harness.has_text(copy::NOT_SAVED));
    assert_eq!(wire::read(&presets.saved()[0].layout_json).layout, presets::code_layout());

    presets.refuse_saves(false);
    // The Changes panel has a "Try again" of its own; this is the toast's.
    let retry = harness
        .keys()
        .into_iter()
        .find(|key| key.starts_with("toast-") && key.ends_with("-action"))
        .expect("the toast's button");
    harness.click(&retry);
    assert_eq!(wire::read(&presets.saved()[0].layout_json).layout, layout(&harness));
}

#[test]
fn switching_machine_forgets_the_other_machines_presets() {
    let presets = Presets::default();
    presets.put(&custom("custom-mine", "Mine", presets::code_layout()));
    let mut harness = open_with(&presets, true);
    assert_eq!(harness.state().screens.workspace.workbench.presets.len(), 5);
    send(&mut harness, Msg::Edit(true));
    harness.dispatch(crate::update::Msg::MachineChanged {
        daemon: crate::daemon::DaemonId::Saved("studio".to_owned()),
        label: "studio".to_owned(),
    });
    let workbench = &harness.state().screens.workspace.workbench;
    assert!(!workbench.editing());
    assert_eq!(workbench.presets, presets::builtins());
}
