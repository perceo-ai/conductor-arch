//! A sent message's bubble holds every line of its text, at every width.

use super::{THREAD, keys, open_in};
use crate::testing::chat::FakeChat;
use crate::testing::{Harness, fixtures};
use crate::theme::space;

/// Half a point: layout is in fractions, the eye is not.
const NEAR: f32 = 0.5;
/// Tall enough that every message is on screen at the narrowest width.
const HEIGHT: f32 = 2400.0;

/// One line, a paragraph that wraps, a link with nowhere to break, code
/// spans longer than a narrow bubble, and several paragraphs with a list.
const MESSAGES: [&str; 5] = [
    "Short.",
    "The retry queue drops a message when the worker restarts in the middle of a batch, and I \
     think the fix is to write the cursor before the batch is acknowledged, not after it. Can \
     you look at how the cursor is stored and tell me what would change?",
    "See https://example.com/a/very/long/path/that/does/not/break/anywhere/at/all/and/keeps/\
     going/for/a/while/longer/than/any/bubble/is/wide/index.html?query=one&other=two please",
    "Rename `retry_queue::Cursor::advance_past_acknowledged_batch` to `advance`, and keep \
     `retry_queue::Cursor::rewind_to_last_durable_offset` as it is, since `worker::restart` \
     calls it by name.",
    "First paragraph, long enough that it wraps onto a second line in a narrow window and \
     maybe a third.\n\nSecond paragraph, after a blank line.\nA line straight after it.\n\n\
     - one thing in a list\n- another thing, which is rather longer than the first one was",
];

fn chat() -> FakeChat {
    let chat = FakeChat::new(fixtures::FIRST_WORKSPACE, THREAD);
    for message in MESSAGES {
        chat.user(message);
        chat.agent("Done.");
    }
    chat
}

/// Every bubble is inside the chat, its text is inside it with the
/// bubble's padding all round, and nothing is painted past its edges.
fn check(harness: &mut Harness, width: f32) {
    let [pane_x, pane_y, pane_w, pane_h] = harness.rect(&keys::scroll(THREAD)).expect("the chat");
    let mut edges = Vec::new();
    for index in 0..MESSAGES.len() {
        let id = format!("item-{}", index * 2 + 1);
        let bubble = harness.rect(&keys::bubble(&id));
        let text = harness.rect(&keys::prose(&id));
        let (Some([x, y, w, h]), Some([tx, ty, tw, th])) = (bubble, text) else {
            panic!("message {index} is not drawn at {width}: {:?}", harness.keys());
        };
        assert!(
            x >= pane_x - NEAR && x + w <= pane_x + pane_w + NEAR,
            "message {index} at {width}: bubble {x}..{} outside the chat {pane_x}..{}",
            x + w,
            pane_x + pane_w
        );
        // Exactly as tall as its text and its padding: no line outside,
        // and no room left over.
        assert!(
            (ty - (y + space::MD)).abs() <= NEAR && (ty + th - (y + h - space::MD)).abs() <= NEAR,
            "message {index} at {width}: text {ty}..{} in bubble {y}..{}",
            ty + th,
            y + h
        );
        assert!(
            tx >= x + space::LG - NEAR && tx + tw <= x + w - space::LG + NEAR,
            "message {index} at {width}: text {tx}..{} outside bubble {x}..{}",
            tx + tw,
            x + w
        );
        // A link's own box may sit a fraction lower than the line it is
        // on; a line outside the bubble is a whole line lower.
        let lowest = harness.lowest_within(&keys::prose(&id));
        assert!(
            lowest <= y + h - space::MD + space::HAIR,
            "message {index} at {width}: a line ends at {lowest}, the bubble's text ends at {}",
            y + h - space::MD
        );
        assert!(
            y >= pane_y && y + h <= pane_y + pane_h,
            "message {index} at {width}: bubble {y}..{} is scrolled out of the chat",
            y + h
        );
        // The strips just under the bubble and just right of it.
        edges.push([x, y + h + 1.0, w, space::HAIR]);
        edges.push([x + w + 1.0, y, space::HAIR, h]);
    }
    let blank = harness.blank(&edges);
    for (index, pair) in blank.chunks(2).enumerate() {
        assert_eq!(pair, [true, true], "message {index} at {width}: text is drawn past its bubble");
    }
}

#[test]
fn a_bubble_is_as_tall_as_its_wrapped_text_at_every_width() {
    let chat = chat();
    for width in [1400.0, 1000.0, 760.0, 560.0] {
        let mut harness = open_in(&chat, Harness::builder().size(width, HEIGHT));
        assert!(harness.snapshot(&format!("chat-bubble-{width}")).exists());
        check(&mut harness, width);
    }
}

#[test]
fn a_bubble_follows_its_text_when_the_window_is_resized() {
    let chat = chat();
    let mut harness = open_in(&chat, Harness::builder().size(1400.0, HEIGHT));
    for width in [700.0, 1100.0, 560.0, 1400.0] {
        harness.resize(width, HEIGHT);
        check(&mut harness, width);
    }
}
