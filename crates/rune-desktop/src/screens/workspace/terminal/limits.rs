//! The dock's fixed numbers, each named once.

/// The most terminals one workspace can have open.
pub const MAX_TERMINALS: usize = 6;

/// How often the run script's log is read while the script is live, in
/// seconds. The daemon does not announce new output, so the dock asks.
pub const RUN_LOG_POLL_SECONDS: f64 = 1.5;

/// How many lines of history a terminal keeps when no setting says otherwise.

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
