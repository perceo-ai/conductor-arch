//! Screens that are registered but not built yet.

pub const NOT_BUILT: &str = "This screen is not built yet";

/// The line naming what will go here.
#[must_use]
pub fn detail(screen: &str) -> String {
    format!("{screen} is coming to the new Archductor app.")
}
