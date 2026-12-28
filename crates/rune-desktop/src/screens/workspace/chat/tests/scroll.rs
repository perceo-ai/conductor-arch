//! The scroll rules, one test each. See the table in `scroll.rs`.

use super::super::scroll::{Anchor, Cause, Follow, Move, Position, Report, Scroll};

const MAX: f64 = 5_000.0;

fn reader(offset: f64) -> Report {
    Report {
        offset,
        max: MAX,
        cause: Cause::Reader,
    }
}

fn layout(offset: f64, max: f64) -> Report {
    Report {
        offset,
        max,
        cause: Cause::Layout,
    }
}

fn anchor(row: &str, offset: f64) -> Anchor {
    Anchor {
        row: row.to_owned(),
        offset,
    }
}

/// A chat already on screen, at the end.
fn at_end() -> Scroll {
    let mut scroll = Scroll::default();
    scroll.report(layout(MAX, MAX), |_| true);
    scroll
}

/// A chat on screen whose reader went back to `row`.
fn reading(row: &str) -> Scroll {
    let mut scroll = at_end();
    scroll.report(reader(1_000.0), |_| true);
    scroll.anchored(Some(anchor(row, -12.0)));
    scroll
}

#[test]
fn rule_1_a_chat_opens_at_the_end() {
    let mut scroll = Scroll::default();
    scroll.shown();
    let (moves, read) = scroll.report(layout(0.0, MAX), |_| true);
    assert_eq!(moves, [Move::ToEnd]);
    assert!(!read);
    assert_eq!(scroll.follow(), Follow::End);
}

#[test]
fn rule_1_a_chat_reopens_where_its_reader_was() {
    let mut scroll = reading("row-7");
    scroll.shown();
    let (moves, _) = scroll.report(layout(MAX, MAX), |_| true);
    assert_eq!(moves, [Move::ToAnchor(anchor("row-7", -12.0))]);
    assert_eq!(scroll.follow(), Follow::Reading);
}

#[test]
fn rule_1_a_row_that_is_gone_means_the_end() {
    let mut scroll = reading("row-7");
    scroll.shown();
    let (moves, _) = scroll.report(layout(0.0, MAX), |_| false);
    assert_eq!(moves, [Move::ToEnd]);
    assert_eq!(scroll.follow(), Follow::End);
    assert_eq!(*scroll.saved(), Position::End);
}

#[test]
fn rule_1_holds_the_row_while_a_new_viewport_settles() {
    let back = [Move::ToAnchor(anchor("row-7", -12.0))];
    let opened = || {
        let mut scroll = Scroll::default();
        scroll.left_at(anchor("row-7", -12.0));
        scroll.shown();
        assert_eq!(scroll.report(layout(MAX, MAX), |_| true).0, back);
        assert_eq!(scroll.report(layout(900.0, MAX), |_| true).0, []);
        scroll
    };
    let mut scroll = opened();
    let (moves, read) = scroll.report(layout(MAX, MAX), |_| true);
    assert_eq!(moves, back, "the viewport went to its end by itself");
    assert!(!read, "the end is not where the reader was");
    assert_eq!(scroll.report(layout(MAX, MAX), |_| true).0, [], "once");

    let mut scroll = opened();
    scroll.report(reader(800.0), |_| true);
    assert_eq!(scroll.report(layout(MAX, MAX), |_| true).0, [], "the reader has moved on");
}

#[test]
fn rule_1_runs_once_per_showing() {
    let mut scroll = reading("row-7");
    scroll.shown();
    scroll.report(layout(MAX, MAX), |_| true);
    let (moves, _) = scroll.report(layout(900.0, MAX), |_| true);
    assert_eq!(moves, Vec::<Move>::new());
}

#[test]
fn rule_2_any_real_scroll_towards_the_start_stops_following() {
    let mut scroll = at_end();
    let (moves, read) = scroll.report(reader(MAX - 2.0), |_| true);
    assert_eq!(moves, Vec::<Move>::new());
    assert!(read, "the reading position is now worth remembering");
    assert_eq!(scroll.follow(), Follow::Reading);
}

#[test]
fn rule_2_jitter_is_not_a_scroll() {
    let mut scroll = at_end();
    scroll.report(reader(MAX - 0.5), |_| true);
    assert_eq!(scroll.follow(), Follow::End);
}

#[test]
fn rule_3_coming_near_the_end_follows_again_and_closes_the_gap() {
    let mut scroll = reading("row-7");
    let (moves, read) = scroll.report(reader(MAX - 40.0), |_| true);
    assert_eq!(moves, [Move::SettleAtEnd]);
    assert!(!read);
    assert_eq!(scroll.follow(), Follow::End);
    assert_eq!(*scroll.saved(), Position::End);
    let (moves, _) = scroll.report(reader(MAX - 20.0), |_| true);
    assert!(moves.is_empty(), "the gap is closed once, not per frame");
}

#[test]
fn rule_4_scrolling_towards_the_end_without_reaching_it_is_still_reading() {
    let mut scroll = reading("row-7");
    scroll.report(reader(2_000.0), |_| true);
    assert_eq!(scroll.follow(), Follow::Reading);
}

#[test]
fn rule_5_layout_never_changes_what_the_reader_meant() {
    let mut following = at_end();
    // Rows grew: the end is suddenly far away, and nobody scrolled.
    following.report(layout(MAX, MAX + 900.0), |_| true);
    assert_eq!(following.follow(), Follow::End);

    let mut reader_up = reading("row-7");
    // A row above was measured: the offset fell without a scroll.
    reader_up.report(layout(400.0, MAX), |_| true);
    // The content shrank until the view is at its end.
    reader_up.report(layout(300.0, 300.0), |_| true);
    assert_eq!(reader_up.follow(), Follow::Reading);
}

#[test]
fn rule_6_new_rows_keep_a_follower_at_the_end_and_leave_a_reader_alone() {
    let mut following = at_end();
    following.rows_changed();
    assert_eq!(following.take_moves(), [Move::ToEnd]);
    assert!(!following.has_moves());

    let mut reader_up = reading("row-7");
    reader_up.rows_changed();
    assert_eq!(reader_up.take_moves(), Vec::<Move>::new());
}

#[test]
fn rule_7_older_rows_arrive_under_a_held_row() {
    let mut scroll = at_end();
    scroll.hold(Some(anchor("row-0", 34.0)));
    assert_eq!(scroll.follow(), Follow::Reading);
    assert!(scroll.take_moves().is_empty(), "nothing moves until they arrive");
    scroll.rows_changed();
    assert_eq!(scroll.take_moves(), [Move::ToAnchor(anchor("row-0", 34.0))]);
    scroll.rows_changed();
    assert!(scroll.take_moves().is_empty(), "held once");
}

#[test]
fn rule_7_a_reader_who_scrolls_meanwhile_is_not_pulled_back() {
    let mut scroll = at_end();
    scroll.hold(Some(anchor("row-0", 34.0)));
    scroll.report(reader(10.0), |_| true);
    scroll.rows_changed();
    assert_eq!(scroll.take_moves(), Vec::<Move>::new());
}

#[test]
fn rule_8_a_jump_reads_from_that_message() {
    let mut scroll = at_end();
    scroll.jump_to("row-3".to_owned());
    assert_eq!(scroll.follow(), Follow::Reading);
    assert_eq!(scroll.take_moves(), [Move::ToAnchor(anchor("row-3", 0.0))]);
    assert_eq!(*scroll.saved(), Position::At(anchor("row-3", 0.0)));
    // Our own move reports back as layout and changes nothing.
    scroll.report(layout(700.0, MAX), |_| true);
    assert_eq!(scroll.follow(), Follow::Reading);
}

#[test]
fn rule_10_only_a_reader_has_a_row_to_remember() {
    let mut scroll = at_end();
    scroll.anchored(Some(anchor("row-9", 0.0)));
    assert_eq!(*scroll.saved(), Position::End);
    scroll.report(reader(1_000.0), |_| true);
    scroll.anchored(Some(anchor("row-4", -3.0)));
    assert_eq!(*scroll.saved(), Position::At(anchor("row-4", -3.0)));
    scroll.anchored(None);
    assert_eq!(*scroll.saved(), Position::At(anchor("row-4", -3.0)));
}

#[test]
fn rule_9_asking_for_the_end_follows_again() {
    let mut scroll = reading("row-7");
    assert!(scroll.offers_end(), "the end is out of sight");
    scroll.return_to_end();
    assert_eq!(scroll.take_moves(), [Move::ToEnd]);
    assert_eq!(scroll.follow(), Follow::End);
    assert_eq!(*scroll.saved(), Position::End);
    assert!(!scroll.offers_end());
}

#[test]
fn the_end_is_offered_only_to_a_reader_who_cannot_see_it() {
    let mut following = at_end();
    // Rows grew and the view has not caught up yet.
    following.report(layout(MAX, MAX + 900.0), |_| true);
    assert!(!following.offers_end());

    let mut close = at_end();
    close.report(reader(MAX - 40.0), |_| true);
    assert_eq!(close.follow(), Follow::Reading);
    assert!(!close.offers_end(), "the newest message is on screen");
}
