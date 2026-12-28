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
/// Longer than any system rests the pointer before a tooltip shows.
const TOOLTIP_WAIT: f64 = 2.0;

/// Long enough for any transition in the app to finish.
const LANDING: f64 = 0.4;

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
            reader_scrolled: false,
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
    /// A test has scrolled with the wheel: see [`Harness::settle`].
    reader_scrolled: bool,
    /// Where the pointer is holding a drag, between `drag_start` and
    /// `drag_end`.
    held: Option<(f32, f32)>,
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
            if self.reader_scrolled {
                // `settle_all` would also return every follow-the-end list
                // to its end and undo the scroll, so let time land motion.
                self.runtime.frame(LANDING);
            } else {
                self.runtime.settle_all();
            }
            self.runtime.frame(FRAME);
            self.runtime.frame(FRAME);
        }
    }

    /// From here on, settle by letting time pass instead of by landing
    /// everything at once. Landing also returns every follow-the-end list to
    /// its end, so a test that moves such a list away from its end (the
    /// wheel does this for you) calls this first.
    pub const fn keep_scroll(&mut self) {
        self.reader_scrolled = true;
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
        if self.reader_scrolled {
            // Rune's own click settles first, which would undo the scroll.
            let [x, y, width, height] = self
                .rect(key)
                .unwrap_or_else(|| panic!("cannot click {key:?}: not on screen"));
            let (x, y) = (x + width / 2.0, y + height / 2.0);
            self.runtime.pointer_move(x, y);
            self.runtime.pointer_down(x, y);
            self.runtime.pointer_up(x, y);
            self.runtime.frame(FRAME);
        } else if let Err(error) = self.runtime.try_click(key) {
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

    /// Turn the mouse wheel over the element with this key. Positive `dy`
    /// scrolls towards the end, as a person's scroll would.
    pub fn wheel(&mut self, key: &str, dy: f32) {
        let [x, y, width, height] = self
            .rect(key)
            .unwrap_or_else(|| panic!("cannot scroll {key:?}: not on screen"));
        // Rune's wheel delta moves the content, so it is the other sign.
        self.runtime.wheel(x + width / 2.0, y + height / 2.0, -dy);
        self.keep_scroll();
        self.settle();
    }

    /// How far the scroll viewport with this key is scrolled, and how far it
    /// can go: `(offset, max)` in points.
    #[must_use]
    pub fn scroll_position(&self, key: &str) -> Option<(f64, f64)> {
        let offset = self.runtime.scroll_offset_f64(key)?.1;
        let max = self.runtime.scroll_max_f64(key)?.1;
        Some((offset, max))
    }

    /// Where the element with this key is drawn: `[x, y, width, height]`.
    #[must_use]
    pub fn rect(&self, key: &str) -> Option<[f32; 4]> {
        self.runtime
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .map(|element| element.rect)
    }

    /// Where the element keyed `key` inside the element keyed `outer` is
    /// drawn. For a key a kit component gives each of its parts, such as
    /// the `icon` of every sidebar row.
    #[must_use]
    pub fn rect_in(&self, outer: &str, key: &str) -> Option<[f32; 4]> {
        let [left, top, width, height] = self.rect(outer)?;
        self.runtime
            .elements()
            .into_iter()
            .filter(|element| element.key.as_deref() == Some(key) && !element.exiting)
            .map(|element| element.rect)
            .find(|[x, y, w, h]| {
                *x >= left && *y >= top && x + w <= left + width && y + h <= top + height
            })
    }

    /// The lowest bottom edge of anything drawn inside the element with this
    /// key, itself included: where its last line of text really ends.
    #[must_use]
    pub fn lowest_within(&self, key: &str) -> f32 {
        let elements = self.runtime.elements();
        let Some(root) = elements
            .iter()
            .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        else {
            return f32::NEG_INFINITY;
        };
        let inside = elements
            .iter()
            .filter(|element| element.path.starts_with(&root.path) && !element.exiting);
        inside
            .map(|element| element.rect[1] + element.rect[3])
            .fold(f32::NEG_INFINITY, f32::max)
    }

    /// Turn the wheel `dy` over the element with this key once per frame,
    /// `frames` times, and return how long each frame took to build and lay
    /// out. For benchmarks: nothing settles between frames.
    pub fn timed_wheel(&mut self, key: &str, dy: f32, frames: usize) -> Vec<std::time::Duration> {
        let [x, y, width, height] = self
            .rect(key)
            .unwrap_or_else(|| panic!("cannot scroll {key:?}: not on screen"));
        (0..frames)
            .map(|_| {
                let started = std::time::Instant::now();
                // Rune's wheel delta moves the content, so it is the other sign.
                self.runtime.wheel(x + width / 2.0, y + height / 2.0, -dy);
                self.runtime.frame(FRAME);
                started.elapsed()
            })
            .collect()
    }

    /// Change state, run the frames that land a daemon answer to it, and
    /// paint: one update as a person sees it. Returns how long the frames
    /// took and how long the painting took. For benchmarks: nothing settles.
    pub fn timed_update(
        &mut self,
        change: impl FnOnce(&mut AppState),
    ) -> (std::time::Duration, std::time::Duration) {
        let started = std::time::Instant::now();
        self.runtime
            .update(|state: &mut AppState, _: &mut Tx| change(state));
        self.runtime.frame(0.0);
        self.runtime.frame(FRAME);
        let framed = started.elapsed();
        let _ = snapshot::paint(&mut self.runtime);
        (framed, started.elapsed().saturating_sub(framed))
    }

    /// Write `text` to `target/rune-snapshots/<name>.txt` and return the
    /// path: measurements a person reads next to the snapshots.
    pub fn write_report(&self, name: &str, text: &str) -> PathBuf {
        let path = snapshot::directory().join(format!("{name}.txt"));
        std::fs::create_dir_all(snapshot::directory()).expect("create the snapshot directory");
        std::fs::write(&path, text)
            .unwrap_or_else(|error| panic!("could not write {}: {error}", path.display()));
        path
    }

    /// The window lost focus and got it back.
    pub fn refocus_window(&mut self) {
        self.runtime.window_focus(false);
        self.runtime.window_focus(true);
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

    /// Rest the pointer on the element with this key and draw the next
    /// frame. Nothing is settled, so motion is caught as it happens.
    pub fn point_at(&mut self, key: &str) {
        let (left, top) = self.middle_of(key);
        self.runtime.pointer_move(left, top);
        self.play(FRAME);
    }

    /// [`Self::point_at`], then hold the button down until
    /// [`Self::let_go`].
    pub fn hold(&mut self, key: &str) {
        self.point_at(key);
        let (left, top) = self.middle_of(key);
        self.runtime.pointer_down(left, top);
        self.held = Some((left, top));
        self.play(FRAME);
    }

    /// Let go of what [`Self::hold`] holds, and draw the next frame.
    pub fn let_go(&mut self) {
        let (left, top) = self.held.take().expect("nothing is held down");
        self.runtime.pointer_up(left, top);
        self.play(FRAME);
    }

    /// Draw frames for `seconds` without landing motion.
    pub fn play(&mut self, seconds: f64) {
        let mut left = seconds;
        while left > FRAME / 2.0 {
            self.runtime.frame(FRAME);
            left -= FRAME;
        }
    }

    /// The whole window as it stands, with nothing settled first.
    #[must_use]
    pub fn frame_pixels(&mut self) -> Vec<u8> {
        snapshot::paint(&mut self.runtime).0
    }

    /// The colour at a point of the frame as it stands.
    #[must_use]
    pub fn pixel_now(&mut self, left: f32, top: f32) -> Rgba {
        let (pixels, (width, _)) = snapshot::paint(&mut self.runtime);
        let scale = self.runtime.env().scale;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let start = ((top * scale) as usize * width as usize + (left * scale) as usize) * 4;
        let pixel = pixels.get(start..).and_then(<[u8]>::first_chunk::<3>);
        Rgba::from(*pixel.expect("the point is inside the window"))
    }

    /// Turn the computer's Reduce Motion setting on or off.
    pub fn set_system_reduced_motion(&mut self, reduced: bool) {
        self.runtime.set_system_reduced_motion(reduced);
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

    /// The tooltip that shows once the pointer has rested at this point.
    pub fn tooltip_at(&mut self, left: f32, top: f32) -> Option<String> {
        self.settle();
        self.runtime.pointer_move(left, top);
        self.runtime.frame(FRAME);
        self.advance(TOOLTIP_WAIT);
        self.runtime.help_tooltip().map(|(text, _)| text.to_owned())
    }

    /// The colours drawn in this rectangle, `[x, y, width, height]` in
    /// points, row by row.
    #[must_use]
    pub fn picture(&mut self, [x, y, w, h]: [f32; 4]) -> Vec<Rgba> {
        self.settle();
        let (pixels, (width, height)) = snapshot::paint(&mut self.runtime);
        let scale = self.runtime.env().scale;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let device =
            |points: f32, limit: u32| ((points * scale).max(0.0) as usize).min(limit as usize);
        (device(y, height)..device(y + h, height))
            .flat_map(|line| {
                (device(x, width)..device(x + w, width)).map(move |column| (line, column))
            })
            .filter_map(|(line, column)| {
                let start = (line * width as usize + column) * 4;
                pixels.get(start..).and_then(<[u8]>::first_chunk::<3>)
            })
            .map(|&pixel| Rgba::from(pixel))
            .collect()
    }

    /// Whether each of these rectangles, `[x, y, width, height]` in points,
    /// is drawn in one flat colour: nothing is painted across it. One frame
    /// is painted for all of them.
    #[must_use]
    pub fn blank(&mut self, rects: &[[f32; 4]]) -> Vec<bool> {
        self.settle();
        self.blank_now(rects)
    }

    /// [`Self::blank`] of the frame as it stands, with nothing settled
    /// first: for what a person sees in the one frame after an input.
    #[must_use]
    pub fn blank_now(&mut self, rects: &[[f32; 4]]) -> Vec<bool> {
        let (pixels, (width, height)) = snapshot::paint(&mut self.runtime);
        let scale = self.runtime.env().scale;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let device =
            |points: f32, limit: u32| ((points * scale).max(0.0) as usize).min(limit as usize);
        let at = |column: usize, line: usize| {
            let start = (line * width as usize + column) * 4;
            pixels.get(start..).and_then(<[u8]>::first_chunk::<3>)
        };
        let flat = |[x, y, w, h]: &[f32; 4]| {
            let (left, right) = (device(*x, width), device(x + w, width));
            let (top, bottom) = (device(*y, height), device(y + h, height));
            let first = at(left, top);
            (top..bottom).all(|line| (left..right).all(|column| at(column, line) == first))
        };
        rects.iter().map(flat).collect()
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
    use std::sync::Arc;

    use archductor_core::archcar::server::ArchcarServer;

    use crate::daemon::live::LiveTransport;
    use crate::daemon::{Bounded, Execution, Limits};
    use crate::os::Os;
    use crate::settings::PrefsStore;
    use crate::state::{Connection, Load};
    use crate::testing::scratch::Scratch;
    use crate::theme::size;

    /// The whole app against a real daemon, with no window. The daemon is
    /// core's own server, started in this process on scratch directories, so
    /// the test needs nothing installed and touches nothing of the person's.
    /// It writes `target/rune-snapshots/live.png` for a person to look at.
    ///
    /// The daemon reads `ARCHDUCTOR_ARCHCAR_LISTEN` like any other. A shell
    /// that has it set to a port in use (an Archductor agent session does)
    /// must unset it for this test.
    #[test]
    fn a_real_daemon_fills_the_sidebar() {
        let scratch = Scratch::new("live-app");
        let paths = scratch.paths();
        // Every daemon entrypoint raises its open-file limit before it
        // binds, and the CLI's source check holds this one to that too.
        archductor_core::fd_limit::raise_for_daemon();
        let server = ArchcarServer::bind(paths.clone())
            .unwrap_or_else(|error| panic!("the daemon did not start: {error:#}"));
        std::thread::spawn(move || server.serve());
        let transport = Bounded::new(
            Arc::new(LiveTransport::local(paths)),
            Limits::LIVE.request_timeout,
        );
        let launch = Launch {
            transport: Arc::new(transport),
            execution: Execution::Inline,
            prefs: PrefsStore::memory(),
            os: Os::scripted(),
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
