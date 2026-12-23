//! The look, end to end: the daemon's saved settings in, pixels out.

use std::sync::{Arc, Mutex};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::Env;

use crate::app::{self, Launch};
use crate::settings::{DevicePrefs, PrefsStore};
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::theme::typography::{self, DEFAULT_MONO, DEFAULT_SANS};
use crate::theme::{Accent, ColorKey, Density, Mode, ModePreference, Rgba, System, Theme, size};
use crate::update::{Msg, flush_prefs};

/// A point inside the window's frame inset, where only the window shows.
const CORNER: (f32, f32) = (2.0, 2.0);

/// A fake daemon whose saved settings a test can rewrite.
fn daemon_with_settings(toml: &str) -> (FakeDaemon, Arc<Mutex<String>>) {
    let saved = Arc::new(Mutex::new(toml.to_owned()));
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    let served = Arc::clone(&saved);
    daemon.respond(move |request| match request {
        ArchcarRequest::GetSettingsSource { .. } => Some(ArchcarResponse::SettingsSource {
            scope: "app-shared".to_owned(),
            layer: "global".to_owned(),
            toml: served.lock().unwrap().clone(),
        }),
        _ => None,
    });
    (daemon, saved)
}

fn window_color(app: &mut Harness) -> Rgba {
    app.pixel(CORNER.0, CORNER.1)
}

fn theme_of(app: &Harness, dark: bool) -> Theme {
    app.state().appearance.theme(System {
        dark,
        reduced_motion: false,
    })
}

#[test]
fn a_change_saved_in_the_daemon_is_drawn_on_the_next_frame() {
    let (daemon, saved) = daemon_with_settings("");
    let mut app = Harness::builder().daemon(daemon).start();
    assert_eq!(window_color(&mut app), Theme::default().surface.window);

    *saved.lock().unwrap() = r#"
[customization.view]
theme = "light"
accent_color = "sage"
density = "comfortable"
"#
    .to_owned();
    app.dispatch(Msg::Refresh);

    let appearance = &app.state().appearance;
    assert_eq!(appearance.mode, ModePreference::Light);
    assert_eq!(appearance.density, Density::Comfortable);
    let theme = theme_of(&app, true);
    assert_eq!(
        theme.mode,
        Mode::Light,
        "a saved mode beats the dark system"
    );
    assert_eq!(theme.accent.fill, Accent::Sage.fill(Mode::Light));
    assert_eq!(window_color(&mut app), theme.surface.window);
    app.snapshot("appearance-light-sage-comfortable");

    *saved.lock().unwrap() =
        "[customization.view]\ntheme = \"dark\"\n\n[customization.view.colors]\nbackground = \"#102a43\"\n"
            .to_owned();
    app.dispatch(Msg::Refresh);
    let chosen = app.state().appearance.colors.get(ColorKey::Background);
    assert!(chosen.is_some_and(|color| color != Theme::default().surface.window));
    assert_eq!(Some(window_color(&mut app)), chosen);
    app.snapshot("appearance-custom-background");
    app.assert_accessible();
}

#[test]
fn system_mode_follows_the_computer_while_the_app_runs() {
    let (daemon, _) = daemon_with_settings("[customization.view]\ntheme = \"system\"\n");
    let mut app = Harness::builder().daemon(daemon).start();
    let dark = theme_of(&app, true).surface.window;
    let light = theme_of(&app, false).surface.window;
    assert_ne!(dark, light);
    assert_eq!(window_color(&mut app), dark);
    app.set_system_dark(false);
    assert_eq!(window_color(&mut app), light);
    app.set_system_dark(true);
    assert_eq!(window_color(&mut app), dark);
}

#[test]
fn chosen_fonts_and_sizes_reach_the_text_the_app_draws() {
    let (daemon, saved) = daemon_with_settings("");
    let mut app = Harness::builder().daemon(daemon).start();
    assert_eq!(
        app.font_families(),
        (DEFAULT_SANS.to_owned(), DEFAULT_MONO.to_owned())
    );
    let compact_row = theme_of(&app, true).density.row;

    *saved.lock().unwrap() = r#"
[customization.view]
ui_font = "Avenir Next"
ui_font_size = 18
code_font = "Menlo"
"#
    .to_owned();
    app.dispatch(Msg::Refresh);

    assert_eq!(
        app.font_families(),
        (
            format!("Avenir Next, {DEFAULT_SANS}"),
            format!("Menlo, {DEFAULT_MONO}")
        )
    );
    assert!((typography::active().ui_size - 18.0).abs() < f32::EPSILON);
    let drawn: rune::TextStyle = typography::BODY.into();
    assert!(
        (drawn.size - 18.0).abs() < 1e-4,
        "body text is drawn at the chosen size"
    );
    assert!(theme_of(&app, true).density.row > compact_row);
    app.snapshot("appearance-large-text");
    app.assert_accessible();
}

#[test]
fn the_terminal_has_its_own_font_and_size() {
    let settings = r#"
[customization.view]
code_font = "Menlo"
terminal_font = "Monaco"
terminal_font_size = 15
"#;
    let (daemon, _) = daemon_with_settings(settings);
    let app = Harness::builder().daemon(daemon).start();
    let (_, code) = app.font_families();
    assert!(code.starts_with("Menlo"), "code keeps its own font: {code}");

    let terminal: rune::TextStyle = typography::TERMINAL.into();
    assert!(
        (terminal.size - 15.0).abs() < 1e-4,
        "terminal text is drawn at its own size"
    );
    let family = typography::active().terminal_family;
    assert!(
        family.is_some_and(|family| family.starts_with("Monaco")),
        "terminal text is drawn in its own font: {family:?}"
    );
    let code: rune::TextStyle = typography::CODE.into();
    assert!(
        (code.size - terminal.size).abs() > 1.0,
        "and code text does not follow it"
    );
}

#[test]
fn the_app_does_not_overrule_a_computer_set_to_reduce_motion() {
    let mut app = Harness::new();
    assert!(!app.runtime().reduced_motion());
    app.runtime().set_system_reduced_motion(true);
    app.advance(0.1);
    assert!(
        app.runtime().reduced_motion(),
        "what the window draws with follows the computer"
    );
    let system = System {
        dark: true,
        reduced_motion: true,
    };
    let motion = app.state().appearance.theme(system).motion;
    assert!(!motion.loops, "and nothing loops");
    app.snapshot("appearance-reduced-motion");
    app.assert_accessible();
}

#[test]
fn settings_the_daemon_cannot_serve_keep_the_current_look() {
    let (daemon, saved) = daemon_with_settings("[customization.view]\ntheme = \"light\"\n");
    let mut app = Harness::builder().daemon(daemon).start();
    assert_eq!(app.state().appearance.mode, ModePreference::Light);
    *saved.lock().unwrap() = "this is not = = toml".to_owned();
    app.dispatch(Msg::Refresh);
    assert_eq!(app.state().appearance.mode, ModePreference::Light);
}

/// The window opens in the look last read, before the daemon has answered,
/// so a light theme never starts with a dark frame.
#[test]
fn the_first_frame_uses_the_look_this_device_remembers() {
    let dir = std::env::temp_dir().join(format!("archductor-rune-look-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("prefs.json");

    // First run: the daemon says light, and the app remembers it.
    let (daemon, _) = daemon_with_settings("[customization.view]\ntheme = \"light\"\n");
    let launch = Launch {
        prefs: PrefsStore::file_without_timer(path.clone()),
        ..Launch::fake(&daemon)
    };
    let mut first = app::build(launch).headless_runtime(size::WINDOW_DEFAULT, Env::new(true, 1.0));
    first.frame(0.0);
    assert_eq!(first.state.appearance.mode, ModePreference::Light);
    flush_prefs(&mut first.state);
    let remembered = PrefsStore::file(path.clone()).load().prefs;
    assert_eq!(
        remembered.last_appearance.map(|look| look.mode),
        Some(ModePreference::Light)
    );

    // Second run: the daemon is down, and the window still opens light.
    let down = FakeDaemon::new();
    down.set_unreachable(Some("not running"));
    let launch = Launch {
        prefs: PrefsStore::file_without_timer(path),
        ..Launch::fake(&down)
    };
    let mut second = app::build(launch).headless_runtime(size::WINDOW_DEFAULT, Env::new(true, 1.0));
    second.frame(0.0);
    assert_eq!(second.state.appearance.mode, ModePreference::Light);
    assert_eq!(DevicePrefs::default().last_appearance, None);
}
