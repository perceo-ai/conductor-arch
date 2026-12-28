//! How the app answers a hand: how long things take to open, what a row does
//! under the pointer and while it is held, and what Return presses.

use rune::{Key, Mods};

use crate::screens::gallery::{self, Page};
use crate::state::Route;
use crate::testing::Harness;
use crate::theme::space;

/// The longest anything may take to finish opening, in seconds.
const OPENS_WITHIN: f64 = 0.2;
/// A change this small in a colour channel, out of 255, cannot be seen.
const UNSEEN: u8 = 4;
const FRAME: f64 = 1.0 / 60.0;

fn overlays() -> Harness {
    let mut harness = Harness::builder().route(Route::Gallery).start();
    harness.change(|app| gallery::update(app, gallery::Msg::Show(Page::Overlays)));
    harness
}

/// Press `key` and count the seconds until the window stops changing.
fn seconds_to_open(harness: &mut Harness, key: &str) -> f64 {
    harness.point_at(key);
    harness.hold(key);
    harness.let_go();
    let mut frames = Vec::new();
    for _ in 0..40 {
        frames.push(harness.frame_pixels());
        harness.play(FRAME);
    }
    let landed = frames.last().expect("frames were drawn");
    let differs = |frame: &Vec<u8>| {
        let mut pairs = frame.iter().zip(landed);
        pairs.any(|(now, then)| now.abs_diff(*then) > UNSEEN)
    };
    let moving = frames.iter().rposition(differs);
    let still = u32::try_from(moving.map_or(0, |last| last + 1)).expect("few frames");
    f64::from(still) * FRAME
}

#[test]
fn a_dialog_and_a_menu_open_quickly() {
    for opener in ["open-dialog", "ask-archive"] {
        let took = seconds_to_open(&mut overlays(), opener);
        assert!(took > FRAME, "{opener} eases in");
        assert!(took <= OPENS_WITHIN, "{opener} took {took:.3}s");
    }
    let mut dashboard = Harness::builder().route(Route::Dashboard).start();
    let took = seconds_to_open(&mut dashboard, "dashboard-menu-payments-retry-trigger");
    assert!(dashboard.has("dashboard-menu-payments-retry-archive"));
    assert!(took <= OPENS_WITHIN, "the menu took {took:.3}s");
}

#[test]
fn with_reduce_motion_nothing_travels() {
    let mut harness = overlays();
    harness.set_system_reduced_motion(true);
    let took = seconds_to_open(&mut harness, "open-dialog");
    assert!(
        took <= 2.0 * FRAME,
        "it is there at once, not after {took:.3}s"
    );
}

/// A point inside the element, clear of the words in it.
fn corner(harness: &Harness, key: &str) -> (f32, f32) {
    let [left, top, _, height] = harness.rect(key).expect("on screen");
    (left + space::SM, top + height / 2.0)
}

#[test]
fn a_row_lights_up_and_clears_at_once() {
    let mut harness = Harness::builder().route(Route::Dashboard).start();
    let (left, top) = corner(&harness, "dashboard-card-payments-retry");
    let rest = harness.pixel_now(left, top);
    harness.point_at("dashboard-card-payments-retry");
    let hovered = harness.pixel_now(left, top);
    assert_ne!(rest, hovered, "the card answers the pointer");
    harness.play(0.3);
    assert_eq!(harness.pixel_now(left, top), hovered, "with no fade in");
    harness.point_at("nav-back");
    assert_eq!(harness.pixel_now(left, top), rest, "and leaves no trail");
}

#[test]
fn a_row_answers_while_it_is_held_down() {
    let mut harness = Harness::builder().route(Route::Dashboard).start();
    let key = "dashboard-card-payments-retry";
    let (left, top) = corner(&harness, key);
    harness.point_at(key);
    let hovered = harness.pixel_now(left, top);
    harness.hold(key);
    harness.play(0.2);
    assert_ne!(harness.pixel_now(left, top), hovered, "held is not hovered");
    let held = harness.pixel_now(left, top);
    let menu = harness
        .rect("dashboard-menu-payments-retry-trigger")
        .expect("on screen");
    let beside = (menu[0] - space::HAIR, menu[1] + menu[3] + space::SM);
    assert_eq!(
        harness.pixel_now(beside.0, beside.1),
        held,
        "all of the card is held"
    );
    harness.snapshot("feel-card-held");
    harness.point_at("nav-back");
    harness.let_go();
    harness.settle();
    let rest = harness.pixel_now(left, top);
    assert_ne!(rest, held, "letting go elsewhere leaves nothing lit");
}

#[test]
fn return_presses_the_button_that_has_focus() {
    let mut harness = overlays();
    harness.focus("open-dialog");
    harness.press(Key::Enter, Mods::NONE);
    assert!(harness.has("dialog-create"), "Return opened the dialog");

    harness.focus("dialog-cancel");
    harness.press(Key::Enter, Mods::NONE);
    assert!(!harness.has("dialog-create"), "Return pressed Cancel");
    assert_eq!(harness.focused().as_deref(), Some("open-dialog"));
}

#[test]
fn return_on_the_sidebar_button_folds_the_sidebar() {
    let mut harness = Harness::new();
    assert!(harness.state().shell.sidebar.is_open());
    harness.focus("sidebar-toggle");
    harness.press(Key::Enter, Mods::NONE);
    assert!(!harness.state().shell.sidebar.is_open());
}
