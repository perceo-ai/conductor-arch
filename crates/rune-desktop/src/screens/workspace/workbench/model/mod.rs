//! The layout model: a binary tree of splits whose leaves are tab groups of
//! panels. Pure data and pure functions; nothing here draws or talks to the
//! daemon.
//!
//! - [`tree`] is the shape, [`ops`] every change to it. Each operation
//!   leaves the tree valid: no empty leaf, no panel twice, at least one leaf
//!   open, every ratio inside its limits.
//! - [`wire`] reads and writes the stored form, which Electron clients share.
//! - [`presets`] holds the built-in layouts and the list a menu shows.
//! - [`drop`] turns a pointer position into where a dragged panel would land.
//! - [`sizing`] says how small each subtree may get.
//! - [`limits`] is every threshold, in one place.

pub mod drop;
pub mod limits;
mod ops;
pub mod panel;
pub mod presets;
pub mod sizing;
pub mod tree;
pub mod wire;

pub use drop::{Drop, Edge, Place};
pub use ops::{Move, clamp_ratio};
pub use panel::{PanelId, PanelKind};
pub use presets::Preset;
pub use tree::{Direction, Display, Layout, Leaf, Node, Split};

#[cfg(test)]
mod tests;
