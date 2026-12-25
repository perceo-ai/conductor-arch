//! The layout model: every operation keeps the tree valid, and the stored
//! form round-trips with Electron's.

use super::drop::{self, LeafRect, Rect};
use super::limits::{self, MIN_RATIO};
use super::ops::Move;
use super::presets::{self, Preset};
use super::sizing::{self, Share};
use super::tree::{Direction, Display, Layout, Leaf, Node};
use super::wire;
use super::{Drop, Edge, PanelId, Place};

/// Everything wrong with `layout`; empty for a valid tree.
fn problems(layout: &Layout) -> Vec<String> {
    let mut found = Vec::new();
    let mut ids = Vec::new();
    layout.root.ids(&mut ids);
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() != ids.len() {
        found.push(format!("node ids repeat: {ids:?}"));
    }
    let panels = layout.visible();
    let mut unique = panels.clone();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() != panels.len() {
        found.push(format!("a panel is in the tree twice: {panels:?}"));
    }
    let leaves = layout.leaves();
    for leaf in &leaves {
        if leaf.panels.is_empty() {
            found.push(format!("leaf {} is empty", leaf.id));
        }
        if leaf.active >= leaf.panels.len() {
            found.push(format!("leaf {} shows tab {}", leaf.id, leaf.active));
        }
    }
    if leaves.iter().all(|leaf| leaf.collapsed) {
        found.push("no leaf is open".to_owned());
    }
    ratios(&layout.root, &mut found);
    found
}

fn ratios(node: &Node, found: &mut Vec<String>) {
    if let Node::Split(split) = node {
        if !(MIN_RATIO..=1.0 - MIN_RATIO).contains(&split.ratio) {
            found.push(format!("split {} has ratio {}", split.id, split.ratio));
        }
        ratios(&split.first, found);
        ratios(&split.second, found);
    }
}

fn assert_valid(layout: &Layout, after: &str) {
    let found = problems(layout);
    assert!(found.is_empty(), "after {after}: {found:#?}\n{layout:#?}");
}

fn code() -> Layout {
    presets::code_layout()
}

fn leaf_of(layout: &Layout, panel: PanelId) -> String {
    layout.leaf_of(panel).expect("the panel is visible").id.clone()
}

fn tab(layout: &Layout, panel: PanelId, index: usize) -> Drop {
    Drop { leaf: leaf_of(layout, panel), place: Place::Tab(index) }
}

fn edge(layout: &Layout, panel: PanelId, edge: Edge) -> Drop {
    Drop { leaf: leaf_of(layout, panel), place: Place::Edge(edge) }
}

#[test]
fn the_built_in_layouts_are_valid_and_stable() {
    let builtins = presets::builtins();
    let names: Vec<&str> = builtins.iter().map(|preset| preset.id.0.as_str()).collect();
    assert_eq!(names, ["code", "wide", "review", "watch"]);
    for preset in &builtins {
        assert!(preset.builtin);
        assert_valid(&preset.layout, &preset.name);
    }
    assert_eq!(presets::builtins(), builtins, "the same tree every time, ids included");
    let code = code();
    assert_eq!(code.visible().len(), 7);
    assert_eq!(code.leaf_of(PanelId::Changes).and_then(Leaf::active_panel), Some(PanelId::Changes));
    assert_eq!(code.leaf_of(PanelId::Pr).map(|leaf| leaf.display), Some(Display::Compact));
}

#[test]
fn hiding_a_panel_prunes_its_leaf_and_never_empties_the_tree() {
    let mut layout = code();
    assert!(layout.remove_panel(PanelId::Terminal));
    assert_valid(&layout, "hide terminal");
    assert!(!layout.visible().contains(&PanelId::Terminal));
    assert_eq!(layout.leaves().len(), 3, "the terminal's leaf went with it");
    assert!(!layout.remove_panel(PanelId::Terminal), "hiding twice changes nothing");

    // The showing tab stays in range when a tab before it goes.
    assert!(layout.remove_panel(PanelId::Checks));
    assert!(layout.remove_panel(PanelId::Changes));
    assert_valid(&layout, "hide the showing tab");

    let mut layout = code();
    for panel in PanelId::ALL {
        layout.remove_panel(panel);
        assert_valid(&layout, "hide everything");
    }
    assert_eq!(layout.visible().len(), 1, "the last panel cannot be hidden");
    assert!(!layout.can_hide(layout.visible()[0]));
}

#[test]
fn hiding_the_only_open_leaf_opens_another() {
    let mut layout = presets::builtins().remove(1).layout;
    let inspector = leaf_of(&layout, PanelId::Files);
    assert!(layout.set_collapsed(&inspector, true));
    assert!(layout.remove_panel(PanelId::Chat));
    assert_valid(&layout, "hide the open leaf's only panel");
}

#[test]
fn showing_a_panel_joins_the_fullest_tab_group_and_leaves_its_tab_alone() {
    let mut layout = code();
    assert!(layout.add_panel(PanelId::Todos, None));
    assert_valid(&layout, "show todos");
    let host = layout.leaf_of(PanelId::Todos).expect("todos is visible");
    assert!(host.panels.contains(&PanelId::Summary), "not the chat column: {host:?}");
    assert_eq!(host.active_panel(), Some(PanelId::Changes));
    assert!(!layout.add_panel(PanelId::Todos, None), "already visible");

    // A collapsed host is opened, or the panel would be visible nowhere.
    let mut layout = code();
    let host = leaf_of(&layout, PanelId::Summary);
    layout.set_collapsed(&host, true);
    assert!(layout.add_panel(PanelId::Timeline, None));
    assert!(!layout.leaf(&host).expect("the host").collapsed);
    assert!(!layout.add_panel(PanelId::Context, Some("no-such-leaf")));
}

#[test]
fn activating_selects_the_tab_shows_a_hidden_panel_and_opens_its_leaf() {
    let mut layout = code();
    assert!(layout.activate_panel(PanelId::Files));
    assert_eq!(layout.leaf_of(PanelId::Files).and_then(Leaf::active_panel), Some(PanelId::Files));
    assert!(!layout.activate_panel(PanelId::Files), "already showing");
    assert!(layout.activate_panel(PanelId::Processes), "a hidden panel is shown");
    assert_eq!(layout.leaf_of(PanelId::Processes).and_then(Leaf::active_panel), Some(PanelId::Processes));
    let terminal = leaf_of(&layout, PanelId::Terminal);
    layout.set_collapsed(&terminal, true);
    assert!(layout.activate_panel(PanelId::Terminal));
    assert!(!layout.leaf(&terminal).expect("the terminal").collapsed);
    assert_valid(&layout, "activate");
}

#[test]
fn the_last_open_leaf_cannot_be_collapsed() {
    let mut layout = code();
    let ids: Vec<String> = layout.leaves().iter().map(|leaf| leaf.id.clone()).collect();
    let collapsed: Vec<bool> = ids.iter().map(|id| layout.set_collapsed(id, true)).collect();
    assert_eq!(collapsed, [true, true, true, false]);
    assert_valid(&layout, "collapse everything");
    assert!(!layout.set_collapsed("no-such-leaf", true));
    assert!(layout.set_collapsed(&ids[0], false));
}

#[test]
fn ratios_are_clamped_and_rounded() {
    let mut layout = code();
    let Node::Split(root) = &layout.root else { panic!("the root is a split") };
    let id = root.id.clone();
    let ratio = |layout: &Layout| match &layout.root {
        Node::Split(split) => split.ratio,
        Node::Leaf(_) => 0.0,
    };
    assert!(layout.set_ratio(&id, 0.02));
    assert!((ratio(&layout) - 0.1).abs() < f64::EPSILON);
    assert!(layout.set_ratio(&id, 7.0));
    assert!((ratio(&layout) - 0.9).abs() < f64::EPSILON);
    assert!(layout.set_ratio(&id, f64::from(0.64_f32)));
    assert!((ratio(&layout) - 0.64).abs() < f64::EPSILON, "{}", ratio(&layout));
    assert!(!layout.set_ratio(&id, 0.64), "the same ratio is no change");
    assert!(!layout.set_ratio("no-such-split", 0.5));
    assert!(layout.set_ratio(&id, f64::NAN));
    assert_valid(&layout, "set ratio");
}

#[test]
fn dropping_on_tabs_moves_a_panel_between_and_within_groups() {
    let mut layout = code();
    // Reorder inside its own group: files to the end.
    assert!(layout.apply_drop(&tab(&layout, PanelId::Files, 3), PanelId::Files));
    let group = layout.leaf_of(PanelId::Files).expect("files");
    assert_eq!(group.panels, [PanelId::Summary, PanelId::Changes, PanelId::Checks, PanelId::Files]);
    assert_eq!(group.active_panel(), Some(PanelId::Files));
    // Dropping it where it already is changes nothing.
    assert!(!layout.apply_drop(&tab(&layout, PanelId::Files, 3), PanelId::Files));

    // Into another group; the terminal's own leaf is pruned.
    assert!(layout.apply_drop(&tab(&layout, PanelId::Chat, 0), PanelId::Terminal));
    assert_valid(&layout, "move terminal into chat");
    let chat = layout.leaf_of(PanelId::Chat).expect("chat");
    assert_eq!(chat.panels, [PanelId::Terminal, PanelId::Chat]);
    assert_eq!(layout.leaves().len(), 3);

    // Onto a collapsed group: it opens.
    let side = leaf_of(&layout, PanelId::Summary);
    layout.set_collapsed(&side, true);
    assert!(layout.apply_drop(&tab(&layout, PanelId::Summary, 99), PanelId::Terminal));
    assert!(!layout.leaf(&side).expect("the group").collapsed);
    assert_valid(&layout, "drop on a collapsed group");

    // A hidden panel can be dropped in too.
    assert!(layout.apply_drop(&tab(&layout, PanelId::Chat, 1), PanelId::Context));
    assert_valid(&layout, "drop a hidden panel");
    let gone = Drop { leaf: "no-such-leaf".to_owned(), place: Place::Tab(0) };
    assert!(!layout.apply_drop(&gone, PanelId::Chat));
}

#[test]
fn dropping_on_an_edge_splits_the_leaf() {
    for (side, direction, first) in [
        (Edge::Left, Direction::Row, true),
        (Edge::Right, Direction::Row, false),
        (Edge::Top, Direction::Column, true),
        (Edge::Bottom, Direction::Column, false),
    ] {
        let mut layout = code();
        assert!(layout.apply_drop(&edge(&layout, PanelId::Chat, side), PanelId::Files));
        assert_valid(&layout, "split");
        assert_eq!(layout.leaves().len(), 5);
        let Node::Split(root) = &layout.root else { panic!("root") };
        let Node::Split(made) = &root.first else { panic!("chat's leaf became a split") };
        assert_eq!(made.direction, direction);
        assert!((made.ratio - 0.5).abs() < f64::EPSILON);
        let moved = if first { &made.first } else { &made.second };
        assert_eq!(moved.leaves()[0].panels, [PanelId::Files]);
    }
    // A strip keeps its compact look in its new leaf.
    let mut layout = code();
    layout.apply_drop(&tab(&layout, PanelId::Chat, 1), PanelId::Pr);
    layout.apply_drop(&edge(&layout, PanelId::Summary, Edge::Top), PanelId::Pr);
    assert_eq!(layout.leaf_of(PanelId::Pr).map(|leaf| leaf.display), Some(Display::Compact));
    // A panel alone in a leaf cannot split away from itself.
    let mut layout = code();
    assert!(!layout.apply_drop(&edge(&layout, PanelId::Chat, Edge::Left), PanelId::Chat));
    assert_eq!(layout, code());
}

#[test]
fn every_keyboard_move_lands_where_a_drag_could() {
    let layout = code();
    assert_eq!(layout.keyboard_drop(PanelId::Summary, Move::Earlier), None);
    assert_eq!(layout.keyboard_drop(PanelId::Checks, Move::Later), None);
    assert_eq!(layout.keyboard_drop(PanelId::Chat, Move::PreviousGroup), None);
    assert_eq!(layout.keyboard_drop(PanelId::Terminal, Move::NextGroup), None);
    assert_eq!(layout.keyboard_drop(PanelId::Chat, Move::Split(Edge::Left)), None);
    assert_eq!(layout.keyboard_drop(PanelId::Todos, Move::Later), None, "a hidden panel");

    let mut moved = layout.clone();
    let later = moved.keyboard_drop(PanelId::Summary, Move::Later).expect("room to the right");
    assert!(moved.apply_drop(&later, PanelId::Summary));
    assert_eq!(moved.leaf_of(PanelId::Summary).expect("summary").panels[1], PanelId::Summary);
    let earlier = moved.keyboard_drop(PanelId::Summary, Move::Earlier).expect("room to the left");
    assert!(moved.apply_drop(&earlier, PanelId::Summary));
    // A moved panel is the one on show; the layout had Changes there.
    assert!(moved.activate_panel(PanelId::Changes));
    assert_eq!(moved, layout, "left undoes right");

    let mut moved = layout.clone();
    let next = moved.keyboard_drop(PanelId::Files, Move::NextGroup).expect("a group after");
    assert!(moved.apply_drop(&next, PanelId::Files));
    assert_eq!(moved.leaf_of(PanelId::Files).expect("files").panels, [PanelId::Terminal, PanelId::Files]);
    assert_valid(&moved, "move to the next group");

    for side in Edge::ALL {
        let mut moved = layout.clone();
        let split = moved.keyboard_drop(PanelId::Files, Move::Split(side)).expect("a group of four");
        assert!(moved.apply_drop(&split, PanelId::Files));
        assert_valid(&moved, "split by keyboard");
        assert_eq!(moved.leaf_of(PanelId::Files).expect("files").panels, [PanelId::Files]);
    }
}

#[test]
fn a_long_run_of_mixed_edits_keeps_the_tree_valid() {
    // A fixed pseudo-random walk over every operation.
    let mut layout = code();
    let mut seed = 0x2545_f491_u64;
    let mut next = |bound: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(seed >> 33).expect("fits") % bound
    };
    for step in 0..2_000 {
        let panel = PanelId::ALL[next(12)];
        let leaves: Vec<String> = layout.leaves().iter().map(|leaf| leaf.id.clone()).collect();
        let leaf = leaves[next(leaves.len())].clone();
        match next(7) {
            0 => drop(layout.remove_panel(panel)),
            1 => drop(layout.add_panel(panel, None)),
            2 => drop(layout.activate_panel(panel)),
            3 => drop(layout.set_collapsed(&leaf, next(2) == 0)),
            4 => drop(layout.apply_drop(&Drop { leaf, place: Place::Tab(next(5)) }, panel)),
            5 => drop(layout.apply_drop(&Drop { leaf, place: Place::Edge(Edge::ALL[next(4)]) }, panel)),
            _ => {
                let mut ids = Vec::new();
                layout.root.ids(&mut ids);
                let id = ids[next(ids.len())].to_owned();
                #[allow(clippy::cast_precision_loss)]
                layout.set_ratio(&id, next(120) as f64 / 100.0);
            }
        }
        assert_valid(&layout, &format!("step {step}"));
        let stored = wire::write(&layout);
        let loaded = wire::read(&stored);
        assert!(!loaded.replaced);
        assert_eq!(loaded.layout, layout, "step {step} survives storage");
    }
}

/// What Electron's `JSON.stringify` writes for its Code layout, ids and all.
const ELECTRON_CODE: &str = concat!(
    r#"{"version":2,"root":{"type":"split","id":"n7-12","direction":"row","children":["#,
    r#"{"type":"leaf","id":"n1-12","panels":["chat"],"active":0,"display":"tabs","collapsed":false},"#,
    r#"{"type":"split","id":"n6-12","direction":"column","children":["#,
    r#"{"type":"leaf","id":"n2-12","panels":["pr"],"active":0,"display":"compact","collapsed":false},"#,
    r#"{"type":"split","id":"n5-12","direction":"column","children":["#,
    r#"{"type":"leaf","id":"n3-12","panels":["summary","files","changes","checks"],"active":2,"display":"tabs","collapsed":false},"#,
    r#"{"type":"leaf","id":"n4-12","panels":["terminal"],"active":0,"display":"compact","collapsed":true}"#,
    r#"],"ratio":0.58}],"ratio":0.1}],"ratio":0.6180000000000001}}"#,
);

#[test]
fn a_layout_electron_saved_loads_unchanged_and_writes_back_the_same_text() {
    let loaded = wire::read(ELECTRON_CODE);
    assert!(!loaded.replaced);
    assert_valid(&loaded.layout, "load");
    assert_eq!(wire::write(&loaded.layout), ELECTRON_CODE);
    assert_eq!(loaded.layout.visible(), code().visible());
    assert!(loaded.layout.leaf_of(PanelId::Terminal).expect("terminal").collapsed);
    assert_eq!(
        wire::write_hidden(&loaded.layout),
        r#"["todos","checkpoints","processes","timeline","context"]"#
    );
}

#[test]
fn what_this_app_writes_is_what_electron_reads() {
    // Electron accepts a node when every field below is present with this
    // type (`isNode` in desktop/src/lib/layout.ts); the order is its own.
    let stored = wire::write(&code());
    assert!(stored.starts_with(r#"{"version":2,"root":{"type":"split","id":"code-7","direction":"row","children":[{"type":"leaf","id":"code-1","panels":["chat"],"active":0,"display":"tabs","collapsed":false},"#), "{stored}");
    assert!(stored.ends_with(r#""ratio":0.58}],"ratio":0.1}],"ratio":0.62}}"#), "{stored}");
    let preset = Preset {
        id: crate::domain::LayoutPresetId("custom-1".to_owned()),
        name: "Mine".to_owned(),
        builtin: false,
        layout: code(),
    };
    let record = wire::to_record(&preset);
    assert!(!record.builtin);
    assert_eq!((record.created_at.as_str(), record.updated_at.as_str()), ("", ""));
    assert_eq!(record.layout_json, stored);
    assert_eq!(wire::from_record(&record), (preset, false));
}

#[test]
fn a_stored_layout_is_repaired_where_it_can_be() {
    let repaired = wire::read(concat!(
        r#"{"version":2,"root":{"type":"split","id":"a","direction":"row","ratio":4,"children":["#,
        r#"{"type":"leaf","id":"a","panels":["chat","plugin-panel","chat"],"active":9.0,"display":"tabs","collapsed":true},"#,
        r#"{"type":"split","id":"c","direction":"column","ratio":0.5,"children":["#,
        r#"{"type":"leaf","id":"d","panels":["chat","mystery"],"active":0,"display":"tabs","collapsed":false},"#,
        r#"{"type":"leaf","id":"e","panels":["files"],"active":-1,"display":"compact","collapsed":true}]}]}}"#,
    ));
    assert!(!repaired.replaced);
    assert_valid(&repaired.layout, "repair");
    assert_eq!(repaired.layout.visible(), [PanelId::Chat, PanelId::Files]);
    assert_eq!(repaired.layout.leaves().len(), 2, "the leaf left empty is gone");
    assert!(!repaired.layout.leaves()[0].collapsed, "the first leaf is opened");
}

#[test]
fn a_stored_layout_that_cannot_be_used_loads_as_code_and_says_so() {
    for stored in [
        "",
        "null",
        "not json",
        r#"{"version":1,"regions":{"left":{"panels":["chat"]}}}"#,
        r#"{"version":2,"root":{"type":"leaf","id":"a","panels":["mystery"],"active":0,"display":"tabs","collapsed":false}}"#,
        r#"{"version":2,"root":{"type":"leaf","id":"a","panels":["chat"],"active":0,"display":"tabs"}}"#,
        r#"{"version":2,"root":{"type":"split","id":"a","direction":"row","ratio":0.5,"children":[]}}"#,
        r#"{"version":2,"root":{"type":"leaf","id":"a","panels":["chat"],"active":0,"display":"wide","collapsed":false}}"#,
    ] {
        let loaded = wire::read(stored);
        assert!(loaded.replaced, "{stored}");
        assert_eq!(loaded.layout, code(), "{stored}");
    }
}

#[test]
fn presets_list_built_ins_first_then_saved_ones_by_name() {
    let custom = |id: &str, name: &str| Preset {
        id: crate::domain::LayoutPresetId(id.to_owned()),
        name: name.to_owned(),
        builtin: false,
        layout: code(),
    };
    let mut merged = presets::builtins();
    merged.reverse();
    merged.extend([custom("custom-2", "zebra"), custom("custom-9", "Alpha"), custom("custom-1", "alpha")]);
    presets::order(&mut merged);
    assert!(presets::is_builtin("Code") && !presets::is_builtin("custom-1"));
    let ids: Vec<&str> = merged.iter().map(|preset| preset.id.0.as_str()).collect();
    assert_eq!(ids, ["code", "wide", "review", "watch", "custom-1", "custom-9", "custom-2"]);
    assert_eq!(presets::free_name("Code (edited)", &["Code", "code (edited)"]), "Code (edited) 2");
    assert_eq!(presets::free_name("Mine", &["Code"]), "Mine");
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

fn measured() -> Vec<LeafRect> {
    vec![
        LeafRect {
            leaf: "left".to_owned(),
            rect: rect(0.0, 0.0, 400.0, 400.0),
            tab_bar: 36.0,
            tabs: vec![(0.0, 80.0), (80.0, 80.0)],
        },
        LeafRect {
            leaf: "strip".to_owned(),
            rect: rect(400.0, 0.0, 400.0, 100.0),
            tab_bar: 36.0,
            tabs: vec![(400.0, 80.0)],
        },
    ]
}

#[test]
fn a_pointer_resolves_to_a_tab_slot_the_centre_or_the_nearer_edge() {
    let leaves = measured();
    let at = |x, y| drop::resolve(&leaves, x, y).map(|drop| (drop.leaf, drop.place));
    let left = |place| Some(("left".to_owned(), place));
    assert_eq!(at(10.0, 10.0), left(Place::Tab(0)));
    assert_eq!(at(50.0, 10.0), left(Place::Tab(1)), "past the first tab's middle");
    assert_eq!(at(300.0, 10.0), left(Place::Tab(2)), "past every tab");
    assert_eq!(at(200.0, 218.0), left(Place::Tab(2)), "the centre joins the tabs");
    assert_eq!(at(20.0, 218.0), left(Place::Edge(Edge::Left)));
    assert_eq!(at(390.0, 218.0), left(Place::Edge(Edge::Right)));
    assert_eq!(at(200.0, 50.0), left(Place::Edge(Edge::Top)));
    assert_eq!(at(200.0, 395.0), left(Place::Edge(Edge::Bottom)));
    assert_eq!(at(20.0, 50.0), left(Place::Edge(Edge::Top)), "the nearer edge by share of the axis");
    // Too short to split top and bottom: only left, right or the tabs.
    assert_eq!(at(600.0, 40.0), Some(("strip".to_owned(), Place::Tab(1))));
    assert_eq!(at(410.0, 60.0), Some(("strip".to_owned(), Place::Edge(Edge::Left))));
    assert_eq!(at(900.0, 900.0), None);
}

#[test]
fn the_drop_preview_covers_what_the_panel_would_take() {
    let leaves = measured();
    let left = &leaves[0];
    assert_eq!(drop::preview(left, Place::Tab(1)), rect(0.0, 36.0, 400.0, 364.0));
    assert_eq!(drop::preview(left, Place::Edge(Edge::Right)), rect(200.0, 0.0, 200.0, 400.0));
    assert_eq!(drop::preview(left, Place::Edge(Edge::Bottom)), rect(0.0, 200.0, 400.0, 200.0));
    assert_eq!(drop::caret(left, Place::Tab(1), 10.0), Some(rect(80.0, 0.0, 2.0, 36.0)));
    assert_eq!(drop::caret(left, Place::Tab(2), 10.0), Some(rect(160.0, 0.0, 2.0, 36.0)));
    assert_eq!(drop::caret(left, Place::Tab(2), 200.0), None, "a drop on the body has no slot");
    assert_eq!(drop::caret(left, Place::Edge(Edge::Left), 10.0), None);
}

#[test]
fn a_subtree_needs_the_sum_along_its_axis_and_the_largest_across() {
    let layout = code();
    let Node::Split(root) = &layout.root else { panic!("root") };
    assert!((sizing::min_extent(&root.first, Direction::Row) - 360.0).abs() < f32::EPSILON);
    assert!((sizing::min_extent(&root.second, Direction::Row) - 220.0).abs() < f32::EPSILON);
    // Pull request bar + inspector + terminal, stacked.
    let stacked = limits::STRIP_HEIGHT + limits::PANEL_MIN_HEIGHT + limits::TERMINAL_MIN;
    assert!((sizing::min_extent(&root.second, Direction::Column) - stacked).abs() < f32::EPSILON);
    assert!((sizing::min_extent(&layout.root, Direction::Row) - 580.0).abs() < f32::EPSILON);

    let Node::Split(side) = &root.second else { panic!("side") };
    assert_eq!(
        sizing::shares(&side.first, &side.second, Direction::Column, false),
        (Share::Fixed(limits::STRIP_HEIGHT), Share::Rest),
        "the pull request bar is exactly its own height"
    );
    assert_eq!(sizing::shares(&root.first, &root.second, Direction::Row, false), (Share::Ratio, Share::Ratio));

    let mut folded = layout.clone();
    for panel in [PanelId::Pr, PanelId::Summary, PanelId::Terminal] {
        let id = leaf_of(&folded, panel);
        folded.set_collapsed(&id, true);
    }
    let Node::Split(root) = &folded.root else { panic!("root") };
    assert_eq!(sizing::shares(&root.first, &root.second, Direction::Row, false), (Share::Rest, Share::Fixed(36.0)));
    assert_eq!(sizing::shares(&root.first, &root.second, Direction::Row, true), (Share::Ratio, Share::Ratio));
}
