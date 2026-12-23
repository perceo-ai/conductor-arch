//! Running the app without a window or a daemon.
//!
//! [`Harness`] builds the real app against a [`FakeDaemon`], then lets a test
//! click, type, push daemon events, read the element tree and write a PNG.
//! [`fixtures`] is the sample data it starts with. See
//! `docs/rune/ARCHITECTURE.md`, "Testing".
//!
//! This is test support that ships in the library (integration tests and
//! headless renders use it), so it may fail loudly where app code may not.
#![allow(clippy::panic, clippy::expect_used, clippy::missing_panics_doc)]

pub mod chat;
pub mod fixtures;
mod harness;
mod input;
pub mod scratch;
mod snapshot;
mod token_sheet;
mod tree;
mod windows;

pub use crate::daemon::fake::{FakeDaemon, FakeInventory};
pub use harness::{Harness, HarnessBuilder};
pub use token_sheet::{RenderedSheet, render_token_sheet};
pub use tree::Node;
