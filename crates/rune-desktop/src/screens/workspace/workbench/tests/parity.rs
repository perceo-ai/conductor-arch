//! The workbench held against what the Electron app did (`docs/rune/parity/
//! 02-shell.md` section 4 and `04-panels.md` section 0): one test for each
//! behaviour the other workbench tests do not already drive. The checklist
//! in `docs/rune/checklist/wp-30b/workbench.md` says which test proves what.

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};
use rune::{Icon, Key, Mods};

use super::super::model::{
    Direction, Display, Drop, Edge, Layout, Leaf, Move, Node, PanelId, PanelKind, Place, limits,
    presets, wire,
};
use super::super::registry;
use super::super::{Msg, active, update};
use super::{
    Presets, active_id, custom, layout, open, open_with, press, remembered, root_ratio, send,
    status,
};
use crate::commands::{self, CommandId};
use crate::domain::LayoutPresetId;
use crate::screens::workspace;
use crate::settings::SplitDirection;
use crate::state::Route;
use crate::strings::workbench as copy;
use crate::testing::{Harness, fixtures};
use crate::ui::icons;
use crate::ui::overlay::CONTEXT_MENU_KEY;

/// The primary modifier with Shift: Command on macOS, Ctrl elsewhere.
const PRIMARY_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

/// The pause between the two presses of a double press, in seconds.
const DOUBLE_PRESS_GAP: f64 = 0.02;

/// A saved preset of the person's own, used where a test must not copy a
/// built-in first.
const MINE: &str = "custom-mine";

fn id(preset: &str) -> LayoutPresetId {
    LayoutPresetId(preset.to_owned())
}

fn first_workspace() -> Route {
    Route::Workspace {
        name: fixtures::FIRST_WORKSPACE.to_owned(),
    }
}

/// The first fixture workspace, open, with a saved preset called Mine that
/// is a copy of Code.
fn open_with_mine() -> (Harness, Presets) {
    let presets = Presets::default();
    presets.put(&custom(MINE, "Mine", presets::code_layout()));
    let harness = open_with(&presets, true);
    (harness, presets)
}

/// The first fixture workspace, open, on a daemon that keeps `presets` but
/// refuses every request `refuse` picks out.
fn open_refusing(presets: &Presets, refuse: fn(&ArchcarRequest) -> bool) -> Harness {
    let daemon = presets.daemon();
    daemon.respond(move |request| {
        refuse(request).then(|| ArchcarResponse::Error {
            message: "not now".to_owned(),
        })
    });
    Harness::builder()
        .daemon(daemon)
        .route(first_workspace())
        .start()
}

/// Run a command the way its shortcut, the palette and the menu bar do.
fn run(harness: &mut Harness, command: CommandId) {
    harness.change_with(move |app, tx| {
        assert!(
            commands::invoke(app, tx, command),
            "{command:?} cannot run here"
        );
    });
}

fn editing(harness: &Harness) -> bool {
    harness.state().screens.workspace.workbench.editing()
}

/// The panel being dragged, when one is.
fn dragging(harness: &Harness) -> Option<PanelId> {
    let workbench = &harness.state().screens.workspace.workbench;
    workbench.drag.as_ref().map(|drag| drag.panel)
}

/// Whether `panel` is the tab on show in its group.
fn showing(harness: &Harness, panel: PanelId) -> bool {
    layout(harness).leaf_of(panel).and_then(Leaf::active_panel) == Some(panel)
}

fn group_of(harness: &Harness, panel: PanelId) -> String {
    let shown = layout(harness);
    shown
        .leaf_of(panel)
        .expect("the panel is visible")
        .id
        .clone()
}

/// What a screen reader calls the element with this key.
fn name_of(harness: &Harness, key: &str) -> Option<String> {
    let tree = harness.tree();
    tree.find(key).and_then(|node| node.name.clone())
}

fn has_state(harness: &Harness, key: &str, state: &str) -> bool {
    let tree = harness.tree();
    tree.find(key).is_some_and(|node| node.has_state(state))
}

/// Whether these words are on screen, drawn or as an element's name.
fn says(harness: &Harness, words: &str) -> bool {
    harness.has_text(words) || harness.tree().names().contains(&words)
}

/// The title of the prompt that is open.
fn prompt_title(harness: &Harness) -> Option<String> {
    let tree = harness.tree();
    let prompt = tree.walk().find(|node| node.role == "alert-dialog");
    prompt.and_then(|node| node.name.clone())
}

/// Which of `wanted` the open menu has, top to bottom.
fn menu_order(harness: &Harness, wanted: &[&str]) -> Vec<String> {
    let tree = harness.tree();
    let menu = tree
        .walk()
        .find(|node| node.role == "menu")
        .expect("a menu is open");
    menu.walk()
        .filter_map(|node| node.key.as_deref())
        .filter(|key| wanted.contains(key))
        .map(str::to_owned)
        .collect()
}

/// Every layout the daemon was asked to save, oldest first.
fn saves(harness: &Harness) -> Vec<Layout> {
    let requests = harness.daemon.requests();
    requests
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::SaveLayoutPreset { preset } => {
                Some(wire::read(&preset.layout_json).layout)
            }
            _ => None,
        })
        .collect()
}

/// The ratio of the split with this id.
fn ratio_of(layout: &Layout, split: &str) -> Option<f64> {
    fn find(node: &Node, id: &str) -> Option<f64> {
        let Node::Split(split) = node else {
            return None;
        };
        if split.id == id {
            return Some(split.ratio);
        }
        find(&split.first, id).or_else(|| find(&split.second, id))
    }
    find(&layout.root, split)
}

/// A layout as words: `row(a 0.62 b)`, a group as `[tabs]` with `*` on the
/// tab showing and `~` after a group that has no tab bar of its own.
fn shape(node: &Node) -> String {
    match node {
        Node::Leaf(leaf) => {
            let tabs: Vec<String> = leaf
                .panels
                .iter()
                .enumerate()
                .map(|(index, panel)| {
                    let mark = if index == leaf.active { "*" } else { "" };
                    format!("{}{mark}", panel.id())
                })
                .collect();
            let bare = if leaf.display == Display::Compact {
                "~"
            } else {
                ""
            };
            format!("[{}]{bare}", tabs.join(","))
        }
        Node::Split(split) => {
            let way = match split.direction {
                Direction::Row => "row",
                Direction::Column => "column",
            };
            let (first, second) = (shape(&split.first), shape(&split.second));
            format!("{way}({first} {} {second})", split.ratio)
        }
    }
}

/// A layout that is the chat and nothing else.
fn chat_only() -> Layout {
    Layout {
        root: Node::Leaf(Leaf {
            id: "only".to_owned(),
            panels: vec![PanelId::Chat],
            active: 0,
            display: Display::Tabs,
            collapsed: false,
        }),
    }
}

// The model and the registry.

#[test]
fn each_built_in_layout_has_the_shape_and_the_hidden_panels_electron_shipped() {
    let builtins = presets::builtins();
    let shapes: Vec<(&str, &str, String)> = builtins
        .iter()
        .map(|preset| {
            assert!(preset.builtin, "{} is locked", preset.name);
            let shape = shape(&preset.layout.root);
            (preset.id.0.as_str(), preset.name.as_str(), shape)
        })
        .collect();
    let code = "row([chat*] 0.62 column([pr*]~ 0.1 \
                column([summary,files,changes*,checks] 0.58 [terminal*]~)))";
    let wide = "row([chat*] 0.72 [summary,files*,changes,checks])";
    let review = "row([changes*,files] 0.55 column([pr*]~ 0.12 [chat*,checks]))";
    let watch = "column(row([chat*] 0.6 [checks*,processes]) 0.7 [terminal*]~)";
    assert_eq!(
        shapes,
        [
            ("code", "Code", code.to_owned()),
            ("wide", "Wide", wide.to_owned()),
            ("review", "Review", review.to_owned()),
            ("watch", "Watch", watch.to_owned()),
        ]
    );

    // What a preset hides is every panel its tree leaves out.
    let hidden: Vec<String> = builtins
        .iter()
        .map(|preset| wire::write_hidden(&preset.layout))
        .collect();
    assert_eq!(
        hidden,
        [
            r#"["todos","checkpoints","processes","timeline","context"]"#,
            r#"["pr","terminal","todos","checkpoints","processes","timeline","context"]"#,
            r#"["summary","terminal","todos","checkpoints","processes","timeline","context"]"#,
            r#"["pr","summary","files","changes","todos","checkpoints","timeline","context"]"#,
        ]
    );
}

#[test]
fn the_twelve_panels_keep_their_ids_titles_icons_and_kinds() {
    let expected: [(&str, &str, &Icon, PanelKind); 12] = [
        ("chat", "Chat", &icons::SEND, PanelKind::Tab),
        (
            "pr",
            "Pull request",
            &icons::GIT_PULL_REQUEST,
            PanelKind::Strip,
        ),
        ("summary", "Summary", &icons::FILE_TEXT, PanelKind::Tab),
        ("files", "Files", &icons::FOLDER, PanelKind::Tab),
        ("changes", "Changes", &icons::GIT_COMPARE, PanelKind::Tab),
        ("checks", "Checks", &icons::CIRCLE_CHECK, PanelKind::Tab),
        ("terminal", "Terminal", &icons::TERMINAL, PanelKind::Dock),
        ("todos", "Todos", &icons::CIRCLE_CHECK, PanelKind::Tab),
        (
            "checkpoints",
            "Checkpoints",
            &icons::HISTORY,
            PanelKind::Tab,
        ),
        ("processes", "Processes", &icons::MONITOR, PanelKind::Tab),
        ("timeline", "Timeline", &icons::HISTORY, PanelKind::Tab),
        ("context", "Context", &icons::PAPERCLIP, PanelKind::Tab),
    ];
    for (panel, (id, title, glyph, kind)) in PanelId::ALL.into_iter().zip(expected) {
        assert_eq!(panel.id(), id);
        assert_eq!(PanelId::from_id(id), Some(panel));
        assert_eq!(registry::title(panel), title);
        assert!(
            std::ptr::eq(registry::glyph(panel), glyph),
            "{id} has the wrong icon"
        );
        assert_eq!(panel.kind(), kind, "{id}");
        // A panel moved into a group of its own gets a tab bar only when it
        // is an ordinary panel: the strip and the dock are their own chrome.
        let alone = if kind == PanelKind::Tab {
            Display::Tabs
        } else {
            Display::Compact
        };
        assert_eq!(Display::for_panel(panel), alone, "{id}");
    }
    assert_eq!(
        PanelId::from_id("plugin-panel"),
        None,
        "no panel but the twelve"
    );
}

#[test]
fn chat_and_the_terminal_have_minimum_sizes_of_their_own() {
    for panel in PanelId::ALL {
        let (width, height) = match panel {
            PanelId::Chat => (360.0, 240.0),
            PanelId::Terminal => (160.0, 160.0),
            PanelId::Pr => (220.0, limits::STRIP_HEIGHT),
            _ => (220.0, 80.0),
        };
        assert!(
            (panel.min_width() - width).abs() < f32::EPSILON,
            "{panel:?} may be {} wide",
            panel.min_width()
        );
        assert!(
            (panel.min_height() - height).abs() < f32::EPSILON,
            "{panel:?} may be {} tall",
            panel.min_height()
        );
    }
}

#[test]
fn a_new_group_takes_the_lowest_free_id_and_a_tie_for_host_goes_to_the_later_group() {
    let mut split = presets::code_layout();
    let chat = split.leaf_of(PanelId::Chat).expect("chat").id.clone();
    let right_of_chat = Drop {
        leaf: chat,
        place: Place::Edge(Edge::Right),
    };
    assert!(split.apply_drop(&right_of_chat, PanelId::Files));
    let made = split.leaf_of(PanelId::Files).map(|leaf| leaf.id.as_str());
    assert_eq!(made, Some("n1"), "the same edit gives the same ids");
    let Node::Split(root) = &split.root else {
        panic!("the root is a split")
    };
    assert_eq!(
        root.first.id(),
        "n2",
        "the split made around chat and files"
    );

    // Review has two tab groups of two panels. A panel shown with nowhere
    // stated joins the later one.
    let mut review = presets::builtins().remove(2).layout;
    assert!(review.add_panel(PanelId::Todos, None));
    let host = review.leaf_of(PanelId::Todos).expect("todos is visible");
    assert_eq!(
        host.panels,
        [PanelId::Chat, PanelId::Checks, PanelId::Todos]
    );
}

// Which preset a workspace opens in, and what the daemon is asked.

#[test]
fn each_repository_has_a_default_of_its_own_read_from_its_settings() {
    let presets = Presets::default();
    presets.set_default("conductor", presets::WATCH);
    presets.set_default("storefront", presets::REVIEW);
    let mut harness = open_with(&presets, true);
    assert_eq!(active_id(&harness), presets::WATCH);
    harness.dispatch(crate::update::Msg::Navigate(Route::Workspace {
        name: "checkout-copy".to_owned(),
    }));
    assert_eq!(active_id(&harness), presets::REVIEW);
    let asked: Vec<String> = harness
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::GetSettings {
                repository: Some(repository),
            } => Some(repository),
            _ => None,
        })
        .collect();
    for repository in ["conductor", "storefront"] {
        assert!(
            asked.iter().any(|have| have == repository),
            "{repository} was never asked for: {asked:?}"
        );
    }
}

#[test]
fn a_preset_that_is_gone_falls_through_to_the_repository_default_and_then_to_code() {
    let presets = Presets::default();
    presets.put(&custom(MINE, "Mine", presets::code_layout()));
    presets.set_default("conductor", presets::WATCH);
    let mut harness = open_with(&presets, true);
    send(&mut harness, Msg::Select(id(MINE)));
    assert_eq!(active_id(&harness), MINE);
    // Deleting the preset on show goes to the repository's default, not
    // straight to Code.
    send(&mut harness, Msg::Delete);
    assert_eq!(active_id(&harness), presets::WATCH);
    assert_eq!(status(&harness), Some(copy::deleted("Mine")));
    assert!(presets.saved().is_empty(), "deleted on the daemon too");

    // A default that names a preset nobody has is no default.
    let presets = Presets::default();
    presets.set_default("conductor", "custom-gone");
    let harness = open_with(&presets, true);
    assert_eq!(active_id(&harness), presets::CODE);
}

#[test]
fn a_renamed_workspace_keeps_its_preset() {
    let (mut harness, _) = open();
    send(&mut harness, Msg::Select(id(presets::REVIEW)));
    harness.daemon.update_inventory(|inventory| {
        inventory.workspaces[0].name = "payments-renamed".to_owned();
    });
    harness.emit(ArchcarEvent::WorkspaceRenamed {
        old_name: fixtures::FIRST_WORKSPACE.to_owned(),
        new_name: "payments-renamed".to_owned(),
    });
    assert_eq!(harness.state().nav.workspace(), Some("payments-renamed"));
    assert_eq!(active_id(&harness), presets::REVIEW);
    assert_eq!(remembered(&harness).as_deref(), Some(presets::REVIEW));
}

#[test]
fn a_second_copy_of_the_same_built_in_gets_a_name_of_its_own() {
    let (mut harness, presets) = open();
    send(&mut harness, Msg::Hide(PanelId::Terminal));
    let first = copy::edited(copy::PRESET_CODE);
    assert_eq!(active(harness.state()).name, first);
    send(&mut harness, Msg::Select(id(presets::CODE)));
    assert!(
        harness.has("panel-terminal"),
        "Code itself is as it shipped"
    );
    send(&mut harness, Msg::Hide(PanelId::Pr));
    let second = copy::numbered(&first, 2);
    assert_eq!(active(harness.state()).name, second);
    assert!(harness.has_text(&copy::forked(copy::PRESET_CODE, &second)));
    let mut names: Vec<String> = presets
        .saved()
        .into_iter()
        .map(|record| record.name)
        .collect();
    names.sort();
    assert_eq!(names, [first, second]);
}

#[test]
fn edits_made_while_a_save_is_under_way_go_out_as_one_save_of_the_latest_layout() {
    let (mut harness, presets) = open_with_mine();
    send(&mut harness, Msg::Select(id(MINE)));
    // Three edits before the daemon has answered the first save.
    harness.change(|app| {
        for panel in [PanelId::Terminal, PanelId::Pr, PanelId::Summary] {
            update(app, Msg::Hide(panel));
        }
    });
    let sent = saves(&harness);
    assert_eq!(sent.len(), 2, "the first edit, then the other two together");
    assert_eq!(sent.last(), Some(&layout(&harness)));
    let stored = wire::read(&presets.saved()[0].layout_json).layout;
    assert_eq!(stored, layout(&harness));
    let saving = &harness.state().screens.workspace.workbench.saving;
    assert!(saving.in_flight.is_none() && saving.queued.is_empty());
}

#[test]
fn a_save_answered_after_a_switch_of_machine_is_dropped_and_nothing_waiting_follows_it() {
    let (mut harness, presets) = open_with_mine();
    send(&mut harness, Msg::Select(id(MINE)));
    presets.refuse_saves(true);
    harness.change(|app| {
        update(app, Msg::Hide(PanelId::Terminal));
        // This one waits its turn behind the save above.
        update(app, Msg::Hide(PanelId::Pr));
        // The app moves to another machine before the answer is delivered.
        let moved = crate::update::Msg::MachineChanged {
            daemon: crate::daemon::DaemonId::Saved("studio".to_owned()),
            label: "studio".to_owned(),
        };
        crate::update::update(app, moved);
    });
    assert_eq!(
        saves(&harness).len(),
        1,
        "the waiting edit never reached the new machine"
    );
    let state = harness.state();
    assert!(
        !state.overlays.toasts.messages().contains(&copy::NOT_SAVED),
        "the old machine's refusal is not this machine's news"
    );
    let saving = &state.screens.workspace.workbench.saving;
    assert!(saving.in_flight.is_none() && saving.queued.is_empty());
}

#[test]
fn a_delete_the_daemon_refuses_puts_the_preset_back_and_says_so() {
    let presets = Presets::default();
    presets.put(&custom(MINE, "Mine", presets::code_layout()));
    let mut harness = open_refusing(&presets, |request| {
        matches!(request, ArchcarRequest::DeleteLayoutPreset { .. })
    });
    send(&mut harness, Msg::Select(id(MINE)));
    send(&mut harness, Msg::Delete);
    assert!(harness.has_text(copy::NOT_DELETED));
    let workbench = &harness.state().screens.workspace.workbench;
    assert!(
        workbench.preset(&id(MINE)).is_some(),
        "still on the daemon, so still listed"
    );
    assert_eq!(presets.saved().len(), 1);
}

#[test]
fn a_repository_default_the_daemon_refuses_changes_nothing_and_says_so() {
    let presets = Presets::default();
    let mut harness = open_refusing(&presets, |request| {
        matches!(request, ArchcarRequest::SetProjectDefaultPreset { .. })
    });
    send(&mut harness, Msg::Select(id(presets::WIDE)));
    send(&mut harness, Msg::SetRepositoryDefault);
    assert!(harness.has_text(&copy::default_not_set("conductor")));
    let workbench = &harness.state().screens.workspace.workbench;
    assert_eq!(workbench.defaults.get("conductor"), Some(&None));
    let done = copy::default_set(copy::PRESET_WIDE, "conductor");
    assert_ne!(status(&harness), Some(done));
}

// The layout menu and its dialogs.

/// What is open above the page, bottom to top.
fn open_overlays(harness: &Harness) -> Vec<String> {
    let keys = harness.state().overlays.stack.keys();
    keys.into_iter().map(str::to_owned).collect()
}

/// Open the layout menu and then the menu of one of its presets.
fn open_preset_menu(harness: &mut Harness, preset: &str) {
    harness.click("layout-menu-trigger");
    harness.secondary_click(&format!("layout-menu-preset-{preset}"));
}

#[test]
fn a_saved_layout_is_renamed_and_deleted_from_its_own_menu_without_being_chosen() {
    let (mut harness, presets) = open_with_mine();
    open_preset_menu(&mut harness, MINE);
    assert_eq!(
        open_overlays(&harness),
        [CONTEXT_MENU_KEY],
        "it takes the place of the layout menu"
    );
    let offered = [
        "context-menu-rename",
        "context-menu-delete",
        "context-menu-set-default",
    ];
    assert_eq!(menu_order(&harness, &offered), offered);
    assert!(harness.snapshot("workbench-preset-menu").exists());

    harness.click("context-menu-rename");
    assert_eq!(prompt_title(&harness), Some(copy::rename_title("Mine")));
    harness.press(Key::Text("Pairing".to_owned()), Mods::default());
    press(&mut harness, Key::Enter);
    assert_eq!(status(&harness), Some(copy::renamed("Pairing")));
    let saved = presets.saved();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved.first().map(|record| record.name.as_str()), Some("Pairing"));
    assert_eq!(active_id(&harness), presets::CODE, "Code is still on show");
    assert_eq!(remembered(&harness), None, "and nothing was chosen");

    open_preset_menu(&mut harness, MINE);
    harness.click("context-menu-delete");
    assert!(says(&harness, &copy::delete_message("Pairing")));
    assert_eq!(harness.focused().as_deref(), Some("prompt-cancel"));
    harness.click("prompt-confirm");
    assert_eq!(status(&harness), Some(copy::deleted("Pairing")));
    assert!(presets.saved().is_empty(), "deleted on the daemon too");
    assert_eq!(active_id(&harness), presets::CODE);
}

#[test]
fn deleting_a_layout_that_is_not_on_show_leaves_revert_where_it_was() {
    let (mut harness, _) = open_with_mine();
    send(&mut harness, Msg::Select(id(MINE)));
    send(&mut harness, Msg::SaveCopy("Other".to_owned()));
    let other = active(harness.state()).id.clone();
    send(&mut harness, Msg::Select(id(MINE)));
    send(&mut harness, Msg::Edit(true));
    let began = layout(&harness);
    send(&mut harness, Msg::Hide(PanelId::Summary));
    send(&mut harness, Msg::DeleteOf(other));
    send(&mut harness, Msg::Revert);
    assert_eq!(layout(&harness), began);
}

#[test]
fn a_default_that_changes_the_layout_on_show_moves_what_revert_goes_back_to() {
    let presets = Presets::default();
    let mut unlike_code = presets::code_layout();
    assert!(unlike_code.remove_panel(PanelId::Summary));
    presets.put(&custom(MINE, "Mine", unlike_code));
    let mut harness = open_with(&presets, true);
    assert_eq!(remembered(&harness), None, "no choice of its own");
    send(&mut harness, Msg::Edit(true));
    send(&mut harness, Msg::SetRepositoryDefaultOf(id(MINE)));
    assert_eq!(active_id(&harness), MINE, "it follows the default");
    let mine = layout(&harness);
    send(&mut harness, Msg::Revert);
    assert_eq!(layout(&harness), mine, "Mine is not overwritten with Code");
    let saved = presets.saved();
    let kept = saved.first().map(|record| wire::from_record(record).0.layout);
    assert_eq!(kept, Some(mine));
}

#[test]
fn a_built_in_layout_can_only_be_made_the_default_from_its_own_menu() {
    let (mut harness, presets) = open();
    open_preset_menu(&mut harness, presets::WIDE);
    for key in ["context-menu-rename", "context-menu-delete"] {
        assert!(!harness.has(key), "{key} is not offered for a built-in");
    }
    harness.click("context-menu-set-default");
    let done = copy::default_set(copy::PRESET_WIDE, "conductor");
    assert_eq!(status(&harness), Some(done));
    assert_eq!(presets.default_of("conductor").as_deref(), Some(presets::WIDE));

    // It is the default now, so there is nothing left to ask for.
    open_preset_menu(&mut harness, presets::WIDE);
    assert!(has_state(&harness, "context-menu-set-default", "disabled"));
    press(&mut harness, Key::Escape);

    // An item that names no preset has no menu of its own.
    harness.click("layout-menu-trigger");
    harness.secondary_click("layout-menu-edit");
    assert_eq!(open_overlays(&harness), ["layout-menu"]);
}

#[test]
fn a_presets_menu_opens_from_the_keyboard_and_gives_focus_back_to_the_layout_button() {
    let (mut harness, _) = open_with_mine();
    harness.click("layout-menu-trigger");
    // Edit layout, the four built-ins, then Mine.
    for _ in 0..5 {
        press(&mut harness, Key::Down);
    }
    assert_eq!(harness.focused().as_deref(), Some("layout-menu-preset-custom-mine"));
    press(&mut harness, Key::ContextMenu);
    assert_eq!(open_overlays(&harness), [CONTEXT_MENU_KEY]);
    assert!(harness.has("context-menu-rename"));
    press(&mut harness, Key::Escape);
    assert_eq!(open_overlays(&harness), Vec::<String>::new());
    assert_eq!(harness.focused().as_deref(), Some("layout-menu-button"));
}

#[test]
fn the_palette_saves_renames_deletes_and_sets_the_default_for_the_layout_on_show() {
    let (mut harness, presets) = open_with_mine();
    let can = |harness: &Harness, command| commands::available(harness.state(), command);
    assert!(can(&harness, CommandId::SaveLayoutAsNew));
    for command in [CommandId::RenameLayout, CommandId::DeleteLayout] {
        assert!(!can(&harness, command), "{command:?} is not for a built-in");
    }
    run(&mut harness, CommandId::SaveLayoutAsNew);
    assert_eq!(prompt_title(&harness).as_deref(), Some(copy::SAVE_TITLE));
    press(&mut harness, Key::Escape);

    send(&mut harness, Msg::Select(id(MINE)));
    run(&mut harness, CommandId::RenameLayout);
    assert_eq!(prompt_title(&harness), Some(copy::rename_title("Mine")));
    press(&mut harness, Key::Escape);

    run(&mut harness, CommandId::SetDefaultLayout);
    assert_eq!(presets.default_of("conductor").as_deref(), Some(MINE));
    assert!(
        !can(&harness, CommandId::SetDefaultLayout),
        "it is the default already"
    );

    run(&mut harness, CommandId::DeleteLayout);
    assert!(says(&harness, &copy::delete_message("Mine")));
    harness.click("prompt-confirm");
    assert!(presets.saved().is_empty(), "deleted on the daemon too");
    assert_eq!(active_id(&harness), presets::CODE);
}

#[test]
fn the_layout_menu_lists_its_actions_in_order_for_a_built_in_and_for_a_saved_preset() {
    let (mut harness, _) = open_with_mine();
    harness.click("layout-menu-trigger");
    let on_code = [
        "layout-menu-edit",
        "layout-menu-preset-code",
        "layout-menu-preset-wide",
        "layout-menu-preset-review",
        "layout-menu-preset-watch",
        "layout-menu-preset-custom-mine",
        "layout-menu-save-as",
        "layout-menu-set-default",
        "layout-menu-show-todos",
        "layout-menu-show-checkpoints",
        "layout-menu-show-processes",
        "layout-menu-show-timeline",
        "layout-menu-show-context",
        "layout-menu-reset",
    ];
    assert_eq!(menu_order(&harness, &on_code), on_code);
    for key in ["layout-menu-rename", "layout-menu-delete"] {
        assert!(!harness.has(key), "{key} is not offered for a built-in");
    }
    for heading in [copy::BUILT_IN, copy::SAVED, copy::HIDDEN_PANELS] {
        assert!(says(&harness, heading), "no {heading:?} heading");
    }
    assert!(has_state(&harness, "layout-menu-preset-code", "checked"));
    assert!(!has_state(
        &harness,
        "layout-menu-preset-custom-mine",
        "checked"
    ));
    let reset = copy::reset_to(copy::PRESET_CODE);
    assert_eq!(name_of(&harness, "layout-menu-reset"), Some(reset));

    harness.click("layout-menu-preset-custom-mine");
    harness.click("layout-menu-trigger");
    let on_mine = [
        "layout-menu-edit",
        "layout-menu-preset-code",
        "layout-menu-preset-wide",
        "layout-menu-preset-review",
        "layout-menu-preset-watch",
        "layout-menu-preset-custom-mine",
        "layout-menu-save-as",
        "layout-menu-rename",
        "layout-menu-delete",
        "layout-menu-set-default",
        "layout-menu-show-todos",
        "layout-menu-show-checkpoints",
        "layout-menu-show-processes",
        "layout-menu-show-timeline",
        "layout-menu-show-context",
        "layout-menu-reset",
    ];
    assert_eq!(menu_order(&harness, &on_mine), on_mine);
    assert!(has_state(
        &harness,
        "layout-menu-preset-custom-mine",
        "checked"
    ));
    assert!(!has_state(&harness, "layout-menu-preset-code", "checked"));
}

#[test]
fn the_layout_menu_works_from_the_keyboard_and_gives_focus_back() {
    let (mut harness, _) = open();
    send(&mut harness, Msg::Select(id(presets::REVIEW)));
    harness.click("layout-menu-trigger");
    assert!(harness.state().overlays.is_open("layout-menu"));
    press(&mut harness, Key::Escape);
    assert!(!harness.state().overlays.is_open("layout-menu"));
    assert_eq!(harness.focused().as_deref(), Some("layout-menu-button"));
    assert_eq!(active_id(&harness), presets::REVIEW, "Escape chose nothing");

    harness.click("layout-menu-trigger");
    harness.click("layout-menu-reset");
    assert_eq!(active_id(&harness), presets::CODE);
    assert_eq!(status(&harness), Some(copy::reset_done(copy::PRESET_CODE)));
    assert_eq!(remembered(&harness).as_deref(), Some(presets::CODE));
    assert_eq!(harness.focused().as_deref(), Some("layout-menu-button"));

    // End and then Home is the first item again: Edit layout.
    harness.click("layout-menu-trigger");
    press(&mut harness, Key::End);
    press(&mut harness, Key::Home);
    press(&mut harness, Key::Enter);
    assert!(editing(&harness));
}

#[test]
fn the_save_rename_and_delete_dialogs_say_what_they_do_and_cancelling_changes_nothing() {
    let (mut harness, presets) = open();
    harness.click("layout-menu-trigger");
    harness.click("layout-menu-save-as");
    assert_eq!(prompt_title(&harness).as_deref(), Some(copy::SAVE_TITLE));
    let confirm = name_of(&harness, "prompt-confirm");
    assert_eq!(confirm.as_deref(), Some(copy::SAVE_LAYOUT));
    press(&mut harness, Key::Escape);
    assert_eq!(active_id(&harness), presets::CODE, "cancelled: no copy");
    assert!(presets.saved().is_empty(), "nothing is there");

    harness.click("layout-menu-trigger");
    harness.click("layout-menu-save-as");
    harness.press(Key::Text("Pairing".to_owned()), Mods::default());
    press(&mut harness, Key::Enter);
    assert_eq!(status(&harness), Some(copy::saved("Pairing")));
    assert!(
        harness.has_text(&copy::saved("Pairing")),
        "the status line says so"
    );
    assert_eq!(remembered(&harness), Some(active_id(&harness)));

    harness.click("layout-menu-trigger");
    harness.click("layout-menu-rename");
    let title = copy::rename_title("Pairing");
    assert_eq!(prompt_title(&harness), Some(title));
    let confirm = name_of(&harness, "prompt-confirm");
    assert_eq!(confirm.as_deref(), Some(copy::RENAME_CONFIRM));
    harness.press(Key::Text("Review duty".to_owned()), Mods::default());
    press(&mut harness, Key::Enter);
    assert_eq!(status(&harness), Some(copy::renamed("Review duty")));

    harness.click("layout-menu-trigger");
    harness.click("layout-menu-delete");
    assert!(says(&harness, &copy::delete_message("Review duty")));
    let confirm = name_of(&harness, "prompt-confirm");
    assert_eq!(confirm.as_deref(), Some(copy::DELETE_LAYOUT));
    assert_eq!(
        harness.focused().as_deref(),
        Some("prompt-cancel"),
        "a delete starts on Cancel"
    );
    press(&mut harness, Key::Enter);
    assert_eq!(active(harness.state()).name, "Review duty");
    assert_eq!(presets.saved().len(), 1, "Return alone deleted nothing");
    let asked_to_delete = harness
        .daemon
        .requests()
        .iter()
        .any(|request| matches!(request, ArchcarRequest::DeleteLayoutPreset { .. }));
    assert!(!asked_to_delete);
}

// The layout commands.

#[test]
fn the_show_commands_bring_their_panel_on_screen_wherever_it_is() {
    let (mut harness, presets) = open();
    for (command, panel) in [
        (CommandId::ShowFiles, PanelId::Files),
        (CommandId::ShowChecks, PanelId::Checks),
        (CommandId::ShowSummary, PanelId::Summary),
        (CommandId::ShowChanges, PanelId::Changes),
    ] {
        run(&mut harness, command);
        assert!(showing(&harness, panel), "{panel:?} is the tab on show");
        assert!(harness.has(&format!("panel-{}", panel.id())));
    }

    // A collapsed group is expanded.
    let inspector = group_of(&harness, PanelId::Files);
    let collapse = Msg::Collapse {
        leaf: inspector.clone(),
        collapsed: true,
    };
    send(&mut harness, collapse);
    assert!(!harness.has("panel-changes"));
    run(&mut harness, CommandId::ShowFiles);
    let shown = layout(&harness);
    assert!(!shown.leaf(&inspector).expect("the group").collapsed);
    assert!(harness.has("panel-files"));
    assert_eq!(
        active_id(&harness),
        presets::CODE,
        "none of that is an edit"
    );
    assert!(presets.saved().is_empty(), "nothing is there");

    // A hidden panel is put back, which is an edit: Watch is copied first.
    send(&mut harness, Msg::Select(id(presets::WATCH)));
    assert!(!layout(&harness).visible().contains(&PanelId::Changes));
    run(&mut harness, CommandId::ShowChanges);
    assert!(showing(&harness, PanelId::Changes));
    assert!(harness.has("panel-changes"));
    assert_eq!(status(&harness), Some(copy::shown(copy::CHANGES)));
    assert_eq!(
        active(harness.state()).name,
        copy::edited(copy::PRESET_WATCH)
    );
    assert_eq!(presets.saved().len(), 1);
}

#[test]
fn a_show_command_moves_keyboard_focus_to_the_panel_it_showed() {
    let (mut harness, _) = open();
    run(&mut harness, CommandId::ShowFiles);
    let focused = harness.focused().unwrap_or_default();
    let tree = harness.tree();
    let panel = tree.find("panel-files").expect("the files panel");
    assert!(
        focused == "tab-files" || panel.find(&focused).is_some(),
        "focus stayed on {focused:?}"
    );
}

#[test]
fn next_and_previous_panel_walk_every_panel_in_tree_order_and_wrap() {
    let (mut harness, presets) = open();
    let inspector = |harness: &Harness| {
        let shown = layout(harness);
        shown.leaf_of(PanelId::Summary).and_then(Leaf::active_panel)
    };
    // From chat: the pull request bar, then the inspector's four tabs.
    send(&mut harness, Msg::Cycle { forward: true });
    let mut seen = Vec::new();
    for _ in 0..4 {
        send(&mut harness, Msg::Cycle { forward: true });
        seen.push(inspector(&harness));
    }
    assert_eq!(
        seen,
        [
            Some(PanelId::Summary),
            Some(PanelId::Files),
            Some(PanelId::Changes),
            Some(PanelId::Checks),
        ]
    );
    // On to the terminal, round to chat and the pull request bar, and into
    // the inspector again.
    for _ in 0..4 {
        send(&mut harness, Msg::Cycle { forward: true });
    }
    assert_eq!(inspector(&harness), Some(PanelId::Summary), "it wraps");
    // Back over the pull request bar, chat and the terminal to Checks.
    for _ in 0..4 {
        send(&mut harness, Msg::Cycle { forward: false });
    }
    assert_eq!(inspector(&harness), Some(PanelId::Checks), "and back");
    assert_eq!(
        active_id(&harness),
        presets::CODE,
        "showing a panel is not an edit"
    );
    assert!(presets.saved().is_empty(), "nothing is there");
}

#[test]
fn the_next_and_previous_panel_commands_step_one_panel_each() {
    let (mut harness, _) = open();
    run(&mut harness, CommandId::NextPanel);
    run(&mut harness, CommandId::NextPanel);
    assert!(
        showing(&harness, PanelId::Summary),
        "chat, the pull request bar, summary"
    );
    run(&mut harness, CommandId::NextPanel);
    assert!(showing(&harness, PanelId::Files));
    run(&mut harness, CommandId::PreviousPanel);
    assert!(showing(&harness, PanelId::Summary));
}

#[test]
fn the_toggle_right_panel_command_folds_the_side_group_and_opens_it_again() {
    let presets = Presets::default();
    presets.put(&custom("custom-chat", "Chat only", chat_only()));
    let mut harness = open_with(&presets, true);
    let folded = |harness: &Harness| {
        let shown = layout(harness);
        shown
            .leaf_of(PanelId::Terminal)
            .is_some_and(|leaf| leaf.collapsed)
    };
    run(&mut harness, CommandId::ToggleRightPanel);
    assert!(folded(&harness), "the last group without chat");
    assert!(!harness.has("panel-terminal"));
    run(&mut harness, CommandId::ToggleRightPanel);
    assert!(!folded(&harness));
    assert!(harness.has("panel-terminal"));
    assert_eq!(presets.saved().len(), 1, "folding saved nothing new");

    // A layout that is chat alone has no side group: no button for it, and
    // the command has nothing to do.
    send(&mut harness, Msg::Select(id("custom-chat")));
    assert!(!harness.has("toggle-side"));
    harness.change_with(|app, tx| {
        assert!(!commands::invoke(app, tx, CommandId::ToggleRightPanel));
    });
}

#[test]
fn the_toggle_terminal_command_shows_the_terminal_and_folds_it_when_it_is_showing() {
    let (mut harness, _) = open();
    let dock_open = |harness: &Harness| harness.state().prefs.window.terminal_dock_open;
    assert!(dock_open(&harness) && harness.has("panel-terminal"));
    // Showing: the command folds the dock down to its bar.
    run(&mut harness, CommandId::ToggleTerminal);
    assert!(!dock_open(&harness));
    // Folded: it opens again.
    run(&mut harness, CommandId::ToggleTerminal);
    assert!(dock_open(&harness));

    // In a collapsed group: the group is expanded.
    let terminal = group_of(&harness, PanelId::Terminal);
    let collapse = Msg::Collapse {
        leaf: terminal.clone(),
        collapsed: true,
    };
    send(&mut harness, collapse);
    assert!(!harness.has("panel-terminal"));
    run(&mut harness, CommandId::ToggleTerminal);
    let shown = layout(&harness);
    assert!(!shown.leaf(&terminal).expect("the group").collapsed);
    assert!(dock_open(&harness) && harness.has("panel-terminal"));

    // Hidden, as in Wide: it is put back and shown.
    send(&mut harness, Msg::Select(id(presets::WIDE)));
    assert!(!layout(&harness).visible().contains(&PanelId::Terminal));
    run(&mut harness, CommandId::ToggleTerminal);
    assert!(showing(&harness, PanelId::Terminal));
    assert!(dock_open(&harness) && harness.has("panel-terminal"));
}

// Edit mode.

#[test]
fn edit_mode_starts_from_the_shortcut_and_ends_with_done() {
    let (mut harness, _) = open();
    harness.press(Key::Command('l'), PRIMARY_SHIFT);
    assert!(editing(&harness), "Mod+Shift+L starts editing");
    assert_eq!(status(&harness).as_deref(), Some(copy::EDITING_ON));
    assert!(harness.has("layout-edit-bar"));
    harness.click("layout-done");
    assert!(!editing(&harness));
    assert!(!harness.has("layout-edit-bar"));
    assert_eq!(status(&harness).as_deref(), Some(copy::EDITING_OFF));
    assert_eq!(active_id(&harness), presets::CODE, "looking is not an edit");

    // The command is what the palette runs too.
    run(&mut harness, CommandId::EditLayout);
    assert!(editing(&harness));
}

#[test]
fn escape_leaves_edit_mode_wherever_the_keyboard_focus_is() {
    let (mut harness, _) = open();
    harness.click("layout-menu-trigger");
    harness.click("layout-menu-edit");
    assert!(editing(&harness));
    // The menu gave focus back to its button, in the bar above the panels.
    assert_eq!(harness.focused().as_deref(), Some("layout-menu-button"));
    press(&mut harness, Key::Escape);
    assert!(!editing(&harness));
}

#[test]
fn escape_during_a_drag_cancels_the_drag_and_stays_in_edit_mode() {
    let (mut harness, presets) = open();
    send(&mut harness, Msg::Edit(true));
    harness.drag_start("tab-files");
    harness.drag_to("tab-chat");
    assert_eq!(dragging(&harness), Some(PanelId::Files));
    press(&mut harness, Key::Escape);
    assert_eq!(dragging(&harness), None, "the drag is over");
    assert!(editing(&harness), "and Escape did not also end the editing");
    harness.drag_end();
    assert_eq!(layout(&harness), presets::code_layout(), "nothing moved");
    assert!(presets.saved().is_empty(), "nothing is there");
}

#[test]
fn a_tab_drags_only_in_edit_mode_and_only_past_the_threshold() {
    let (mut harness, presets) = open();
    harness.drag_start("tab-summary");
    assert_eq!(
        dragging(&harness),
        None,
        "a tab stays put outside edit mode"
    );
    harness.drag_end();

    send(&mut harness, Msg::Edit(true));
    let (x, y) = harness.center("tab-summary");
    harness.move_pointer(x, y);
    harness.runtime().pointer_down(x, y);
    harness.move_pointer(x - limits::DRAG_THRESHOLD / 2.0, y);
    assert_eq!(dragging(&harness), None, "two points is still a press");
    // Still left of the tab's middle: the slot it is already in.
    let far = x - limits::DRAG_THRESHOLD * 3.0;
    harness.move_pointer(far, y);
    assert_eq!(dragging(&harness), Some(PanelId::Summary));
    harness.runtime().pointer_up(far, y);
    harness.settle();
    assert_eq!(dragging(&harness), None);
    assert_eq!(layout(&harness).visible(), presets::code_layout().visible());
    assert_eq!(active_id(&harness), presets::CODE, "it went nowhere new");
    assert!(presets.saved().is_empty(), "nothing is there");
}

#[test]
fn pressing_the_empty_part_of_a_tab_bar_drags_the_panel_on_show() {
    let (mut harness, _) = open();
    send(&mut harness, Msg::Edit(true));
    // Chat's bar has one tab at its start and its buttons at its end.
    let [left, top, width, height] = harness.rect("tabs-code-1").expect("chat's tab bar");
    let (x, y) = (left + width / 2.0, top + height / 2.0);
    harness.move_pointer(x, y);
    harness.runtime().pointer_down(x, y);
    let (to_x, to_y) = (x + 40.0, y + 40.0);
    harness.move_pointer(to_x, to_y);
    let dragged = dragging(&harness);
    harness.runtime().pointer_up(to_x, to_y);
    harness.settle();
    assert_eq!(dragged, Some(PanelId::Chat));
}

#[test]
fn a_panel_dropped_on_a_collapsed_group_joins_it_and_opens_it() {
    let (mut harness, _) = open();
    send(&mut harness, Msg::Edit(true));
    let terminal = group_of(&harness, PanelId::Terminal);
    let collapse = Msg::Collapse {
        leaf: terminal.clone(),
        collapsed: true,
    };
    send(&mut harness, collapse);
    harness.drag_start("tab-files");
    harness.drag_to("tab-terminal");
    harness.drag_end();
    let moved = layout(&harness);
    let group = moved.leaf(&terminal).expect("the terminal's group");
    assert!(
        group.panels.contains(&PanelId::Files) && !group.collapsed,
        "{group:?}"
    );
    assert_eq!(status(&harness), Some(copy::moved(copy::FILES)));
}

#[test]
fn edit_mode_gives_every_group_a_tab_bar_a_hide_button_and_a_collapse_button() {
    let (mut harness, _) = open();
    for key in ["tab-pr", "tab-terminal", "collapse-code-3", "hide-changes"] {
        assert!(!harness.has(key), "{key} belongs to edit mode");
    }
    send(&mut harness, Msg::Edit(true));
    // The pull request bar shows its tab bar above its row.
    let strip = harness.rect("leaf-code-2").expect("the pull request bar");
    let tall = limits::STRIP_HEIGHT + limits::TAB_BAR;
    assert!((strip[3] - tall).abs() < 1.0, "{strip:?}");
    assert!(harness.has("tab-pr") && harness.has("tab-terminal"));
    let hide = name_of(&harness, "hide-changes");
    assert_eq!(hide, Some(copy::hide(copy::CHANGES)));
    let collapse = name_of(&harness, "collapse-code-3");
    assert_eq!(collapse.as_deref(), Some(copy::COLLAPSE));

    harness.click("collapse-code-3");
    assert!(layout(&harness).leaf("code-3").expect("it").collapsed);
    assert!(
        !harness.has("panel-changes"),
        "a collapsed group has no body"
    );
    let expand = name_of(&harness, "collapse-code-3");
    assert_eq!(expand.as_deref(), Some(copy::EXPAND));
    // A press on a tab of a collapsed group expands it to that panel; a
    // press that does not travel is not a drag.
    harness.click("tab-files");
    assert!(!layout(&harness).leaf("code-3").expect("it").collapsed);
    assert!(showing(&harness, PanelId::Files) && harness.has("panel-files"));

    harness.click("hide-files");
    assert!(!layout(&harness).visible().contains(&PanelId::Files));
    assert_eq!(status(&harness), Some(copy::hidden(copy::FILES)));
}

#[test]
fn a_group_of_two_always_has_tabs_and_the_last_panel_cannot_be_hidden() {
    let presets = Presets::default();
    presets.put(&custom("custom-chat", "Chat only", chat_only()));
    let mut harness = open_with(&presets, true);
    assert!(!harness.has("tab-terminal"), "alone, the dock has no tab");
    let step = Move::NextGroup;
    let panel = PanelId::Checks;
    send(&mut harness, Msg::Move { panel, step });
    assert!(harness.has("tab-terminal") && harness.has("tab-checks"));

    // The Menu key on a tab opens the same menu a right-click does.
    harness.click("tab-terminal");
    press(&mut harness, Key::ContextMenu);
    assert!(harness.state().overlays.is_open(CONTEXT_MENU_KEY));
    let hide = name_of(&harness, &format!("{CONTEXT_MENU_KEY}-hide"));
    assert_eq!(hide, Some(copy::hide(copy::TERMINAL)));
    press(&mut harness, Key::Escape);
    assert_eq!(harness.focused().as_deref(), Some("tab-terminal"));

    // With one panel left there is nothing to hide it with.
    send(&mut harness, Msg::Select(id("custom-chat")));
    assert!(
        !harness.has("tab-chat"),
        "alone, chat has no tab to open a menu from"
    );
    send(&mut harness, Msg::Hide(PanelId::Chat));
    assert_eq!(layout(&harness).visible(), [PanelId::Chat]);
    send(&mut harness, Msg::Edit(true));
    assert!(!harness.has("hide-chat"));
}

#[test]
fn the_edit_bar_adds_hidden_panels_without_showing_them_and_reverts_to_where_editing_began() {
    let (mut harness, presets) = open();
    send(&mut harness, Msg::Edit(true));
    assert!(
        has_state(&harness, "layout-revert", "disabled"),
        "nothing to go back to yet"
    );
    harness.click("add-panel-trigger");
    harness.click("add-panel-timeline");
    let added = layout(&harness);
    let host = added
        .leaf_of(PanelId::Timeline)
        .expect("timeline is visible");
    assert!(host.panels.contains(&PanelId::Summary), "{host:?}");
    assert_eq!(
        host.active_panel(),
        Some(PanelId::Changes),
        "the tab on show stays"
    );
    assert_eq!(status(&harness), Some(copy::shown(copy::TIMELINE)));
    for panel in [
        PanelId::Todos,
        PanelId::Checkpoints,
        PanelId::Processes,
        PanelId::Context,
    ] {
        send(&mut harness, Msg::Add(panel));
    }
    assert!(!harness.has("add-panel-trigger"), "nothing is left to add");

    harness.click("layout-revert");
    assert_eq!(layout(&harness), presets::code_layout());
    let stored = wire::read(&presets.saved()[0].layout_json).layout;
    assert_eq!(stored, presets::code_layout(), "the revert is saved too");
    assert!(harness.has("add-panel-trigger"));
    assert!(has_state(&harness, "layout-revert", "disabled"));
}

#[test]
fn choosing_another_preset_while_editing_moves_what_revert_goes_back_to() {
    let (mut harness, _) = open();
    send(&mut harness, Msg::Edit(true));
    send(&mut harness, Msg::Hide(PanelId::Terminal));
    send(&mut harness, Msg::Select(id(presets::WIDE)));
    assert!(
        editing(&harness),
        "choosing a preset does not end the editing"
    );
    let wide = layout(&harness);
    assert!(has_state(&harness, "layout-revert", "disabled"));
    send(&mut harness, Msg::Revert);
    assert_eq!(layout(&harness), wide, "not back to Code as it was");
    assert_eq!(active_id(&harness), presets::WIDE);
}

// Split handles.

#[test]
fn a_handle_goes_to_its_limits_with_home_and_end_and_back_to_even_on_a_double_press() {
    let (mut harness, _) = open();
    send(&mut harness, Msg::Edit(true));
    harness.focus_by_role("separator", copy::RESIZE_COLUMNS);
    press(&mut harness, Key::Home);
    let narrow = root_ratio(&layout(&harness));
    assert!((limits::MIN_RATIO..0.62).contains(&narrow), "{narrow}");
    let chat = harness.rect("leaf-code-1").expect("chat's group");
    assert!(
        (chat[2] - limits::CHAT_MIN_WIDTH).abs() < 2.0,
        "chat is as narrow as it may get: {chat:?}"
    );
    press(&mut harness, Key::Home);
    let again = root_ratio(&layout(&harness));
    assert!((again - narrow).abs() < 1e-9, "already at the limit");

    press(&mut harness, Key::End);
    let wide = root_ratio(&layout(&harness));
    assert!(wide > 0.62 && wide <= 1.0 - limits::MIN_RATIO, "{wide}");
    let side = harness.rect("leaf-code-3").expect("the inspector");
    assert!(
        (side[2] - limits::PANEL_MIN_WIDTH).abs() < 2.0,
        "the side column is as narrow as it may get: {side:?}"
    );

    let (x, y) = harness.center("split-code-7-handle");
    harness.move_pointer(x, y);
    for _ in 0..2 {
        let runtime = harness.runtime();
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(DOUBLE_PRESS_GAP);
    }
    harness.settle();
    let even = root_ratio(&layout(&harness));
    assert!((even - limits::EVEN_RATIO).abs() < 1e-9, "{even}");
}

#[test]
fn a_row_handle_moves_with_up_and_down_and_fixed_groups_have_no_handle() {
    let (mut harness, _) = open();
    send(&mut harness, Msg::Edit(true));
    let rows = name_of(&harness, "split-code-5-handle");
    assert_eq!(rows.as_deref(), Some(copy::RESIZE_ROWS));
    assert!(
        !harness.has("split-code-6-handle"),
        "the pull request bar keeps its height"
    );
    let ratio = |harness: &Harness| {
        let shown = layout(harness);
        ratio_of(&shown, "code-5").expect("the split is still there")
    };
    harness.focus_by_role("separator", copy::RESIZE_ROWS);
    press(&mut harness, Key::Down);
    assert!((ratio(&harness) - 0.6).abs() < 1e-9, "{}", ratio(&harness));
    press(&mut harness, Key::Up);
    assert!((ratio(&harness) - 0.58).abs() < 1e-9, "{}", ratio(&harness));
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    harness.press(Key::Down, shift);
    assert!((ratio(&harness) - 0.68).abs() < 1e-9, "{}", ratio(&harness));

    // A collapsed group is as tall as its bar: no handle beside it either.
    let terminal = group_of(&harness, PanelId::Terminal);
    let collapse = Msg::Collapse {
        leaf: terminal,
        collapsed: true,
    };
    send(&mut harness, collapse);
    assert!(!harness.has("split-code-5-handle"));
}

#[test]
fn dragging_a_handle_resizes_the_split_in_edit_mode_only() {
    let (mut harness, presets) = open();
    harness.drag_start("split-code-7-handle");
    harness.drag_end();
    let untouched = root_ratio(&layout(&harness));
    assert!(
        (untouched - 0.62).abs() < 1e-9,
        "the divider is only a line"
    );
    assert_eq!(active_id(&harness), presets::CODE);

    send(&mut harness, Msg::Edit(true));
    let before = harness.rect("leaf-code-1").expect("chat's group")[2];
    harness.drag_start("split-code-7-handle");
    harness.drag_end();
    let dragged = root_ratio(&layout(&harness));
    assert!(
        dragged > 0.62 && dragged <= 1.0 - limits::MIN_RATIO,
        "{dragged}"
    );
    let after = harness.rect("leaf-code-1").expect("chat's group")[2];
    assert!(after > before, "chat is wider: {before} to {after}");
    let stored = wire::read(&presets.saved()[0].layout_json).layout;
    assert_eq!(stored, layout(&harness), "and the new size is saved");
}

// Tabs.

#[test]
fn arrow_keys_wrap_round_a_tab_bar_and_home_and_end_jump_to_its_ends() {
    let (mut harness, presets) = open();
    harness.click("tab-summary");
    press(&mut harness, Key::Left);
    assert!(
        showing(&harness, PanelId::Checks),
        "left of the first is the last"
    );
    assert_eq!(harness.focused().as_deref(), Some("tab-checks"));
    press(&mut harness, Key::Right);
    assert!(
        showing(&harness, PanelId::Summary),
        "right of the last is the first"
    );
    press(&mut harness, Key::End);
    assert!(showing(&harness, PanelId::Checks));
    assert_eq!(harness.focused().as_deref(), Some("tab-checks"));
    press(&mut harness, Key::Home);
    assert!(showing(&harness, PanelId::Summary));
    assert!(has_state(&harness, "tab-summary", "selected"));
    assert!(!has_state(&harness, "tab-checks", "selected"));
    assert_eq!(active_id(&harness), presets::CODE, "none of it is an edit");
    assert!(presets.saved().is_empty(), "nothing is there");
}

#[test]
fn tab_badges_count_tasks_changed_files_and_what_is_running() {
    let presets = Presets::default();
    let daemon = presets.daemon();
    daemon.update_inventory(|inventory| {
        let workspace = &mut inventory.workspaces[0];
        workspace.open_tasks = 5;
        workspace.blocked_tasks = 2;
    });
    let mut harness = Harness::builder()
        .daemon(daemon)
        .route(first_workspace())
        .start();
    let badged = |title: &str, badge: &str| Some(copy::tab_with_badge(title, badge));
    assert_eq!(
        name_of(&harness, "tab-summary"),
        badged(copy::SUMMARY, "2"),
        "blocked tasks come before open ones"
    );
    assert_eq!(
        name_of(&harness, "tab-checks"),
        badged(copy::CHECKS, "2"),
        "two agent sessions"
    );
    assert_eq!(name_of(&harness, "tab-files").as_deref(), Some(copy::FILES));
    assert!(harness.has("badge-changes") && !harness.has("badge-files"));

    // The daemon's next reading changes them.
    harness.daemon.update_inventory(|inventory| {
        let workspace = &mut inventory.workspaces[0];
        workspace.blocked_tasks = 0;
        workspace.run_running = true;
        workspace.changed_files = 0;
    });
    harness.dispatch(crate::update::Msg::Refresh);
    assert_eq!(name_of(&harness, "tab-summary"), badged(copy::SUMMARY, "5"));
    assert_eq!(
        name_of(&harness, "tab-checks"),
        badged(copy::CHECKS, copy::RUNNING),
        "the run script outranks the sessions"
    );
    assert_eq!(
        name_of(&harness, "tab-changes").as_deref(),
        Some(copy::CHANGES),
        "nothing changed, nothing to count"
    );
    assert!(!harness.has("badge-changes"));
}

// The pane without focus, and a small window.

#[test]
fn a_pane_without_focus_draws_the_whole_layout_when_it_has_no_chat() {
    let presets = Presets::default();
    let mut bare = presets::code_layout();
    assert!(bare.remove_panel(PanelId::Chat));
    presets.put(&custom("custom-bare", "No chat", bare));
    let mut harness = open_with(&presets, true);
    send(&mut harness, Msg::Select(id("custom-bare")));
    harness.change(|app| {
        let (name, direction) = (fixtures::SECOND_WORKSPACE.to_owned(), SplitDirection::Right);
        workspace::update(app, workspace::Msg::OpenInSplit { name, direction });
    });
    let tree = harness.tree();
    let pane = tree
        .find("pane-workbench-1")
        .expect("the pane without focus");
    assert!(pane.find("panel-chat").is_none());
    assert!(
        pane.find("tab-changes").is_some(),
        "with no chat column to fall back to, all of it shows"
    );
}

#[test]
fn a_narrow_window_keeps_every_group_open() {
    let (mut harness, presets) = open();
    harness.resize(900.0, 600.0);
    let shown = layout(&harness);
    assert!(shown.leaves().iter().all(|leaf| !leaf.collapsed));
    assert_eq!(shown, presets::code_layout(), "the layout is not touched");
    for key in ["panel-chat", "panel-changes", "panel-terminal"] {
        assert!(harness.has(key), "{key} is still drawn");
    }
    assert!(presets.saved().is_empty(), "nothing is there");
}
