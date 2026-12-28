//! The overlays, driven through the harness on the component gallery: what
//! a person and a screen reader get from menus, dialogs, prompts, toasts,
//! the peek card and the select.

use rune::{Key, Mods};

use super::{CONTEXT_MENU_KEY, PROMPT_KEY};
use crate::screens::gallery::{self, Page, SAMPLE_BRANCH, Toggle};
use crate::state::Route;
use crate::strings::{copied, gallery as copy};
use crate::testing::{Harness, Node};
use crate::theme::{size, space, timing};
use crate::ui::toast::Toast;

fn gallery(page: Page) -> Harness {
    let mut harness = Harness::builder().route(Route::Gallery).start();
    harness.change(|app| gallery::update(app, gallery::Msg::Show(page)));
    harness
}

fn press(harness: &mut Harness, key: Key) {
    harness.press(key, Mods::default());
}

fn open_keys(harness: &Harness) -> Vec<String> {
    let keys = harness.state().overlays.stack.keys();
    keys.into_iter().map(str::to_owned).collect()
}

/// No overlay is open.
const NOTHING: [&str; 0] = [];

fn last(harness: &Harness) -> Option<&str> {
    harness.state().screens.gallery.last.as_deref()
}

/// The node with this role, wherever it is.
fn by_role<'a>(tree: &'a Node, role: &str) -> Option<&'a Node> {
    tree.walk().find(|node| node.role == role)
}

fn focus_is_inside(harness: &Harness, container: &Node) -> bool {
    harness
        .focused()
        .is_some_and(|key| container.find(&key).is_some())
}

#[test]
fn a_dialog_is_labelled_traps_focus_and_returns_it() {
    let mut harness = gallery(Page::Overlays);
    harness.click("open-dialog");
    let tree = harness.dump_tree("gallery-dialog");
    let dialog = by_role(&tree, "dialog").expect("a dialog is open");
    assert_eq!(dialog.name.as_deref(), Some(copy::DIALOG_TITLE));
    assert_eq!(dialog.description.as_deref(), Some(copy::DIALOG_DETAIL));
    assert!(
        focus_is_inside(&harness, dialog),
        "focus: {:?}",
        harness.focused()
    );
    for _ in 0..8 {
        press(&mut harness, Key::Tab);
        let tree = harness.tree();
        let dialog = by_role(&tree, "dialog").expect("still open");
        assert!(
            focus_is_inside(&harness, dialog),
            "Tab left the dialog for {:?}",
            harness.focused()
        );
    }
    harness.assert_accessible();
    press(&mut harness, Key::Escape);
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(harness.focused().as_deref(), Some("open-dialog"));
}

#[test]
fn escape_closes_only_the_top_overlay() {
    let mut harness = gallery(Page::Overlays);
    harness.click("open-dialog");
    harness.click("base-branch-trigger");
    assert_eq!(open_keys(&harness), ["new-workspace", "base-branch"]);
    press(&mut harness, Key::Escape);
    assert_eq!(open_keys(&harness), ["new-workspace"]);
    press(&mut harness, Key::Escape);
    assert_eq!(open_keys(&harness), NOTHING);
}

#[test]
fn a_menu_takes_focus_and_gives_it_back() {
    let mut harness = gallery(Page::Overlays);
    harness.click("actions-trigger");
    assert_eq!(open_keys(&harness), ["actions"]);
    let tree = harness.dump_tree("gallery-menu");
    let menu = by_role(&tree, "menu").expect("a menu is open");
    assert_eq!(menu.name.as_deref(), Some(copy::WORKSPACE_ACTIONS));
    assert!(
        focus_is_inside(&harness, menu),
        "focus: {:?}",
        harness.focused()
    );
    let archive = menu.find("actions-archive").expect("the archive item");
    assert_eq!(archive.role, "menu-item");
    let open = menu.find("actions-open").expect("the disabled item");
    assert!(open.has_state("disabled"), "{open:?}");
    harness.assert_accessible();
    press(&mut harness, Key::Escape);
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(harness.focused().as_deref(), Some("actions-button"));
}

#[test]
fn choosing_a_menu_item_runs_it_and_closes_the_menu() {
    let mut harness = gallery(Page::Overlays);
    harness.click("actions-trigger");
    harness.click("actions-duplicate");
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(last(&harness), Some(copy::chose(copy::DUPLICATE).as_str()));
    harness.click("actions-trigger");
    harness.click("actions-hidden");
    assert!(harness.state().screens.gallery.is_on(Toggle::ShowHidden));
}

#[test]
fn a_press_outside_closes_a_menu() {
    let mut harness = gallery(Page::Overlays);
    harness.click("actions-trigger");
    assert_eq!(open_keys(&harness), ["actions"]);
    let (width, height) = size::WINDOW_DEFAULT;
    harness.click_at(width - space::XXL, height / 2.0);
    assert_eq!(open_keys(&harness), NOTHING);
}

#[test]
fn a_context_menu_opens_on_right_click_and_from_the_keyboard() {
    let mut harness = gallery(Page::Overlays);
    harness.secondary_click("context-row");
    assert_eq!(open_keys(&harness), [CONTEXT_MENU_KEY]);
    let tree = harness.tree();
    let menu = by_role(&tree, "menu").expect("the context menu");
    assert_eq!(menu.name.as_deref(), Some(copy::WORKSPACE_ACTIONS));
    assert!(menu.find("context-menu-rename").is_some());
    assert!(
        focus_is_inside(&harness, menu),
        "focus: {:?}",
        harness.focused()
    );
    press(&mut harness, Key::Escape);
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(harness.focused().as_deref(), Some("context-row"));

    press(&mut harness, Key::ContextMenu);
    assert_eq!(
        open_keys(&harness),
        [CONTEXT_MENU_KEY],
        "the Menu key opens it"
    );
    harness.click("context-menu-duplicate");
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(last(&harness), Some(copy::chose(copy::DUPLICATE).as_str()));
}

#[test]
fn a_context_menu_at_the_window_edge_stays_inside_the_window() {
    let mut harness = gallery(Page::Overlays);
    let (width, height) = size::WINDOW_DEFAULT;
    let [x, y, w, h] = harness
        .tree()
        .find("edge-row")
        .expect("the edge row")
        .bounds;
    assert!(
        x + w > width - size::SIDEBAR_MIN / 2.0,
        "the row is at the edge"
    );
    harness.secondary_click_at(x + w - size::FOCUS_RING, y + h / 2.0);
    assert_eq!(open_keys(&harness), [CONTEXT_MENU_KEY]);
    let tree = harness.tree();
    let [x, y, w, h] = by_role(&tree, "menu").expect("the context menu").bounds;
    assert!(w > 0.0 && h > 0.0);
    assert!(x >= 0.0 && y >= 0.0, "menu starts at {x},{y}");
    assert!(x + w <= width, "menu ends at {} of {width}", x + w);
    assert!(y + h <= height, "menu ends at {} of {height}", y + h);
    harness.snapshot("gallery-context-menu-edge");
}

#[test]
fn a_context_menu_stays_open_when_the_page_scrolls() {
    let mut harness = gallery(Page::Overlays);
    harness.secondary_click("context-row");
    let (width, height) = size::WINDOW_DEFAULT;
    harness.wheel_at(
        width / 2.0,
        height - size::TITLEBAR,
        size::RESIZE_STEP_COARSE,
    );
    assert_eq!(open_keys(&harness), [CONTEXT_MENU_KEY]);
}

#[test]
fn a_confirmation_starts_on_its_action_and_return_accepts() {
    let mut harness = gallery(Page::Overlays);
    harness.click("ask-archive");
    assert_eq!(open_keys(&harness), [PROMPT_KEY]);
    let tree = harness.dump_tree("gallery-confirm");
    let dialog = by_role(&tree, "alert-dialog").expect("an alert dialog");
    assert_eq!(dialog.name.as_deref(), Some(copy::ARCHIVE_TITLE));
    assert_eq!(harness.focused().as_deref(), Some("prompt-confirm"));
    harness.assert_accessible();
    press(&mut harness, Key::Enter);
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(
        last(&harness),
        Some(copy::chose(copy::ARCHIVE_CONFIRM).as_str())
    );
    assert_eq!(harness.focused().as_deref(), Some("ask-archive"));
}

#[test]
fn a_destructive_confirmation_starts_on_cancel() {
    let mut harness = gallery(Page::Overlays);
    harness.click("ask-delete");
    assert_eq!(harness.focused().as_deref(), Some("prompt-cancel"));
    press(&mut harness, Key::Enter);
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(last(&harness), None, "Return alone deleted nothing");
    harness.click("ask-delete");
    harness.click("prompt-confirm");
    assert_eq!(
        last(&harness),
        Some(copy::chose(copy::DELETE_CONFIRM).as_str())
    );
}

#[test]
fn a_prompt_replaces_its_value_as_you_type_and_needs_one() {
    let mut harness = gallery(Page::Overlays);
    harness.click("ask-rename");
    let tree = harness.tree();
    let dialog = by_role(&tree, "alert-dialog").expect("the prompt");
    assert!(
        focus_is_inside(&harness, dialog),
        "focus: {:?}",
        harness.focused()
    );
    press(&mut harness, Key::Text("billing".to_owned()));
    press(&mut harness, Key::Enter);
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(last(&harness), Some(copy::renamed("billing").as_str()));

    harness.click("ask-rename");
    press(&mut harness, Key::Backspace);
    let confirm = harness.tree();
    let confirm = confirm.find("prompt-confirm").expect("the confirm button");
    assert!(confirm.has_state("disabled"), "{confirm:?}");
    press(&mut harness, Key::Enter);
    assert_eq!(
        open_keys(&harness),
        [PROMPT_KEY],
        "a blank value is not accepted"
    );
    press(&mut harness, Key::Escape);
    assert_eq!(last(&harness), Some(copy::renamed("billing").as_str()));
}

#[test]
fn a_select_lists_its_choices_and_returns_focus() {
    let mut harness = gallery(Page::Controls);
    harness.click("model-trigger");
    assert_eq!(open_keys(&harness), ["model"]);
    harness.snapshot("gallery-select-open");
    harness.click("model-option-opus");
    assert_eq!(open_keys(&harness), NOTHING);
    assert_eq!(
        harness.state().screens.gallery.model.as_deref(),
        Some("opus")
    );
    assert_eq!(harness.focused().as_deref(), Some("model-trigger"));
}

#[test]
fn an_error_toast_is_an_alert_and_goes_away_on_its_own() {
    let mut harness = gallery(Page::Feedback);
    harness.click("toast-error");
    harness.advance(0.1);
    assert_eq!(
        harness.state().overlays.toasts.messages(),
        [copy::TOAST_ERROR]
    );
    let tree = harness.dump_tree("gallery-toast");
    let toast = by_role(&tree, "alert").expect("an alert");
    assert_eq!(toast.name.as_deref(), Some(copy::TOAST_ERROR));
    assert_eq!(toast.description.as_deref(), Some(copy::TOAST_ERROR_DETAIL));
    assert!(toast.has_state("live-assertive"), "{toast:?}");
    harness.assert_accessible();
    harness.click("toast-error");
    harness.advance(0.1);
    assert_eq!(
        harness.state().overlays.toasts.len(),
        1,
        "the same message is not stacked"
    );
    harness.advance(9.0);
    assert!(harness.state().overlays.toasts.is_empty());
}

#[test]
fn an_error_toast_can_be_copied_whole_and_says_it_was() {
    let mut harness = gallery(Page::Feedback);
    harness.click("toast-error");
    harness.advance(0.1);
    let toast = harness
        .keys()
        .into_iter()
        .find(|key| key.starts_with("toast-") && key.ends_with("-copy"))
        .expect("a copy button");
    let _ = harness.announcements();
    harness.click(&toast);
    let whole = format!("{}\n{}", copy::TOAST_ERROR, copy::TOAST_ERROR_DETAIL);
    assert_eq!(harness.take_copied(), Some(whole));
    let named = |harness: &Harness| {
        let tree = harness.tree();
        tree.find(&toast).and_then(|button| button.name.clone())
    };
    assert_eq!(named(&harness).as_deref(), Some(copied::COPIED));
    assert_eq!(harness.announcements(), [copied::COPIED]);
    harness.assert_accessible();
    // The check mark goes away by itself, and the toast is still there: the
    // pointer is on it.
    harness.advance(3.0);
    assert_eq!(named(&harness).as_deref(), Some(copied::COPY_ERROR));
}

#[test]
fn a_toast_waits_while_the_pointer_is_on_it_and_its_button_closes_it() {
    let mut harness = gallery(Page::Feedback);
    harness.click("toast-success");
    harness.advance(0.1);
    let tree = harness.tree();
    let toast = tree
        .walk()
        .find(|node| node.role == "status" && node.name.as_deref() == Some(copy::TOAST_SUCCESS));
    let toast = toast.unwrap_or_else(|| panic!("no toast in {:?}", harness.keys()));
    let [x, y, w, h] = toast.bounds;
    harness.move_pointer(x + w / 2.0, y + h / 2.0);
    harness.advance(20.0);
    assert_eq!(
        harness.state().overlays.toasts.len(),
        1,
        "paused under the pointer"
    );
    harness.click_role("button", copy::VIEW);
    harness.advance(0.1);
    assert!(harness.state().overlays.toasts.is_empty());
    assert_eq!(last(&harness), Some(copy::chose(copy::VIEW).as_str()));
}

/// Raise toasts the way a screen does, on whatever page is showing.
fn raise(harness: &mut Harness, toasts: Vec<Toast>) {
    harness.change(|app| {
        for toast in toasts {
            super::toast(app, toast);
        }
    });
    harness.advance(0.1);
}

fn toasts(harness: &Harness) -> Vec<String> {
    let toasts = &harness.state().overlays.toasts;
    toasts.messages().into_iter().map(str::to_owned).collect()
}

#[test]
fn an_info_toast_waits_its_turn_and_leaves_before_an_error_does() {
    const SAVED: &str = "Layout saved";
    const FAILED: &str = "Could not save the layout";
    let mut harness = Harness::new();
    raise(&mut harness, vec![Toast::info(SAVED), Toast::error(FAILED)]);
    assert_eq!(toasts(&harness), [SAVED, FAILED]);

    let tree = harness.tree();
    let role_of = |message: &str| {
        tree.walk()
            .find(|node| node.name.as_deref() == Some(message))
            .map(|node| node.role.clone())
    };
    assert_eq!(role_of(SAVED).as_deref(), Some("status"), "read when idle");
    assert_eq!(role_of(FAILED).as_deref(), Some("alert"), "read at once");

    harness.advance(f64::from(timing::TOAST));
    assert_eq!(toasts(&harness), [FAILED], "an error stays longer");
    harness.advance(f64::from(timing::TOAST_ERROR - timing::TOAST));
    assert_eq!(toasts(&harness), NOTHING);
}

#[test]
fn a_sticky_toast_stays_until_it_is_closed() {
    const RESTART: &str = "Restart to finish the update";
    let mut harness = Harness::new();
    raise(&mut harness, vec![Toast::info(RESTART).sticky()]);
    harness.advance(f64::from(timing::TOAST_LONG) * 100.0);
    assert_eq!(toasts(&harness), [RESTART], "no timer closes it");

    harness.click_role("button", crate::strings::toast::DISMISS);
    harness.advance(0.1);
    assert_eq!(toasts(&harness), NOTHING);
}

#[test]
fn a_peek_card_opens_after_a_rest_and_at_once_from_the_keyboard() {
    let mut harness = gallery(Page::Overlays);
    harness.hover("peek-row");
    assert!(
        !harness.state().overlays.peek.is_open("peek"),
        "not at once"
    );
    harness.advance(0.4);
    assert!(harness.state().overlays.peek.is_open("peek"));
    assert!(harness.has_text(copy::PEEK_DETAIL));
    harness.snapshot("gallery-peek");
    harness.move_pointer(size::WINDOW_DEFAULT.0 - space::XL, size::TITLEBAR * 2.0);
    harness.advance(0.3);
    assert!(!harness.state().overlays.peek.is_open("peek"));

    harness.focus_by_role("button", SAMPLE_BRANCH);
    assert!(
        harness.state().overlays.peek.is_open("peek"),
        "focus opens it at once"
    );
    press(&mut harness, Key::Escape);
    assert!(!harness.state().overlays.peek.is_open("peek"));
}
