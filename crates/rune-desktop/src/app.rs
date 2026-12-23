//! Putting the app together: one [`build`] used by the window, by headless
//! renders and by the test harness, so all three run the same code.

use std::io::Write;
use std::process::ExitCode;
use std::sync::Arc;

use archductor_core::paths::AppPaths;
use rune::{App, AppSpec, Chrome, Tx, WindowHandle};

use crate::daemon::fake::FakeDaemon;
use crate::daemon::live::LiveTransport;
use crate::daemon::{Bounded, Daemon, Execution, Limits, Transport, events};
use crate::settings::PrefsStore;
use crate::state::{AppState, Route};
use crate::testing::fixtures;
use crate::theme::{self, size};
use crate::update::{Msg, flush_prefs, sync_fonts, update};
use crate::{screens, shell, strings, ui};

/// What the app runs against.
pub struct Launch {
    pub transport: Arc<dyn Transport>,
    pub execution: Execution,
    pub prefs: PrefsStore,
}

impl Launch {
    /// The real daemon and the person's real preferences.
    #[must_use]
    pub fn live() -> Self {
        Self {
            transport: Arc::new(Bounded::new(
                Arc::new(LiveTransport::from_env()),
                Limits::LIVE.request_timeout,
            )),
            execution: Execution::Threaded,
            prefs: PrefsStore::for_paths(&AppPaths::from_env()),
        }
    }

    /// A fake daemon and nothing on disk: headless renders and tests.
    #[must_use]
    pub fn fake(daemon: &FakeDaemon) -> Self {
        Self {
            transport: Arc::new(daemon.clone()),
            execution: Execution::Inline,
            prefs: PrefsStore::memory(),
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
    ("filtered", |state| {
        state.shell.filter = rune::TextEdit::new("pay");
    }),
];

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
            let dashboard = screens::dashboard::poll(state, clock, tx);
            fonts || overlays || dashboard
        }),
        ..AppSpec::without_init(strings::APP_NAME, size::WINDOW_DEFAULT, shell::view)
    };
    let app = App::new(spec)
        .chrome(Chrome {
            full_size_content: true,
            traffic_lights: Some(size::TRAFFIC_LIGHTS),
            drag_regions: true,
        })
        .on_quit(|state: &mut AppState, _: &mut Tx| flush_prefs(state));
    let ui = app.handle();
    app.init(move || {
        let daemon = Daemon::new(launch.transport, ui, launch.execution);
        let mut state = AppState::new(daemon, launch.prefs);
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
    let app = build(launch);
    let ui = app.handle();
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
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            // The window never opened, so stderr is the only place left.
            let _ = writeln!(std::io::stderr(), "{}: {reason}", strings::APP_NAME);
            ExitCode::FAILURE
        }
    }
}
