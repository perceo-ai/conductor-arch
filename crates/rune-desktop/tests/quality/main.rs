//! Source checks that enforce `docs/rune/QUALITY.md`. They read this crate's
//! own files, so they run in milliseconds and need nothing built but
//! themselves.

// Checks fail by panicking, and read files that are known to exist.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod copy_style;
mod daemon_uses_core;
mod icons_listed;
mod no_raw_literals;
mod old_names;
mod parity_checklist;
mod screens_have_tests;
mod support;
