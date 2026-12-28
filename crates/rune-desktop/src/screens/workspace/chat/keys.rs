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

/// The button that goes back to the end of a chat.
#[must_use]
pub fn to_end(thread_id: i64) -> String {
    format!("chat-to-end-{thread_id}")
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

/// A row's text, by row id.
#[must_use]
pub fn prose(id: &str) -> String {
    format!("{}-text", row(id))
}

/// The button that copies part `what` of a row, by row id.
#[must_use]
pub fn copy(id: &str, what: &str) -> String {
    format!("{}-copy-{what}", row(id))
}

/// The bubble around a sent message, by row id.
#[must_use]
pub fn bubble(id: &str) -> String {
    format!("{}-bubble", row(id))
}

/// The button that opens and closes a card.
#[must_use]
pub fn card_toggle(id: &str) -> String {
    format!("{}-toggle", row(id))
}

/// The icon a card leads with: what kind of thing was done.
#[must_use]
pub fn card_glyph(id: &str) -> String {
    format!("{}-glyph", row(id))
}

/// The spinner that stands where a card's icon does while it runs.
#[must_use]
pub fn card_working(id: &str) -> String {
    format!("{}-working", row(id))
}

/// What an open card shows.
#[must_use]
pub fn card_body(id: &str) -> String {
    format!("{}-body", row(id))
}

/// "Show earlier actions" in a subagent's card.
#[must_use]
pub fn earlier_actions(id: &str) -> String {
    format!("{}-earlier", row(id))
}

/// One picture of a row.
#[must_use]
pub fn picture(id: &str, index: usize) -> String {
    format!("{}-picture-{index}", row(id))
}

/// The dialog that shows one picture large, and what is in it.
#[must_use]
pub fn viewer(thread_id: i64) -> String {
    format!("chat-viewer-{thread_id}")
}

#[must_use]
pub fn viewer_part(thread_id: i64, part: &str) -> String {
    format!("{}-{part}", viewer(thread_id))
}

/// The banner holding a permission or a question.
#[must_use]
pub fn prompt(thread_id: i64) -> String {
    format!("chat-prompt-{thread_id}")
}

/// The button that folds that banner to one line and opens it again.
#[must_use]
pub fn prompt_fold(thread_id: i64) -> String {
    format!("chat-prompt-{thread_id}-fold")
}

/// The field for the reader's own answer to a question.
#[must_use]
pub fn prompt_other(thread_id: i64) -> String {
    format!("chat-prompt-{thread_id}-other")
}

/// The arrow back to the question before.
#[must_use]
pub fn prompt_previous(thread_id: i64) -> String {
    format!("chat-prompt-{thread_id}-previous")
}

/// The card holding a plan that waits for approval.
#[must_use]
pub fn plan(thread_id: i64) -> String {
    format!("chat-plan-{thread_id}")
}

/// The find bar of a chat.
#[must_use]
pub fn find(thread_id: i64) -> String {
    format!("chat-find-{thread_id}")
}

/// The find bar's search field.
#[must_use]
pub fn find_input(thread_id: i64) -> String {
    format!("chat-find-{thread_id}-input")
}

/// The line beside a subagent's rows, which closes the card.
#[must_use]
pub fn nested_line(row: &str) -> String {
    format!("chat-nested-line-{row}")
}

/// The button that opens a subagent's work in a tab.
#[must_use]
pub fn open_in_tab(row: &str) -> String {
    format!("chat-open-tab-{row}")
}

/// The viewport of a subagent's tab.
#[must_use]
pub fn subagent(row: &str) -> String {
    format!("chat-subagent-{row}")
}
