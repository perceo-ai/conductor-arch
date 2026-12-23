//! Every number that tunes how a chat behaves, in one place. Sizes a person
//! sees (the rail's pitch, the reading measure) are theme tokens instead.

/// How many of a chat's newest top-level rows are asked for at first, and
/// so how far back it scrolls before "Show earlier messages" appears.
pub const WINDOW_SIZE: usize = 2_000;

/// How many older rows each "Show earlier messages" adds.
pub const WINDOW_STEP: usize = 2_000;

/// How many of a subagent's rows an open card shows, and how many more each
/// "show earlier" inside it adds.
pub const NESTED_WINDOW: usize = 50;

/// The shortest gap, in seconds, between two reads of the same chat. A
/// streaming turn announces a change per token; this is what keeps the app
/// from re-reading the chat for each one.
pub const PULL_INTERVAL: f64 = 0.25;

/// After this many seconds of "Starting", say "Still starting".
pub const SLOW_START: f64 = 15.0;

/// A reader within this many points of the end counts as at the end.
pub const NEAR_END: f64 = 80.0;

/// A scroll towards the start smaller than this is noise, not intent.
pub const SCROLL_SLOP: f64 = 1.0;

/// The rail is noise on a short chat: below this many messages it hides.
pub const RAIL_MIN_MESSAGES: usize = 4;

/// How much of a message the rail's tooltip and label quote.
pub const RAIL_PREVIEW_CHARS: usize = 140;

/// How much of a row a screen reader hears before the row's own text.
pub const ROW_LABEL_CHARS: usize = 80;

/// Pictures up to this many bytes load as soon as their row is on screen;
/// larger ones wait to be asked for.
pub const IMAGE_AUTO_LOAD_BYTES: usize = 2 * 1024 * 1024;

/// How often, in seconds, a picture that is still decoding is looked at
/// again.
pub const IMAGE_POLL: f64 = 0.05;

/// A copy that spans more rows than this takes each row's source text and
/// not the text as drawn, so the rows between need not be built.
pub const COPY_FROM_SOURCE_ROWS: usize = 200;

/// After a question or permission prompt takes keyboard focus, its
/// shortcut keys are ignored for this many seconds. A key already on its
/// way to whatever had focus must not answer a prompt nobody has read.
pub const PROMPT_KEY_GRACE: f32 = 0.4;

/// How long the find bar waits after a keystroke before it searches.
pub const FIND_DEBOUNCE: f32 = 0.15;

/// While the find bar is open and the chat is changing, the whole history
/// is read again at most this often, in seconds.
pub const FIND_RESCAN: f32 = 1.0;

/// How many rows older than a match are asked for along with it, so the
/// match is not the very first row on screen.
pub const FIND_MARGIN: usize = 20;
