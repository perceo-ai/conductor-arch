//! Every number that tunes the composer, in one place.

/// Pasted text longer than this becomes a file chip rather than filling the
/// input, in characters.
pub const PASTE_AS_FILE_OVER: usize = 2000;

/// A quote's chip shows this many characters of it.
pub const QUOTE_LABEL_CHARS: usize = 40;

/// The largest pasted file or image that is attached, in bytes (25 MiB).
pub const ATTACHMENT_MAX_BYTES: u64 = 25 * 1024 * 1024;

/// How many rows a mention menu offers.
pub const MENU_ROWS: usize = 8;

/// `@terminal` is offered once this many of its letters are typed: fewer
/// are more often the start of a file's name.
pub const TERMINAL_QUERY_MIN: usize = 3;

/// The most lines of a terminal that go with a message.
pub const TERMINAL_LINES: usize = 500;

/// A command query this long also searches descriptions.
pub const DESCRIPTION_QUERY_MIN: usize = 3;

/// The input grows from this many lines to this many, then scrolls.
pub const INPUT_ROWS: (usize, usize) = (1, 6);

/// A queued message shows this many lines before it is cut.
pub const QUEUED_LINES: usize = 3;

/// An unsent message is saved this long after it changes, in seconds, once
/// however much is typed in that time.
pub const DRAFT_SAVED_AFTER: f32 = 1.0;

/// A message counts as being written for this long after it last changed, in
/// seconds. An app update is not offered in that time.
pub const WRITING_FOR: f32 = 600.0;
