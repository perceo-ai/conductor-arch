//! The sidebar: pages, the filter, Archductors, and workspaces by repository.
//!
//! [`model`] decides what is listed (pure, tested without a window);
//! [`view`] draws it.

pub mod model;
mod rows;
mod view;

pub use view::view;

#[cfg(test)]
mod tests;
