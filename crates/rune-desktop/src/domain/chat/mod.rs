//! What a chat's records mean, as typed values.
//!
//! The daemon projects a chat into flat rows whose class, status and stream
//! state travel as strings. They are decoded here, once, into [`Row`]s that
//! the timeline lists and the row views draw. Nothing outside this module
//! compares a render class as text.
//!
//! - [`row`]: the row model. Start here if you draw rows.
//! - [`timeline`]: turning one projection into the rows to show.
//! - [`card`]: what an event row says, read out of its title and body.
//! - [`generation`]: whether the agent is producing output.
//! - [`busy`]: whether the chat as a whole is working, and when it stops.
//! - [`quote`]: the markdown of what is selected in a message.
//! - [`rail`]: the index of the reader's own messages.
//! - [`text`]: what part of a message body a person should see.
//! - [`ask`]: what a pending question, permission or plan is.
//! - [`search`]: find in chat, over the whole stored history.
//! - [`thread`]: a chat as a workspace lists it.
//! - [`tab`]: a chat as its tab shows it.
//! - [`context`]: background attached to a new chat's first message.
//! - [`tunables`]: every number that tunes how a chat behaves.

pub mod ask;
pub mod busy;
pub mod card;
pub mod context;
pub mod effort;
pub mod generation;
pub mod quote;
pub mod rail;
pub mod row;
pub mod search;
pub mod tab;
pub mod table;
pub mod text;
pub mod thread;
pub mod timeline;
pub mod tunables;

pub use ask::AskKind;
pub use effort::Effort;
pub use generation::{Generation, SessionFacts, generation};
pub use row::{Row, RowImage, RowKind, RowOrigin, RowShape, RowStatus, Speaker, StreamState};
pub use tab::{TabFacts, TabMark};
pub use thread::{Approval, Plan, ThreadFacts};
pub use timeline::{Spacing, Timeline};
