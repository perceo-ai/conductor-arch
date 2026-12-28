//! Putting the app together: one [`build`] used by the window, by headless
//! renders and by the test harness, so all three run the same code.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use archductor_core::paths::AppPaths;
use rune::{App, AppSpec, Chrome, Titlebar, Tx, WindowHandle};

use crate::daemon::fake::FakeDaemon;
use crate::daemon::live::LiveTransport;
use crate::daemon::{Bounded, Daemon, Execution, Limits, Transport, events};
use crate::os::flavor::Flavor;
use crate::os::{self, Category, Os, Platform, WindowControls};
use crate::screens::workspace;
use crate::settings::{PrefsStore, SplitDirection};
use crate::state::{AppState, Route};
use crate::testing::fixtures;
use crate::theme::{self, size};
use crate::update::{Msg, flush_prefs, sync_fonts, update};
use crate::{commands, screens, shell, strings, ui};

/// What the app runs against.
pub struct Launch {
    pub transport: Arc<dyn Transport>,
    pub execution: Execution,
    pub prefs: PrefsStore,
    pub os: Os,
}

impl Launch {
    /// The real daemon and the person's real preferences.
    #[must_use]
    pub fn live() -> Self {
        let paths = AppPaths::from_env();
        Self {
            transport: Arc::new(Bounded::new(
                Arc::new(LiveTransport::from_env()),
                Limits::LIVE.request_timeout,
            )),
            execution: Execution::Threaded,
            prefs: PrefsStore::for_paths(&paths),
            os: Os::system(&paths),
        }
    }

    /// A fake daemon and nothing on disk: headless renders and tests.
    #[must_use]
    pub fn fake(daemon: &FakeDaemon) -> Self {
        Self {
            transport: Arc::new(daemon.clone()),
            execution: Execution::Inline,
            prefs: PrefsStore::memory(),
            os: Os::scripted(),
        }
    }
}

/// Named starting points for `--snap --scene <name>` and `--tree`.
/// A named starting state: `(name, set it up)`.
type Scene = (&'static str, fn(&mut AppState));

const SCENES: &[Scene] = &[
    ("workspace", |state| {
        let name = fixtures::FIRST_WORKSPACE.to_owned();
        update(state, Msg::Navigate(Route::Workspace { name }));
    }),
    ("split", |state| {
        split_scene(state, SplitDirection::Right);
    }),
    ("split-down", |state| {
        split_scene(state, SplitDirection::Down);
    }),
    ("archductor", |state| {
        let id = fixtures::FIRST_ARCHDUCTOR;
        update(state, Msg::Navigate(Route::Archductor { id }));
    }),
    ("history", |state| {
        update(state, Msg::Navigate(Route::History));
    }),
    ("settings", |state| {
        update(state, Msg::Navigate(Route::Settings));
    }),
    ("gallery", |state| {
        update(state, Msg::Navigate(Route::Gallery));
    }),
    ("host-setup", |state| {
        update(state, Msg::Navigate(Route::HostSetup));
    }),
    ("search", |state| {
        state.shell.palette.open = true;
    }),
];

/// Two workspaces on show, the second beside or under the first.
fn split_scene(state: &mut AppState, direction: SplitDirection) {
    let name = fixtures::FIRST_WORKSPACE.to_owned();
    update(state, Msg::Navigate(Route::Workspace { name }));
    let name = fixtures::SECOND_WORKSPACE.to_owned();
    workspace::update(state, workspace::Msg::OpenInSplit { name, direction });
}

/// The app, ready to run in a window or to become a headless runtime.
#[must_use]
pub fn build(launch: Launch) -> App<AppState> {
    let spec = AppSpec {
        min_size: Some(size::WINDOW_MIN),
        scenes: SCENES,
        fonts: theme::FONTS,
        families: theme::FAMILIES,
        on_key: Some(shell::on_key),
        poll: Some(|state, clock, tx| {
            let fonts = sync_fonts(state, tx);
            let overlays = ui::overlay::poll(state, clock, tx);
            let screens = screens::on_tick(state, clock, tx);
            let updates = os::updater::poll(state, tx);
            let avatars = shell::sidebar::poll_avatars(state);
            fonts || overlays || screens || updates || avatars
        }),
        ..AppSpec::without_init(Flavor::CURRENT.name, size::WINDOW_DEFAULT, shell::view)
    };
    // Read once, here: the keymap and the menu bar are fixed on the app
    // before any state exists, and the state is handed what was read.
    let loaded = launch.prefs.load();
    let keys = &loaded.prefs.keymap;
    let app = commands::menu::items(keys)
        .into_iter()
        .fold(App::new(spec), App::menu_item)
        .keymap(commands::keymap::build(keys))
        .modifier_keys()
        .chrome(Chrome {
            full_size_content: true,
            traffic_lights: Some(size::TRAFFIC_LIGHTS),
            drag_regions: true,
        })
        // A panic in a view or handler drops that update, not the window.
        // `os::crash` logs it.
        .recover_panics(true)
        .on_quit(|state: &mut AppState, _: &mut Tx| flush_prefs(state));
    let app = match Platform::CURRENT.window_controls() {
        // macOS keeps its traffic lights, placed by `chrome` above.
        WindowControls::Native => app,
        // Windows and Linux get no native title bar: the toolbar is the
        // title bar and `shell::caption` draws the buttons. `own_frame` asks
        // for the same on X11 and KDE, which would otherwise keep theirs.
        WindowControls::Drawn => app.titlebar(
            Titlebar::new(size::TITLEBAR)
                .controls(false)
                .own_frame(true),
        ),
    };
    let ui = app.handle();
    app.init(move || {
        let daemon = Daemon::new(launch.transport, ui.clone(), launch.execution);
        let mut state = AppState::with_prefs(daemon, loaded, launch.os);
        let log = state.os.log.clone();
        state.os.updater.attach(&ui, &log);
        update(&mut state, Msg::Refresh);
        state
    })
}

/// Run the app. Headless invocations (`--snap`, `--tree`, `--script`) draw
/// fixtures from a fake daemon, so they need no daemon and touch no files.
#[must_use]
pub fn run() -> ExitCode {
    let launch = if rune::is_headless() {
        Launch::fake(&FakeDaemon::with_inventory(fixtures::inventory()))
    } else {
        Launch::live()
    };
    let log = launch.os.log.clone();
    if !rune::is_headless() {
        os::crash::install(log.clone());
        os::trace::install(log.clone());
        os::alerts::register(&log);
        log.write(
            Category::App,
            // The process number is how scripts/rune-update-proof.sh knows
            // which process to stop.
            &format!(
                "started {} (process {})",
                os::updater::identity::current_version(),
                std::process::id()
            ),
        );
    }
    let app = build(launch);
    let ui = app.handle();
    if !rune::is_headless() {
        os::alerts::answer_clicks(ui.clone());
    }
    let outcome = app
        .on_ready(move |_: &WindowHandle| {
            ui.update(|state: &mut AppState, _: &mut Tx| {
                if events::follow(&state.daemon).is_err() {
                    state.shell.notice = Some(strings::connection::NO_LIVE_UPDATES.to_owned());
                }
            });
        })
        .try_run();
    match outcome {
        Ok(()) => {
            log.write(Category::App, "stopped");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            log.write(
                Category::Error,
                &format!("the window did not open: {reason}"),
            );
            // The window never opened, so stderr is the only place left.
            let _ = writeln!(std::io::stderr(), "{}: {reason}", strings::APP_NAME);
            ExitCode::FAILURE
        }
    }
}
