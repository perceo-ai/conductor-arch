//! Secondary windows in the harness: what is open, what one shows, and
//! pressing things inside it. A secondary window has its own element tree,
//! so nothing on [`Harness`] itself sees into it.

use std::path::PathBuf;

use rune::{Key, KeyEvent, Mods, Runtime};

use super::tree::Node;
use super::{Harness, snapshot};
use crate::state::AppState;

/// One sixtieth of a second: the step between settled frames.
const FRAME: f64 = 1.0 / 60.0;

fn settle(window: &mut Runtime<AppState>) {
    snapshot::prepare(window);
    window.frame(0.0);
    window.settle_all();
    window.frame(FRAME);
}

impl Harness {
    /// The keys of the secondary windows that are open, in open order.
    #[must_use]
    pub fn windows(&self) -> Vec<String> {
        self.runtime
            .shared_window_keys()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// Run `with` against the secondary window keyed `key`, settled.
    ///
    /// # Panics
    /// When no such window is open.
    pub fn in_window<R>(&mut self, key: &str, with: impl FnOnce(&mut Runtime<AppState>) -> R) -> R {
        self.settle();
        let open = self.windows();
        let result = self.runtime.with_window(key, |window| {
            settle(window);
            with(window)
        });
        self.settle();
        result.unwrap_or_else(|| panic!("no window {key:?} is open; open: {open:?}"))
    }

    /// The element tree of a secondary window, as assistive technology
    /// sees it.
    pub fn window_tree(&mut self, key: &str) -> Node {
        self.in_window(key, |window| Node::from_json(&window.accessibility_json()))
    }

    /// The accessibility tree of a secondary window as text, for asserting
    /// that something is nowhere in it.
    pub fn window_tree_text(&mut self, key: &str) -> String {
        self.in_window(key, |window| {
            rune::rune_json::to_string_pretty(&window.accessibility_json())
                .expect("the tree is valid JSON")
        })
    }

    /// Click the element keyed `element` in a secondary window.
    pub fn click_in_window(&mut self, key: &str, element: &str) {
        self.in_window(key, |window| {
            if let Err(error) = window.try_click(element) {
                panic!("cannot click {element:?} in window: {error:?}");
            }
        });
    }

    /// Press a key in a secondary window.
    pub fn press_in_window(&mut self, key: &str, pressed: Key) {
        self.in_window(key, |window| {
            window.key(KeyEvent {
                key: pressed,
                mods: Mods::default(),
            });
            // A key waits in the window's queue until its next frame. Run
            // that frame here, so what the key did (closing the window, say)
            // has happened by the time this returns.
            window.frame(FRAME);
        });
    }

    /// Render a secondary window to `target/rune-snapshots/<name>.png`.
    pub fn snapshot_window(&mut self, key: &str, name: &str) -> PathBuf {
        let (pixels, size) = self.in_window(key, snapshot::paint);
        let (texels, _) = pixels.as_chunks::<4>();
        assert!(
            texels.iter().any(|texel| Some(texel) != texels.first()),
            "snapshot {name:?} is one flat colour: nothing was drawn"
        );
        snapshot::write(name, &pixels, size)
    }
}
