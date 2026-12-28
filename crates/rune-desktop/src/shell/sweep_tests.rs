//! The keyboard-only and accessibility-tree sweeps of the parity checklist
//! (`docs/rune/WP-30-CHECKLIST.md`, "Sweeps"): on every page, everything a
//! person can press has a role and a name, Tab reaches it, and the element
//! with the keyboard is always one that is on screen.

use std::collections::BTreeSet;

use rune::{Key, Mods};

use crate::state::Route;
use crate::testing::{Harness, Node, fixtures};

/// More presses than any page has stops, so a walk that never comes round
/// is a failure and not a hang.
const MOST_STOPS: usize = 600;

/// Groups a person enters with Tab and then walks with the arrow keys:
/// one element inside holds the keyboard for all of them.
const ARROW_KEY_GROUPS: [&str; 10] = [
    "list",
    "listbox",
    "radio-group",
    "tab-list",
    "tablist",
    "tree",
    "grid",
    "menu",
    "menubar",
    "toolbar",
];

fn open(route: Route) -> Harness {
    Harness::builder().route(route).start()
}

/// What a stop is called here: its key and its name. A key alone is not
/// enough, since every text field's inner element has the same one.
fn id(node: &Node) -> String {
    let key = node.key.as_deref().unwrap_or_default();
    let name = node.name.as_deref().unwrap_or_default();
    format!("{key} ({name})")
}

fn pressable(node: &Node) -> bool {
    node.can("click") && node.can("focus") && !node.has_state("disabled") && node.key.is_some()
}

/// What the keyboard must reach on a page.
#[derive(Default)]
struct Reach {
    /// What Tab stops on: everything pressable outside an arrow-key group.
    stops: BTreeSet<String>,
    /// Each arrow-key group with something to press in it, by name, with
    /// what is in it. Tab must land on one of them.
    groups: Vec<(String, BTreeSet<String>)>,
}

fn reach(node: &Node, found: &mut Reach) {
    if ARROW_KEY_GROUPS.contains(&node.role.as_str()) {
        let inside: BTreeSet<String> = node.walk().filter(|node| pressable(node)).map(id).collect();
        if !inside.is_empty() {
            found.groups.push((id(node), inside));
        }
        return;
    }
    if pressable(node) {
        found.stops.insert(id(node));
    }
    for child in &node.children {
        reach(child, found);
    }
}

/// Press Tab, with Shift to go back, and say where the keyboard went. It
/// must be on exactly one element, and one that is on screen.
fn step(app: &mut Harness, page: &str, back: bool) -> String {
    let mods = Mods {
        shift: back,
        ..Mods::NONE
    };
    app.press(Key::Tab, mods);
    let tree = app.tree();
    let focused: Vec<&Node> = tree
        .walk()
        .filter(|node| node.has_state("focused"))
        .collect();
    let [node] = focused.as_slice() else {
        let found: Vec<String> = focused.iter().map(|node| id(node)).collect();
        panic!(
            "{page}: after Tab the keyboard should be on one element; it is on {found:?} \
             (the app says {:?})",
            app.focused()
        );
    };
    let [_, _, width, height] = node.bounds;
    assert!(
        width > 0.0 && height > 0.0,
        "{page}: the keyboard is on {}, which has no size",
        id(node)
    );
    id(node)
}

/// Press Tab until focus comes back to where it started. Returns each stop
/// in order.
fn walk(app: &mut Harness, page: &str) -> Vec<String> {
    let mut stops: Vec<String> = Vec::new();
    for _ in 0..MOST_STOPS {
        let stop = step(app, page, false);
        if stops.first() == Some(&stop) {
            return stops;
        }
        stops.push(stop);
    }
    panic!("{page}: Tab never came back round: {stops:?}");
}

/// The whole sweep for one page.
fn sweep(page: &str, route: Route) {
    let mut app = open(route);
    app.dump_tree(&format!("sweep-{page}"));
    app.assert_accessible();

    let mut wanted = Reach::default();
    reach(&app.tree(), &mut wanted);
    let forward = walk(&mut app, page);
    let reached: BTreeSet<String> = forward.iter().cloned().collect();
    let missed: Vec<&String> = wanted.stops.difference(&reached).collect();
    assert!(missed.is_empty(), "{page}: Tab never reaches {missed:#?}");
    let shut: Vec<&String> = wanted
        .groups
        .iter()
        .filter(|(_, inside)| inside.is_disjoint(&reached))
        .map(|(group, _)| group)
        .collect();
    assert!(shut.is_empty(), "{page}: Tab never gets into {shut:#?}");

    // `walk` ends on the first stop again. Going back from there visits
    // the last stop first.
    let mut backward: Vec<String> = (0..forward.len())
        .map(|_| step(&mut app, page, true))
        .collect();
    backward.reverse();
    assert_eq!(forward, backward, "{page}: Shift+Tab is not Tab backwards");
    app.assert_accessible();
}

#[test]
fn the_dashboard_works_from_the_keyboard_alone() {
    sweep("dashboard", Route::Dashboard);
}

#[test]
fn attention_works_from_the_keyboard_alone() {
    sweep("attention", Route::Attention);
}

#[test]
fn history_works_from_the_keyboard_alone() {
    sweep("history", Route::History);
}

#[test]
fn settings_works_from_the_keyboard_alone() {
    sweep("settings", Route::Settings);
}

#[test]
fn achievements_works_from_the_keyboard_alone() {
    sweep("achievements", Route::Achievements);
}

#[test]
fn usage_works_from_the_keyboard_alone() {
    sweep("usage", Route::Usage);
}

#[test]
fn schedules_works_from_the_keyboard_alone() {
    sweep("schedules", Route::Schedules);
}

#[test]
fn a_workspace_works_from_the_keyboard_alone() {
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    sweep("workspace", Route::Workspace { name });
}

#[test]
fn an_archductor_works_from_the_keyboard_alone() {
    let id = fixtures::FIRST_ARCHDUCTOR;
    sweep("archductor", Route::Archductor { id });
}

/// The sidebar is one arrow-key group: rows, and the buttons on its
/// headings. Rows open as the keyboard reaches them, as in any source
/// list; the buttons must wait to be pressed.
#[test]
fn the_arrow_keys_walk_the_whole_sidebar_and_press_no_button() {
    let mut app = open(Route::Dashboard);
    let tree = app.tree();
    let list = tree.find("sidebar-list").expect("the sidebar list");
    let wanted: BTreeSet<String> = list
        .walk()
        .filter(|node| pressable(node))
        .filter_map(|node| node.key.clone())
        .collect();
    let first = list
        .walk()
        .find(|node| pressable(node))
        .and_then(|node| node.key.clone())
        .expect("something to press");

    app.focus(&first);
    let mut reached = BTreeSet::from([first]);
    for _ in 0..MOST_STOPS {
        app.press(Key::Down, Mods::NONE);
        let stop = app.focused().expect("the keyboard is somewhere");
        let tree = app.tree();
        let opened: Vec<String> = tree
            .walk()
            .filter(|node| matches!(node.role.as_str(), "menu" | "dialog" | "alert-dialog"))
            // A peek card is read-only and follows the keyboard on purpose.
            .filter(|node| {
                !node
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("peek-"))
            })
            .map(id)
            .collect();
        assert!(opened.is_empty(), "reaching {stop} opened {opened:?}");
        if !reached.insert(stop) {
            break;
        }
    }
    let missed: Vec<&String> = wanted.difference(&reached).collect();
    assert!(missed.is_empty(), "the arrow keys never reach {missed:#?}");
}
