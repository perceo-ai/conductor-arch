//! The window frame: sidebar on the left, the current screen on the right,
//! the toolbar above it, and the app-wide keys.

mod caption;
mod keys;
pub mod sidebar;
mod view;

pub use keys::on_key;
pub use view::view;
