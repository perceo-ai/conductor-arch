//! The sidebar: pages, the filter, Archductors, and workspaces by repository.
//!
//! [`model`] decides what is listed (pure, tested without a window);
//! [`view`] draws it.

//! [`update`] is what its menus do, and [`handoff`] lists the doors into
//! parts of the app that are not rebuilt yet.

mod ask;
pub mod handoff;
mod machine;
pub mod menus;
pub mod model;
mod peeks;
mod repository;
mod rows;
mod state;
pub mod update;
mod view;

pub use state::State;
pub use update::load_machines;
pub use view::view;

#[cfg(test)]
mod tests;
