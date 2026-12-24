//! The dock's fixed numbers, each named once.

/// The most terminals one workspace can have open.
pub const MAX_TERMINALS: usize = 6;

/// How often the run script's log is read while the script is live, in
/// seconds. The daemon does not announce new output, so the dock asks.
pub const RUN_LOG_POLL_SECONDS: f64 = 1.5;

/// The smallest terminal worth telling a shell about. A dock dragged almost
/// shut would otherwise ask programs to draw in two columns.
pub const MIN_COLS: u16 = 20;
pub const MIN_ROWS: u16 = 4;

/// The most lines of the run log to keep for drawing. The daemon sends the
/// whole file each time; the tail is what a person reads.
pub const RUN_LOG_LINES: usize = 5_000;

/// Names the run-log timer among the app's timers, so re-arming it replaces
/// the earlier deadline instead of adding one.
pub const RUN_LOG_WAKE: rune::WakeKey = rune::WakeKey::new(0x5750_3138);

/// How wide a character cell is, as a multiple of the terminal font's size.
/// Fixed-width faces sit close to six tenths; the grid pins each character
/// to its cell, so a face that differs draws looser or tighter, never out
/// of line.
pub const CELL_ADVANCE: f32 = 0.6;

/// How strongly faint (SGR 2) output is drawn.
pub const FAINT_OPACITY: f32 = 0.6;

/// How many rows above and below what a terminal shows are drawn as well,
/// so that scrolling reaches rows that are already there. Rows farther off
/// draw nothing until the terminal is scrolled toward them.
pub const NEAR_MARGIN: usize = 128;

/// The rows that count as near the screen move in steps this size: one
/// change of state a step, not one a row.
pub const NEAR_STEP: usize = 64;

/// How many rows at the end of a terminal are always drawn, wherever it is
/// scrolled to: a terminal comes back on screen at its end, and has to
/// have something there in that frame. More rows than a dock shows.
pub const NEAR_END: usize = 256;
