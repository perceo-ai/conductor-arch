//! Where the keyboard goes when the button it is on goes away: to the
//! message field, for every button in a chat. Left alone it slides to the
//! next button, and Return would then press one nobody chose.

use rune::{El, col};

use super::keys;

/// `control`, which gives the keyboard to chat `thread_id`'s message field
/// if it leaves the screen while it, or anything in it, has focus.
#[must_use]
pub fn to_message_field(thread_id: i64, control: El) -> El {
    control.focus_return(keys::input(thread_id))
}

/// A `control`, keyed `key`, that can be switched off where it stands. When
/// it is, or when it leaves the screen, the keyboard goes to the element
/// keyed `next`.
#[must_use]
pub fn while_on(control: El, key: String, on: bool, next: String) -> El {
    // Focus is handed on when an element leaves, so being on is one: the
    // box goes when the control is switched off, and the control stays.
    if on {
        col().key(format!("{key}-on")).focus_return(next).child(control.key(key))
    } else {
        control.key(key)
    }
}
