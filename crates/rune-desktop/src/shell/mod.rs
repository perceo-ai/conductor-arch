//! The window frame: sidebar on the left, the current screen on the right,
//! the title bar row across the top of the sidebar, and the overlays any
//! screen can raise: the command palette, the shortcut list, shortcut hints
//! and confirmations.

mod caption;
mod confirm;
mod hints;
#[cfg(test)]
mod inventory_bench_tests;
mod keys;
pub mod palette;
pub mod shortcuts;
pub mod sidebar;
#[cfg(test)]
mod sweep_tests;
#[cfg(test)]
mod tests;
mod titlebar;
mod view;

pub use keys::on_key;
pub use view::view;
