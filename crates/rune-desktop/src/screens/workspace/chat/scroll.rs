//! Where the reader is in a chat, and when the view may move by itself.
//!
//! Rune keeps a viewport at its end while it is there, and keeps the row at
//! the top in place when rows above it change. This module holds what Rune
//! cannot know: what the reader *meant*. Every rule is here, and each has a
//! test below.
//!
//! | # | When | Then |
//! |---|------|------|
//! | 1 | The chat comes on screen, or what stood in front of it goes | Put the reader back where they were: the end, or the row they were reading. A row that is gone means the end. A new viewport opens at its end and may go back there once more as its rows are measured: put the row back again. |
//! | 2 | The reader scrolls towards the start, by more than [`SCROLL_SLOP`] | They are reading. Nothing moves the view until they return. |
//! | 3 | The reader's scroll comes within [`NEAR_END`] of the end | They are following. Close the gap. |
//! | 4 | The reader scrolls anywhere else | They are reading. |
//! | 5 | The view moves for any other reason (rows grew, a row was measured, we moved it) | No change of intent. This is what stops a chat walking away from its reader. |
//! | 6 | Rows change while following | Go to the end. |
//! | 7 | Older rows are asked for | They are reading. When the rows arrive, put the row they were on back where it was. |
//! | 8 | The reader jumps to a message | They are reading, at that message. Until they scroll, the next step along the messages counts from it, wherever the view could stop. |
//! | 9 | The reader asks for the end | They are following. Go there. |
//! | 10 | Any move while reading | Remember the row at the top, for rule 1. |
//!
//! [`Scroll`] is plain data: it takes reports and returns [`Move`]s, and
//! `update` carries them out with the frame's `Tx`.

use crate::domain::chat::tunables::{NEAR_END, SCROLL_SLOP};

/// What the reader is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Follow {
    /// At the end, watching new rows arrive.
    #[default]
    End,
    /// Somewhere earlier, reading.
    Reading,
}

/// A row and where the top of the view sits against it.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    /// The row's element key.
    pub row: String,
    /// The row's top edge, in points below the top of the view. Negative
    /// when the row starts above it.
    pub offset: f64,
}

/// A place in a chat that outlives the view showing it.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Position {
    #[default]
    End,
    At(Anchor),
}

/// What moved the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The reader: wheel, drag, keys, the scroll bar, and their momentum.
    Reader,
    /// Anything else: layout, growth, or a move this module asked for.
    Layout,
}

/// One report from the scroll viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Report {
    /// Points scrolled from the start.
    pub offset: f64,
    /// The largest `offset` can be.
    pub max: f64,
    pub cause: Cause,
}

/// A change to make to the view.
#[derive(Debug, Clone, PartialEq)]
pub enum Move {
    /// Jump to the end.
    ToEnd,
    /// Glide the last few points to the end.
    SettleAtEnd,
    /// Put this row back where it was.
    ToAnchor(Anchor),
}

/// The scroll state of one chat.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scroll {
    follow: Follow,
    /// Where the reader was last known to be: what rule 1 restores.
    saved: Position,
    last_offset: Option<f64>,
    /// The end is further off than [`NEAR_END`], as last reported.
    away: bool,
    /// Rule 1 is owed: the next report is the viewport appearing.
    restore: bool,
    /// Rule 1 put this row back, and the reader has not scrolled since.
    landing: Option<Anchor>,
    /// Rule 7 is owed: the row to hold while older rows arrive.
    held: Option<Anchor>,
    /// Rule 8: the row last jumped to, until the reader scrolls.
    jumped: Option<String>,
    /// Moves waiting for the next frame.
    moves: Vec<Move>,
}

impl Scroll {
    #[must_use]
    pub const fn follow(&self) -> Follow {
        self.follow
    }

    #[must_use]
    pub const fn saved(&self) -> &Position {
        &self.saved
    }

    /// Whether to offer the reader a way back to the end: they are reading,
    /// and it is out of sight.
    #[must_use]
    pub const fn offers_end(&self) -> bool {
        self.away && matches!(self.follow, Follow::Reading)
    }

    /// The row the reader jumped to and has not scrolled away from. The
    /// view may have stopped short of it: the last messages of a chat
    /// cannot reach the top.
    #[must_use]
    pub fn jumped(&self) -> Option<&str> {
        self.jumped.as_deref()
    }

    /// Rule 1, first half: the chat is about to come on screen.
    pub const fn shown(&mut self) {
        self.restore = true;
        self.last_offset = None;
    }

    /// Rule 1 for a chat an earlier run of the app was reading at `anchor`.
    pub fn left_at(&mut self, anchor: Anchor) {
        self.follow = Follow::Reading;
        self.saved = Position::At(anchor);
    }

    /// The viewport reported. Returns the moves to make now, and whether to
    /// read the row at the top (rule 10; answer with [`Scroll::anchored`]).
    /// `has_row` says whether a row is still in the chat.
    pub fn report(&mut self, report: Report, has_row: impl Fn(&str) -> bool) -> (Vec<Move>, bool) {
        let previous = self.last_offset.replace(report.offset);
        self.away = report.max - report.offset > NEAR_END;
        if std::mem::take(&mut self.restore) {
            return (vec![self.restore_move(has_row)], false);
        }
        let mut moves = Vec::new();
        if report.cause == Cause::Reader {
            let towards_start = previous.is_some_and(|before| before - report.offset > SCROLL_SLOP);
            let gap = report.max - report.offset;
            if towards_start {
                self.follow = Follow::Reading;
            } else if gap <= NEAR_END {
                if self.follow == Follow::Reading && gap > SCROLL_SLOP {
                    moves.push(Move::SettleAtEnd);
                }
                self.follow = Follow::End;
            } else {
                self.follow = Follow::Reading;
            }
            // The reader has taken over: a pending hold would fight them.
            self.held = None;
            self.jumped = None;
            self.landing = None;
        } else if report.max - report.offset <= SCROLL_SLOP
            && self.follow == Follow::Reading
            && let Some(anchor) = self.landing.take()
        {
            return (vec![Move::ToAnchor(anchor)], false);
        }
        if self.follow == Follow::End {
            self.saved = Position::End;
        }
        (moves, self.follow == Follow::Reading)
    }

    fn restore_move(&mut self, has_row: impl Fn(&str) -> bool) -> Move {
        match &self.saved {
            Position::At(anchor) if has_row(&anchor.row) => {
                self.follow = Follow::Reading;
                self.landing = Some(anchor.clone());
                Move::ToAnchor(anchor.clone())
            }
            Position::At(_) | Position::End => {
                self.follow = Follow::End;
                self.saved = Position::End;
                Move::ToEnd
            }
        }
    }

    /// Rule 10: the row at the top of the view, as just read.
    pub fn anchored(&mut self, anchor: Option<Anchor>) {
        if self.follow == Follow::Reading
            && let Some(anchor) = anchor
        {
            self.saved = Position::At(anchor);
        }
    }

    /// Rules 6 and 7, second half: the chat's rows changed.
    pub fn rows_changed(&mut self) {
        if let Some(anchor) = self.held.take() {
            self.moves.push(Move::ToAnchor(anchor));
        } else if self.follow == Follow::End {
            self.moves.push(Move::ToEnd);
        }
    }

    /// The read that a hold was waiting for brought nothing new.
    pub fn release_hold(&mut self) {
        self.held = None;
    }

    /// Rule 7, first half: older rows were asked for while `anchor` was at
    /// the top of the view.
    pub fn hold(&mut self, anchor: Option<Anchor>) {
        self.follow = Follow::Reading;
        if let Some(anchor) = &anchor {
            self.saved = Position::At(anchor.clone());
        }
        self.held = anchor;
    }

    /// Rule 8.
    pub fn jump_to(&mut self, row: String) {
        self.follow = Follow::Reading;
        self.held = None;
        self.landing = None;
        self.jumped = Some(row.clone());
        // An anchor, not a key to scroll to: the row may be far off screen,
        // where a virtual list has not built it.
        let top = Anchor { row, offset: 0.0 };
        self.saved = Position::At(top.clone());
        self.moves.push(Move::ToAnchor(top));
    }

    /// Rule 9.
    pub fn return_to_end(&mut self) {
        self.follow = Follow::End;
        self.saved = Position::End;
        self.held = None;
        self.landing = None;
        self.jumped = None;
        self.moves.push(Move::ToEnd);
    }

    /// Take the moves waiting for this frame.
    pub fn take_moves(&mut self) -> Vec<Move> {
        std::mem::take(&mut self.moves)
    }

    #[must_use]
    pub const fn has_moves(&self) -> bool {
        !self.moves.is_empty()
    }
}
