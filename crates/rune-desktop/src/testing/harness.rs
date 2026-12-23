//! The test harness: the real app, a fake daemon, no window.

use std::path::PathBuf;

use archductor_core::archcar::protocol::ArchcarEvent;
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx};

use super::tree::Node;
use super::{fixtures, snapshot};
use crate::app::{self, Launch};
use crate::daemon::fake::FakeDaemon;
use crate::settings::PrefsStore;
use crate::state::{AppState, Route};
use crate::theme::{Rgba, size};
use crate::update::{Msg, update};

/// One sixtieth of a second: the step between settled frames.
const FRAME: f64 = 1.0 / 60.0;

/// Configure a [`Harness`] before it starts.
pub struct HarnessBuilder {
    daemon: FakeDaemon,
    size: (f32, f32),
    dark: bool,
    scale: f32,
    route: Option<Route>,
    prefs: PrefsStore,
}

impl HarnessBuilder {
    /// Draw in the light theme.
    #[must_use]
    pub const fn light(mut self) -> Self {
        self.dark = false;
        self
    }

    /// The window size in points.
    #[must_use]
    pub const fn size(mut self, width: f32, height: f32) -> Self {
        self.size = (width, height);
        self
    }

    /// Device pixels per point. Snapshots grow with it; the default is 1.
    #[must_use]
    pub const fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Run against this daemon instead of one serving the fixtures.
    #[must_use]
    pub fn daemon(mut self, daemon: FakeDaemon) -> Self {
        self.daemon = daemon;
        self
    }

    /// Keep preferences in this store instead of nowhere, to test what
    /// survives a restart: start a second harness on the same file.
    #[must_use]
    pub fn prefs(mut self, store: PrefsStore) -> Self {
        self.prefs = store;
        self
    }

    /// Open on this route.
    #[must_use]
    pub fn route(mut self, route: Route) -> Self {
        self.route = Some(route);
        self
    }

    /// Start the app and let it load.
    #[must_use]
    pub fn start(self) -> Harness {
        let app = app::build(Launch {
            prefs: self.prefs,
            ..Launch::fake(&self.daemon)
        });
        let mut runtime = app.headless_runtime(self.size, Env::new(self.dark, self.scale));
        snapshot::prepare(&mut runtime);
        let mut harness = Harness {
            daemon: self.daemon,
            runtime,
            held: None,
        };
        harness.settle();
        if let Some(route) = self.route {
            harness.dispatch(Msg::Navigate(route));
        }
        harness
    }
}

/// The running app. `daemon` is the fake it talks to: change its inventory,
/// script its answers, and read back what the app asked for.
pub struct Harness {
    pub daemon: FakeDaemon,
    pub(super) runtime: Runtime<AppState>,
<<<<<<< HEAD
=======
    /// Where the pointer is holding a drag, between `drag_start` and
    /// `drag_end`.
    held: Option<(f32, f32)>,
>>>>>>> origin/main
}

impl Harness {
    /// The app on the fixture inventory: dark, default window size.
    #[must_use]
    pub fn new() -> Self {
        Self::builder().start()
    }

    #[must_use]
    pub fn builder() -> HarnessBuilder {
        HarnessBuilder {
            daemon: FakeDaemon::with_inventory(fixtures::inventory()),
            size: size::WINDOW_DEFAULT,
            dark: true,
            scale: 1.0,
            route: None,
            prefs: PrefsStore::memory(),
        }
    }

    #[must_use]
    pub const fn state(&self) -> &AppState {
        &self.runtime.state
    }

    /// Run frames until daemon answers have landed and motion has finished.
    pub fn settle(&mut self) {
        // An answer can trigger another request, whose answer lands a frame
        // later; a few rounds cover every chain the app has.
        for _ in 0..4 {
            self.runtime.frame(0.0);
            self.runtime.settle_all();
            self.runtime.frame(FRAME);
            self.runtime.frame(FRAME);
        }
    }

    /// Let `seconds` pass on the app's clock, so timers come due.
    pub fn advance(&mut self, seconds: f64) {
        self.runtime.frame_after_gap(seconds);
        self.settle();
    }

    /// Resize the window, in points.
    pub fn resize(&mut self, width: f32, height: f32) {
        let scale = self.runtime.env().scale;
        self.runtime.set_viewport((width, height), scale);
        self.settle();
    }

    /// Give keyboard focus to the element with this key.
    pub fn focus(&mut self, key: &str) {
        let key = key.to_owned();
        self.runtime
            .update(move |_: &mut AppState, tx: &mut Tx| tx.focus(key, true));
        self.settle();
    }

    /// The key of the element with keyboard focus.
    #[must_use]
    pub fn focused(&self) -> Option<String> {
        self.runtime.presented_focus_key().map(str::to_owned)
    }

    /// Send a shell message, as a view handler would.
    pub fn dispatch(&mut self, msg: Msg) {
        self.change(|state| update(state, msg));
    }

    /// Change state directly: for a screen's own `update`, or test setup.
    pub fn change(&mut self, change: impl FnOnce(&mut AppState)) {
        self.runtime
            .update(|state: &mut AppState, _: &mut Tx| change(state));
        self.settle();
    }

    /// Change state as a handler that also talks to the window would: with
    /// the transaction that opens links and dialogs.
    pub fn change_with(&mut self, change: impl FnOnce(&mut AppState, &mut Tx)) {
        self.runtime.update(change);
        self.settle();
    }

    /// The headless runtime, for what the harness has no call of its own:
    /// window state (`set_maximized`) and what the app asked the operating
    /// system for (`take_url_requests`, `file_dialog`).
    pub const fn runtime(&mut self) -> &mut Runtime<AppState> {
        &mut self.runtime
    }

    /// Deliver a daemon event, as the live event stream would.
    pub fn emit(&mut self, event: ArchcarEvent) {
        self.dispatch(Msg::Daemon(Box::new(event)));
    }

    /// Click the element with this key.
    pub fn click(&mut self, key: &str) {
        self.settle();
        if let Err(error) = self.runtime.try_click(key) {
            panic!(
                "cannot click {key:?}: {error:?}\nkeys on screen: {:?}",
                self.keys()
            );
        }
        self.settle();
    }

    /// Click the element with this key, then type into it.
    pub fn type_into(&mut self, key: &str, text: &str) {
        self.click(key);
        self.press(Key::Text(text.to_owned()), Mods::default());
    }

    /// Press a key, with modifiers.
    pub fn press(&mut self, key: Key, mods: Mods) {
        self.runtime.key(KeyEvent { key, mods });
        self.settle();
    }

    /// What the app last put on the clipboard, if it has since the last
    /// call. Nothing reaches the real clipboard in a test.
    pub fn take_copied(&mut self) -> Option<String> {
        self.settle();
        self.runtime
            .take_copy_request()
            .as_deref()
            .map(str::to_owned)
    }

    /// The middle of the element with this key, in points.
    fn middle_of(&self, key: &str) -> (f32, f32) {
        self.runtime.find(key).unwrap_or_else(|| {
            panic!(
                "nothing with key {key:?}\nkeys on screen: {:?}",
                self.keys()
            )
        })
    }

    /// Press on the element with this key and start dragging it, without
    /// letting go. Follow with [`Self::drag_to`] and [`Self::drag_end`].
    pub fn drag_start(&mut self, key: &str) {
        self.settle();
        let (left, top) = self.middle_of(key);
        self.runtime.pointer_move(left, top);
        self.runtime.pointer_down(left, top);
        // Far enough to count as a drag and not a press.
        for step in 1..=4_u8 {
            let moved = f32::from(step) * size::ICON;
            self.runtime.pointer_move(left + moved, top + moved);
            self.runtime.frame(FRAME);
        }
        self.held = Some((left + 4.0 * size::ICON, top + 4.0 * size::ICON));
        self.runtime.frame(FRAME);
    }

    /// Move what is being dragged over the element with this key.
    pub fn drag_to(&mut self, key: &str) {
        let (left, top) = self.middle_of(key);
        self.runtime.pointer_move(left, top);
        self.runtime.frame(FRAME);
        self.runtime.frame(FRAME);
        self.held = Some((left, top));
    }

    /// Let go of what is being dragged, where it is.
    pub fn drag_end(&mut self) {
        let (left, top) = self.held.take().expect("nothing is being dragged");
        self.runtime.pointer_up(left, top);
        self.settle();
    }

    /// Give the window the focus, or take it away.
    pub fn set_window_focused(&mut self, focused: bool) {
        self.runtime.window_focus(focused);
        self.settle();
    }

    /// Whether an element with this key is on screen.
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.runtime.find(key).is_some()
    }

    /// Every key on screen, for failure messages and exploration.
    #[must_use]
    pub fn keys(&self) -> Vec<String> {
        self.runtime
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .collect()
    }

    /// Every piece of text on screen, top to bottom.
    #[must_use]
    pub fn texts(&self) -> Vec<String> {
        self.runtime
            .elements()
            .into_iter()
            .filter_map(|element| element.text)
            .collect()
    }

    #[must_use]
    pub fn has_text(&self, text: &str) -> bool {
        self.texts().iter().any(|have| have == text)
    }

    /// The element tree as assistive technology sees it.
    #[must_use]
    pub fn tree(&self) -> Node {
        Node::from_json(&self.runtime.accessibility_json())
    }

    /// Write the element tree to `target/rune-snapshots/<name>.tree.json`
    /// and return it, so a test can assert on what it just dumped.
    pub fn dump_tree(&self, name: &str) -> Node {
        let json = self.runtime.accessibility_json();
        let text = rune::rune_json::to_string_pretty(&json).expect("the tree is valid JSON");
        let path = snapshot::directory().join(format!("{name}.tree.json"));
        std::fs::create_dir_all(snapshot::directory()).expect("create the snapshot directory");
        std::fs::write(&path, text)
            .unwrap_or_else(|error| panic!("could not write {}: {error}", path.display()));
        Node::from_json(&json)
    }

    /// Render the window to `target/rune-snapshots/<name>.png` and return
    /// the path. Fails if the frame came out blank.
    pub fn snapshot(&mut self, name: &str) -> PathBuf {
        self.settle();
        let (pixels, size) = snapshot::paint(&mut self.runtime);
        let (texels, _) = pixels.as_chunks::<4>();
        assert!(
            texels.iter().any(|texel| Some(texel) != texels.first()),
            "snapshot {name:?} is one flat colour: nothing was drawn"
        );
        snapshot::write(name, &pixels, size)
    }

    /// The colour drawn at a point, in points from the window's top left.
    #[must_use]
    pub fn pixel(&mut self, left: f32, top: f32) -> Rgba {
        self.settle();
        let (pixels, (width, height)) = snapshot::paint(&mut self.runtime);
        let scale = self.runtime.env().scale;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (column, line) = ((left * scale) as usize, (top * scale) as usize);
        assert!(
            column < width as usize && line < height as usize,
            "({left}, {top}) is outside the {width}x{height} frame"
        );
        let start = (line * width as usize + column) * 4;
        match pixels.get(start..).and_then(<[u8]>::first_chunk::<3>) {
            Some(&pixel) => Rgba::from(pixel),
            None => panic!("the frame is shorter than its size says"),
        }
    }

    /// The family lists behind Rune's interface and code font slots.
    #[must_use]
    pub fn font_families(&self) -> (String, String) {
        let (sans, mono) = self.runtime.font_families();
        (sans.to_owned(), mono.to_owned())
    }

    /// Flip what the OS reports, as the person changing their system
    /// appearance would.
    pub fn set_system_dark(&mut self, dark: bool) {
        self.runtime.set_system_dark(dark);
        self.settle();
    }

    /// Fail unless everything a person can press has a role and a name, no
    /// two siblings share a key, and Rune's own accessibility audit is clean.
    pub fn assert_accessible(&self) {
        let tree = self.tree();
        let unnamed: Vec<String> = tree
            .walk()
            .filter(|node| node.can("click"))
            .filter(|node| node.role.is_empty() || node.name.as_deref().unwrap_or("").is_empty())
            .map(|node| format!("{} (key {:?})", node.role, node.key))
            .collect();
        assert!(
            unnamed.is_empty(),
            "pressable elements with no role or name: {unnamed:#?}"
        );
        let issues = self.runtime.a11y_audit();
        assert!(issues.is_empty(), "accessibility audit: {issues:#?}");
        let duplicates = self.runtime.duplicate_keys();
        assert!(duplicates.is_empty(), "duplicate keys: {duplicates:#?}");
    }
}

impl Default for Harness {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod live {
    use rune::Env;

    use super::{FRAME, snapshot};
    use crate::app::{self, Launch};
    use crate::daemon::Execution;
    use crate::settings::PrefsStore;
    use crate::state::{Connection, Load};
    use crate::theme::size;

    /// The whole app against the daemon this machine is really running,
    /// with no window: `cargo test -- --ignored live_daemon`. Read-only (it
    /// lists the inventory and reads settings), and it writes
    /// `target/rune-snapshots/live.png` for a person to look at.
    #[test]
    #[ignore = "needs a running archcar daemon"]
    fn live_daemon_fills_the_sidebar() {
        let launch = Launch {
            execution: Execution::Inline,
            prefs: PrefsStore::memory(),
            ..Launch::live()
        };
        let mut runtime =
            app::build(launch).headless_runtime(size::WINDOW_DEFAULT, Env::new(true, 1.0));
        snapshot::prepare(&mut runtime);
        for _ in 0..4 {
            runtime.frame(0.0);
            runtime.settle_all();
            runtime.frame(FRAME);
        }
        assert_eq!(runtime.state.connection, Connection::Connected);
        assert_eq!(*runtime.state.inventory.load(), Load::Ready);
        let (pixels, size) = snapshot::paint(&mut runtime);
        snapshot::write("live", &pixels, size);
        let rows = runtime
            .elements()
            .iter()
            .filter(|element| {
                element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("workspace-"))
            })
            .count();
        assert_eq!(
            rows > 0,
            runtime
                .state
                .inventory
                .workspaces()
                .iter()
                .any(|facts| facts.lifecycle.in_sidebar()),
            "the sidebar lists workspaces exactly when the daemon has some"
        );
    }
}
