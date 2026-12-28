//! Pointer, focus and clock control for the harness: what overlay tests
//! need beyond clicking a key.

use rune::{Mods, PhysicalInput};

use super::Harness;

impl Harness {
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

    /// Click the element with this key while holding modifier keys.
    pub fn click_with(&mut self, key: &str, mods: Mods) {
        self.settle();
        let (x, y) = self.center(key);
        self.runtime.physical_input(PhysicalInput::Modifiers(mods));
        self.click_at(x, y);
        self.runtime
            .physical_input(PhysicalInput::Modifiers(Mods::default()));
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

    /// What has been announced to screen readers since the last call.
    pub fn announcements(&mut self) -> Vec<String> {
        self.runtime
            .take_announcements()
            .into_iter()
            .map(|(text, _)| text)
            .collect()
    }
}

impl Harness {
    /// Press a key by where it sits on the keyboard, which is how a shortcut
    /// recorder listens. [`Harness::press`] sends the character instead.
    pub fn press_physical(&mut self, key: rune::PhysicalKeyCode, mods: rune::Mods) {
        self.runtime.physical_input(rune::PhysicalInput::Key {
            key,
            mods,
            pressed: true,
            repeat: false,
            text: None,
            consumed_mods: rune::Mods::default(),
        });
        self.settle();
    }
}
