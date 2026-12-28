//! Scrolling lists.

use rune::{El, ScrollSpec};

use crate::theme::size;

/// A list that scrolls inside its box.
pub trait ScrollFaded {
    /// Scroll up and down, and fade the edge that has more behind it. What
    /// is brought into view stops clear of the fade.
    #[must_use]
    fn scroll_faded(self) -> Self;
}

impl ScrollFaded for El {
    fn scroll_faded(self) -> Self {
        self.scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(size::SCROLL_FADE)
        .scroll_margin(size::SCROLL_FADE)
    }
}
