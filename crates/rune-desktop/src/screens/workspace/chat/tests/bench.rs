//! How the list behaves at 10,000 rows. The claim under test: the cost of
//! a frame follows the rows on screen, not the rows in the chat.

use std::fmt::Write as _;
use std::time::Duration;

use super::super::{Chat, keys};
use super::{THREAD, open, position};
use crate::testing::chat::FakeChat;
use crate::testing::{Harness, fixtures};

const FRAMES: usize = 120;
/// Far more rows than fit on screen, far fewer than the chat holds.
const MOUNTED_CEILING: usize = 200;

fn mounted(harness: &Harness) -> usize {
    harness
        .keys()
        .iter()
        .filter(|key| key.starts_with("row-"))
        .count()
}

/// Open a chat of `turns` turns with every row held, and scroll it.
fn scroll(turns: usize) -> (usize, usize, Vec<Duration>) {
    let chat = FakeChat::conversation(fixtures::FIRST_WORKSPACE, THREAD, turns);
    let mut harness = open(&chat);
    harness.change(|state| {
        if let Some(chat) = state.screens.workspace.chat.chats.get_mut(&THREAD) {
            chat.limit = usize::MAX;
            chat.sync.flush();
        }
    });
    harness.advance(0.3);
    let held = harness.state().screens.workspace.chat.chat(THREAD).map_or(0, Chat::len);
    let mut most = mounted(&harness);
    let mut times = harness.timed_wheel(&keys::scroll(THREAD), -220.0, FRAMES / 2);
    most = most.max(mounted(&harness));
    // A jump through rows nobody has measured, then on from there.
    #[allow(clippy::cast_possible_truncation)]
    harness.wheel(&keys::scroll(THREAD), -(position(&harness, THREAD).1 / 2.0) as f32);
    times.extend(harness.timed_wheel(&keys::scroll(THREAD), -220.0, FRAMES / 2));
    most = most.max(mounted(&harness));
    (held, most, times)
}

fn summary(times: &mut [Duration]) -> (Duration, Duration, Duration) {
    times.sort();
    let at = |share: usize| {
        times
            .get((times.len() * share / 100).min(times.len().saturating_sub(1)))
            .copied()
            .unwrap_or_default()
    };
    (at(50), at(95), at(100))
}

#[test]
fn ten_thousand_rows_scroll_without_laying_out_the_rows_off_screen() {
    let mut report = String::from("rows held | rows mounted (most) | frame p50 | p95 | max\n");
    let mut medians = Vec::new();
    for turns in [200, 2_000] {
        let (held, most, mut times) = scroll(turns);
        assert_eq!(held, turns * 5);
        assert!(
            most <= MOUNTED_CEILING,
            "{most} rows mounted with {held} held: the list is not virtual"
        );
        let (p50, p95, max) = summary(&mut times);
        let _ = writeln!(report, "{held} | {most} | {p50:?} | {p95:?} | {max:?}");
        medians.push(p50);
    }
    let path = Harness::new().write_report("chat-bench", &report);
    assert!(path.exists());
    // Ten times the rows must not cost ten times the frame. Four leaves
    // room for a busy machine without letting a per-row cost through.
    if let [small, large] = medians.as_slice() {
        assert!(
            *large <= *small * 4 + Duration::from_millis(2),
            "1,000 rows: {small:?} a frame; 10,000 rows: {large:?}\n{report}"
        );
    }
}
