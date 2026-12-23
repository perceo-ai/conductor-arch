//! Every number that tunes the composer, in one place.

/// Pasted text longer than this becomes a file chip rather than filling the
/// input, in characters.
pub const PASTE_AS_FILE_OVER: usize = 2000;

/// The largest pasted file or image that is attached, in bytes (25 MiB).
pub const ATTACHMENT_MAX_BYTES: u64 = 25 * 1024 * 1024;

/// How many workspace paths a file mention searches.
pub const PATHS_SEARCHED: usize = 1000;

/// How many rows a mention menu offers.
pub const MENU_ROWS: usize = 8;

/// A command query this long also searches descriptions.
pub const DESCRIPTION_QUERY_MIN: usize = 3;

/// The input grows from this many lines to this many, then scrolls.
pub const INPUT_ROWS: (usize, usize) = (1, 6);

/// A queued message shows this many lines before it is cut.
pub const QUEUED_LINES: usize = 3;
