//! Pointer, focus and clock control for the harness: what overlay tests
//! need beyond clicking a key.

use super::Harness;

impl Harness {
    /// The key of the element that has keyboard focus.
    #[must_use]
    pub fn focused(&self) -> Option<String> {
        self.runtime.presented_focus_key().map(str::to_owned)
    }

    /// The centre of the element with this key, in window points.
    ///
    /// # Panics
    /// When nothing on screen has that key.
    #[must_use]
    pub fn center(&self, key: &str) -> (f32, f32) {
        self.runtime
            .find(key)
            .unwrap_or_else(|| panic!("{key:?} is not on screen; have {:?}", self.keys()))
    }

    /// Rest the pointer on the element with this key.
    pub fn hover(&mut self, key: &str) {
        self.settle();
        let (x, y) = self.center(key);
        self.move_pointer(x, y);
    }

    /// Move the pointer to a point in the window.
    pub fn move_pointer(&mut self, x: f32, y: f32) {
        self.runtime.pointer_move(x, y);
        self.settle();
    }

    /// Press and release the primary button at a point in the window.
    pub fn click_at(&mut self, x: f32, y: f32) {
        self.runtime.pointer_move(x, y);
        self.runtime.pointer_down(x, y);
        self.runtime.pointer_up(x, y);
        self.settle();
    }

    /// Press the primary button at a point and hold it, to start a drag.
    /// Move with [`Harness::move_pointer`]; let go with
    /// [`Harness::release_at`].
    pub fn press_at(&mut self, x: f32, y: f32) {
        self.runtime.pointer_move(x, y);
        self.runtime.pointer_down(x, y);
        self.settle();
    }

    /// Let go of the primary button at a point.
    pub fn release_at(&mut self, x: f32, y: f32) {
        self.runtime.pointer_move(x, y);
        self.runtime.pointer_up(x, y);
        self.settle();
    }

    /// Right-click the element with this key.
    pub fn secondary_click(&mut self, key: &str) {
        self.settle();
        let (x, y) = self.center(key);
        self.secondary_click_at(x, y);
    }

    /// Right-click a point in the window.
    pub fn secondary_click_at(&mut self, x: f32, y: f32) {
        self.runtime.pointer_move(x, y);
        self.runtime.secondary_down(x, y);
        self.runtime.secondary_up(x, y);
        self.settle();
    }

    /// Turn the wheel at a point in the window.
    pub fn wheel_at(&mut self, x: f32, y: f32, delta: f32) {
        self.runtime.wheel(x, y, delta);
        self.settle();
    }

    /// Give keyboard focus to the element with this role and name, as Tab
    /// would.
    pub fn focus_by_role(&mut self, role: &str, name: &str) {
        self.settle();
        self.runtime.focus_by_role(role, name);
        self.settle();
    }

    /// Click the element with this role and name.
    pub fn click_role(&mut self, role: &str, name: &str) {
        self.settle();
        self.runtime.click_by_role(role, name);
        self.settle();
    }

    /// Let this many seconds pass on the app's clock.
    pub fn advance(&mut self, seconds: f64) {
        self.runtime.frame(seconds);
        self.settle();
    }

    /// What has been announced to screen readers since the last call.
    pub fn announcements(&mut self) -> Vec<String> {
        self.runtime
            .take_announcements()
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }
}
