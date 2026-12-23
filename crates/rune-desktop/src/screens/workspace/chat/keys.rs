//! Element keys for a chat. Scroll moves find their targets by these, so
//! views and `update` take them from here and never spell them twice.

/// The scroll viewport of a chat.
#[must_use]
pub fn scroll(thread_id: i64) -> String {
    format!("chat-scroll-{thread_id}")
}

/// The virtual list of a chat's rows.
#[must_use]
pub fn rows(thread_id: i64) -> String {
    format!("chat-rows-{thread_id}")
}

/// One row. A `/` would read as a path separator in a key, so it is
/// replaced.
#[must_use]
pub fn row(id: &str) -> String {
    format!("row-{}", id.replace('/', "_"))
}

/// The message rail of a chat.
#[must_use]
pub fn rail(thread_id: i64) -> String {
    format!("chat-rail-{thread_id}")
}

/// One rail tick, by the index of its first message.
#[must_use]
pub fn rail_tick(thread_id: i64, mark: usize) -> String {
    format!("chat-rail-{thread_id}-tick-{mark}")
}
