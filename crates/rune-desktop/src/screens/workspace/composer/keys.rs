//! Element keys for a composer. Focus moves and the mention menu find
//! their targets by these, so views and `update` take them from here.

/// The whole composer of a chat.
#[must_use]
pub fn region(thread_id: i64) -> String {
    format!("composer-{thread_id}")
}

/// The text input.
#[must_use]
pub fn input(thread_id: i64) -> String {
    format!("composer-input-{thread_id}")
}

/// The box around the input and its toolbar, which the mention menu hangs
/// from.
#[must_use]
pub fn frame(thread_id: i64) -> String {
    format!("composer-box-{thread_id}")
}

/// The mention menu.
#[must_use]
pub fn menu(thread_id: i64) -> String {
    format!("composer-menu-{thread_id}")
}

/// What the mention menu says about files that were not searched.
#[must_use]
pub fn menu_cut(thread_id: i64) -> String {
    format!("composer-menu-{thread_id}-cut")
}

/// One row of the mention menu.
#[must_use]
pub fn menu_row(thread_id: i64, row: usize) -> String {
    format!("composer-menu-{thread_id}-row-{row}")
}

/// One queued message.
#[must_use]
pub fn queued(queue_id: i64) -> String {
    format!("composer-queued-{queue_id}")
}

/// A button on one queued message. `action` is a word from this module.
#[must_use]
pub fn queued_action(queue_id: i64, action: &str) -> String {
    format!("composer-queued-{queue_id}-{action}")
}

pub const MOVE_UP: &str = "up";
pub const MOVE_DOWN: &str = "down";
pub const SEND_NOW: &str = "now";
pub const REMOVE: &str = "remove";
pub const EDIT: &str = "edit";

/// A control in the toolbar. `control` is a word from this module.
#[must_use]
pub fn control(thread_id: i64, control: &str) -> String {
    format!("composer-{control}-{thread_id}")
}

pub const MODEL: &str = "model";
pub const EFFORT: &str = "effort";
pub const FAST: &str = "fast";
pub const PLAN: &str = "plan";
pub const ASK: &str = "ask";
pub const SEND: &str = "send";
pub const STOP: &str = "stop";
pub const CONTEXT: &str = "context";
pub const WAITING: &str = "waiting";
pub const BANNER: &str = "banner";
pub const LIMIT: &str = "limit";
pub const CONTINUE: &str = "continue";
pub const TAKE_BACK: &str = "take-back";
pub const CUT_OFF: &str = "cut-off";
pub const RESUME: &str = "resume";
pub const RESUME_ALL: &str = "resume-all";
pub const PREPARING: &str = "preparing";
pub const RESTART: &str = "restart";
pub const SIGN_IN: &str = "sign-in";
pub const DISMISS: &str = "dismiss";
pub const COPY_PROBLEM: &str = "copy-problem";
pub const TASKS: &str = "tasks";
pub const QUEUE: &str = "queue";

/// A part of one line of the background work. `part` is a word from this
/// module.
#[must_use]
pub fn task(row: &str, part: &str) -> String {
    format!("composer-task-{part}-{row}")
}

pub const ROW: &str = "row";
pub const SHOW: &str = "show";
pub const EDITING: &str = "editing";
pub const CANCEL_EDIT: &str = "cancel-edit";
