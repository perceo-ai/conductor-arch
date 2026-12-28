//! The message rail: an index of what the reader sent, one tick each.
//!
//! It is an index, not a map of the scrollback (the scroll bar already
//! shows position), so ticks sit at a fixed pitch in one block. A chat with
//! more messages than the rail has room for merges neighbours into one
//! tick that says how many it stands for.

use super::row::{Row, RowKind};
use super::text;
use super::tunables::RAIL_PREVIEW_CHARS;

/// One message the reader sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// Index of the row among the timeline's top-level rows.
    pub row: usize,
    pub row_id: String,
    /// The start of the message, on one line. Empty for an empty message.
    pub preview: String,
}

/// Every message the reader sent, oldest first. What the background service
/// wrote in their place is not one.
#[must_use]
pub fn marks(rows: &[Row]) -> Vec<Mark> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.kind == RowKind::User && !row.automatic)
        .map(|(index, row)| Mark {
            row: index,
            row_id: row.id.clone(),
            preview: text::preview(&row.body, RAIL_PREVIEW_CHARS),
        })
        .collect()
}

/// One drawn tick: the mark it jumps to and how many it stands for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    /// Index of its first mark.
    pub mark: usize,
    /// How many marks share this tick.
    pub count: usize,
    /// Distance from the top of the rail to the tick's centre.
    pub offset: f32,
}

/// Lay `marks` out as one stack of evenly pitched ticks, centred in a rail
/// `height` points tall.
#[must_use]
pub fn ticks(marks: usize, height: f32, pitch: f32) -> Vec<Tick> {
    if marks == 0 || height <= 0.0 || pitch <= 0.0 {
        return Vec::new();
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let fits = ((height / pitch).floor() as usize).max(1);
    let drawn = marks.min(fits);
    #[allow(clippy::cast_precision_loss)]
    let top = ((height - (drawn - 1) as f32 * pitch) / 2.0).max(0.0);
    (0..drawn)
        .map(|index| {
            // Integer shares, so every mark belongs to exactly one tick.
            let from = index * marks / drawn;
            let to = (index + 1) * marks / drawn;
            #[allow(clippy::cast_precision_loss)]
            let offset = top + index as f32 * pitch;
            Tick {
                mark: from,
                count: (to - from).max(1),
                offset,
            }
        })
        .collect()
}

/// The mark the reader is in: the last message at or above `top_row`, the
/// first row on screen. Before the first message, the first.
#[must_use]
pub fn active_mark(marks: &[Mark], top_row: usize) -> Option<usize> {
    if marks.is_empty() {
        return None;
    }
    Some(
        marks
            .partition_point(|mark| mark.row <= top_row)
            .saturating_sub(1),
    )
}

/// The tick that holds mark `mark`.
#[must_use]
pub fn tick_of(ticks: &[Tick], mark: usize) -> Option<usize> {
    if ticks.is_empty() {
        return None;
    }
    Some(
        ticks
            .partition_point(|tick| tick.mark <= mark)
            .saturating_sub(1),
    )
}

#[cfg(test)]
mod tests {
    use super::{active_mark, marks, tick_of, ticks};
    use crate::domain::chat::Row;
    use crate::domain::chat::timeline::tests::item;

    fn rows() -> Vec<Row> {
        [
            ("u1", "user_chat", "First   question\nwith two lines"),
            ("a1", "assistant_chat", "Answer"),
            ("c1", "command_card", "ls"),
            ("u2", "user_chat", ""),
            ("a2", "assistant_chat", "Answer"),
            ("u3", "user_chat", "Third"),
        ]
        .into_iter()
        .map(|(id, class, body)| Row::from_item(item(id, class, body)))
        .collect()
    }

    #[test]
    fn marks_are_the_readers_messages_in_order() {
        let marks = marks(&rows());
        let positions: Vec<usize> = marks.iter().map(|mark| mark.row).collect();
        assert_eq!(positions, [0, 3, 5]);
        assert_eq!(marks[0].preview, "First question with two lines");
        assert_eq!(marks[1].preview, "");
    }

    /// An Archductor's watch updates are stored as user messages. They say
    /// where they come from, except those from before that was recorded.
    #[test]
    fn a_watch_update_is_not_the_readers_message() {
        let digest =
            "[Archductor watch] Your monitored chats changed:\n- berlin \u{b7} chat (#4) failed";
        let mut marked = item("marked", "user_chat", digest);
        marked.origin = Some("archductor_watch".to_owned());
        let mut reworded = item("reworded", "user_chat", "Two chats finished");
        reworded.origin = Some("archductor_watch".to_owned());
        let rows: Vec<Row> = [
            item("typed", "user_chat", "Keep the lanes moving"),
            marked,
            reworded,
            item("stored", "user_chat", digest),
            item(
                "about",
                "user_chat",
                "What is an [Archductor watch] message?",
            ),
        ]
        .into_iter()
        .map(Row::from_item)
        .collect();
        let ids: Vec<String> = marks(&rows).into_iter().map(|mark| mark.row_id).collect();
        assert_eq!(ids, ["typed", "about"]);
    }

    #[test]
    fn ticks_sit_at_a_fixed_pitch_centred_in_the_rail() {
        let ticks = ticks(3, 100.0, 6.0);
        let offsets: Vec<f32> = ticks.iter().map(|tick| tick.offset).collect();
        assert_eq!(offsets, [44.0, 50.0, 56.0]);
        assert!(ticks.iter().all(|tick| tick.count == 1));
    }

    #[test]
    fn a_crowded_rail_merges_neighbours_and_loses_no_message() {
        let ticks = ticks(25, 60.0, 6.0);
        assert_eq!(ticks.len(), 10);
        assert_eq!(ticks.iter().map(|tick| tick.count).sum::<usize>(), 25);
        assert_eq!(ticks[0].mark, 0);
        assert!(ticks.windows(2).all(|pair| pair[0].mark < pair[1].mark));
    }

    #[test]
    fn nothing_to_draw_without_marks_or_room() {
        assert_eq!(ticks(0, 100.0, 6.0), Vec::<super::Tick>::new());
        assert_eq!(ticks(4, 0.0, 6.0), Vec::<super::Tick>::new());
        assert_eq!(ticks(4, 2.0, 6.0).len(), 1);
    }

    #[test]
    fn the_active_mark_is_the_last_message_at_or_above_the_top_row() {
        let marks = marks(&rows());
        assert_eq!(active_mark(&marks, 0), Some(0));
        assert_eq!(active_mark(&marks, 2), Some(0));
        assert_eq!(active_mark(&marks, 3), Some(1));
        assert_eq!(active_mark(&marks, 99), Some(2));
        assert_eq!(active_mark(&[], 3), None);
    }

    #[test]
    fn a_mark_maps_to_the_tick_that_holds_it() {
        let ticks = ticks(25, 60.0, 6.0);
        assert_eq!(tick_of(&ticks, 0), Some(0));
        assert_eq!(tick_of(&ticks, 24), Some(9));
        assert_eq!(tick_of(&ticks, 3), Some(1));
        assert_eq!(tick_of(&[], 3), None);
    }
}
