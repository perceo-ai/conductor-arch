//! The gallery pages, rendered in dark and light, with their element trees.
//! The overlays' behaviour is tested in `ui/overlay/tests.rs`.

use rune::{Key, Mods};

use super::{Msg, Page, Toggle, update};
use crate::state::Route;
use crate::strings::gallery as copy;
use crate::testing::Harness;
use crate::theme::size;
use crate::ui::icons;

fn gallery(dark: bool, page: Page) -> Harness {
    let builder = Harness::builder().route(Route::Gallery);
    let builder = if dark { builder } else { builder.light() };
    let mut harness = builder.start();
    harness.change(|app| update(app, Msg::Show(page)));
    harness
}

fn page_name(page: Page) -> &'static str {
    match page {
        Page::Controls => "controls",
        Page::Overlays => "overlays",
        Page::Feedback => "feedback",
        Page::Icons => "icons",
        Page::FileIcons => "file-icons",
    }
}

#[test]
fn every_page_renders_dark_and_light_and_is_accessible() {
    for page in Page::ALL {
        for (dark, mode) in [(true, "dark"), (false, "light")] {
            let mut harness = gallery(dark, page);
            let name = format!("gallery-{}-{mode}", page_name(page));
            assert!(harness.snapshot(&name).exists());
            if dark {
                harness.dump_tree(&format!("gallery-{}", page_name(page)));
            }
            harness.assert_accessible();
        }
    }
}

#[test]
fn overlays_render_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = gallery(dark, Page::Overlays);
        harness.click("actions-trigger");
        harness.snapshot(&format!("gallery-menu-{mode}"));
        harness.press(Key::Escape, Mods::default());
        harness.click("open-dialog");
        harness.snapshot(&format!("gallery-dialog-{mode}"));
        harness.press(Key::Escape, Mods::default());
        harness.click("ask-delete");
        harness.snapshot(&format!("gallery-confirm-{mode}"));
        harness.press(Key::Escape, Mods::default());
        harness.click("ask-rename");
        harness.snapshot(&format!("gallery-prompt-{mode}"));

        let mut harness = gallery(dark, Page::Feedback);
        for key in ["toast-info", "toast-success", "toast-warning", "toast-error"] {
            harness.click(key);
        }
        harness.advance(0.5);
        assert_eq!(harness.state().overlays.toasts.len(), 4);
        harness.snapshot(&format!("gallery-toasts-{mode}"));
    }
}

#[test]
fn tabs_switch_pages_and_say_which_is_current() {
    let mut harness = gallery(true, Page::Controls);
    let tree = harness.tree();
    let tabs = tree
        .walk()
        .find(|node| node.role == "tab-list")
        .expect("the tab strip");
    assert_eq!(tabs.name.as_deref(), Some(copy::PAGES));
    let first = tree.find("gallery-tabs-0").expect("the first tab");
    assert_eq!(first.role, "tab");
    assert!(first.has_state("selected"), "{first:?}");
    harness.click("gallery-tabs-2");
    assert_eq!(harness.state().screens.gallery.page, Page::Feedback);
    assert!(harness.tree().find("gallery-tabs-2").is_some_and(|tab| tab.has_state("selected")));
}

#[test]
fn segmented_controls_switches_and_toggles_change_state() {
    let mut harness = gallery(true, Page::Controls);
    harness.click("layout-1");
    assert_eq!(harness.state().screens.gallery.layout, 1);
    harness.click("diff-1");
    assert_eq!(harness.state().screens.gallery.diff, 1);
    let tree = harness.tree();
    let split = tree.find("diff-1").expect("the icon-only segment");
    assert_eq!(split.name.as_deref(), Some(copy::SPLIT), "an icon alone still has a name");

    let live = harness.state().screens.gallery.is_on(Toggle::LiveUpdates);
    harness.click("switch-live");
    assert_eq!(harness.state().screens.gallery.is_on(Toggle::LiveUpdates), !live);
    let tree = harness.tree();
    let switch = tree.find("switch-live").expect("the switch");
    assert_eq!(switch.role, "switch");
    assert_eq!(switch.name.as_deref(), Some(copy::LIVE_UPDATES));

    harness.click("toggle-wrap");
    assert!(!harness.state().screens.gallery.is_on(Toggle::WrapLines));
    harness.click("gallery-pin");
    assert!(harness.tree().find("gallery-pin").is_some_and(|pin| pin.has_state("checked")));
}

#[test]
fn every_icon_button_has_a_name() {
    let harness = gallery(true, Page::Controls);
    let tree = harness.tree();
    for (key, name) in [
        ("icon-add", copy::ADD),
        ("icon-more", copy::MORE),
        ("icon-delete", copy::DELETE),
        ("gallery-pin", copy::PIN),
        ("gallery-refresh", copy::REFRESH),
    ] {
        let button = tree.find(key).unwrap_or_else(|| panic!("{key} missing"));
        assert_eq!(button.role, "button", "{key}");
        assert_eq!(button.name.as_deref(), Some(name), "{key}");
    }
}

#[test]
fn the_resize_handle_moves_a_fixed_distance_per_key_press() {
    let mut harness = gallery(true, Page::Controls);
    let tree = harness.tree();
    let handle = tree.find("panes-handle").expect("the handle");
    assert_eq!(handle.name.as_deref(), Some(copy::RESIZE));
    let width = tree.find("panes").expect("the split").bounds[2];
    let before = harness.state().screens.gallery.split;
    harness.click("panes-handle");
    harness.press(Key::Right, Mods::default());
    let after = harness.state().screens.gallery.split;
    let moved = (after - before) * width;
    assert!((moved - size::RESIZE_STEP).abs() < 1.0, "moved {moved} points");
    harness.press(Key::Left, Mods { shift: true, ..Mods::default() });
    let moved = (after - harness.state().screens.gallery.split) * width;
    assert!((moved - size::RESIZE_STEP_COARSE).abs() < 1.0, "moved {moved} points");
}

#[test]
fn long_running_rows_show_where_they_stand() {
    let mut harness = gallery(true, Page::Feedback);
    let tree = harness.tree();
    let busy = tree.find("job-install-button").expect("the busy button");
    assert!(busy.has_state("disabled"), "a running job cannot be started twice");
    assert_eq!(busy.name.as_deref(), Some(copy::INSTALLING));
    assert!(harness.has_text(copy::SYNC_FAILED));
    assert_eq!(tree.find("job-sync-status").map(|node| node.role.as_str()), Some("status"));
    harness.click("job-check-button");
    assert!(harness.state().screens.gallery.check.is_busy());
    harness.click("empty-action");
    assert_eq!(
        harness.state().screens.gallery.last.as_deref(),
        Some(copy::chose(copy::EMPTY_ACTION).as_str())
    );
}

#[test]
fn the_icon_set_has_no_duplicates() {
    let mut names: Vec<&str> = icons::ALL.iter().map(|icon| icon.name).collect();
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count);
    assert!(count >= 58, "{count} icons");
}
