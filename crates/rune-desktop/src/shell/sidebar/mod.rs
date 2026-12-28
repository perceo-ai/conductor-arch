//! The sidebar: pages, the search row, Archductors, and workspaces by repository.
//!
//! [`model`] decides what is listed (pure, tested without a window);
//! [`view`] draws it.

//! [`update`] is what its menus do, and [`handoff`] lists the doors into
//! the dialogs, machines and panes that other modules own.

mod arrange;
mod ask;
mod avatars;
mod drag;
pub mod handoff;
mod heading;
mod machine;
mod marks;
pub mod menus;
pub mod model;
mod peeks;
mod repository;
mod rows;
mod section;
mod selection;
mod several;
mod state;
pub mod update;
mod view;

pub use avatars::{Avatars, load as load_avatars, poll as poll_avatars};
pub use selection::clear as clear_selection;
pub use state::State;
pub use update::load_machines;
pub use view::view;

#[cfg(test)]
mod tests;
