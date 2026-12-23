//! The file-access card: the folders macOS keeps the machine's background
//! service out of, and the way to let it in.
//!
//! macOS grants the permission in System Settings, to the service, and the
//! service only sees a new grant when it restarts. None of that sends the
//! app an event. So the card opens the settings pane, and when the person
//! comes back to this window it restarts the service and asks again; while
//! it is on screen it also asks every [`RECHECK_SECONDS`], so it clears
//! itself however the grant was made.
//!
//! Every action here needs this computer. Connected to another machine, the
//! card only says where the permission has to be granted.

use std::time::Duration;

use archductor_core::service::{SERVICE_LABEL, resolve_archcar_binary};
use rune::{El, Tx, col};
use rune_kit::ButtonVariant;

use super::super::card;
use super::{DeniedRoot, recheck};
use crate::os::host::{Host, Invocation, RunError};
use crate::os::open::{Opener, open_path};
use crate::os::{self, Category};
use crate::state::AppState;
use crate::strings::host_setup::readiness as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{Ui, label};

/// The settings pane where the permission is granted. macOS has no prompt
/// for a background service, so this link is the closest thing to one.
const SETTINGS_PANE: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

/// How often the card asks whether access has been granted.
const RECHECK_SECONDS: f64 = 2.0;

#[derive(Debug, Default)]
pub struct State {
    /// The settings pane was opened: the next return to this window means
    /// the person is back from it and the service needs its restart.
    awaiting_grant: bool,
    restarting: bool,
    /// Whether the window had focus on the last frame, to see it come back.
    was_focused: Option<bool>,
    /// The app clock time of the next recheck, while the card waits.
    next_check: Option<f64>,
    /// Why the last action failed, written for people.
    pub problem: Option<String>,
}

impl State {
    #[must_use]
    pub const fn is_restarting(&self) -> bool {
        self.restarting
    }

    #[must_use]
    pub const fn is_awaiting_grant(&self) -> bool {
        self.awaiting_grant
    }
}

fn state(app: &mut AppState) -> &mut State {
    &mut app.screens.host_setup.readiness.file_access
}

/// Whether there is something to wait for: folders are denied on this
/// computer. The waits stop the moment that is no longer so.
fn waiting(app: &AppState) -> bool {
    !app.daemon.is_remote()
        && app
            .screens
            .host_setup
            .readiness
            .report
            .value()
            .is_some_and(|report| !report.denied.is_empty())
}

/// Open the settings pane where access is granted.
pub fn allow(app: &mut AppState) {
    if app.daemon.is_remote() {
        return;
    }
    state(app).problem = None;
    os::run(
        app,
        |host| host.launch(&Invocation::new("open", &[SETTINGS_PANE])),
        |app, outcome| match outcome {
            Ok(()) => state(app).awaiting_grant = true,
            Err(error) => fail(app, copy::settings_not_opened(&error.to_string())),
        },
    );
}

/// Show the service's program in the file manager, to drag into the pane
/// when macOS does not list it.
pub fn reveal(app: &mut AppState) {
    if app.daemon.is_remote() {
        return;
    }
    state(app).problem = None;
    match resolve_archcar_binary(None) {
        Ok(path) => open_path(app, path, Opener::Reveal),
        Err(_) => fail(app, copy::SERVICE_NOT_FOUND.to_owned()),
    }
}

fn fail(app: &mut AppState, problem: String) {
    app.os.log.write(Category::Service, &problem);
    state(app).problem = Some(problem);
}

/// Restart the background service so it re-reads what it is allowed.
fn restart(app: &mut AppState) {
    let card = state(app);
    // Disarmed while the restart runs, so a second return to the window does
    // not start a second one; armed again if it fails, so coming back retries.
    card.awaiting_grant = false;
    card.restarting = true;
    card.problem = None;
    os::run(app, restart_on_host, |app, outcome| {
        state(app).restarting = false;
        match outcome {
            Ok(()) => recheck(app),
            Err(error) => {
                state(app).awaiting_grant = true;
                fail(app, copy::restart_failed(&error.to_string()));
            }
        }
    });
}

fn restart_on_host(host: &Host) -> Result<(), RunError> {
    let user = host.run(&Invocation::new("id", &["-u"]))?;
    let target = format!("gui/{}/{SERVICE_LABEL}", user.trim());
    host.run(&Invocation::new("launchctl", &["kickstart", "-k", &target]))
        .map(|_| ())
}

/// The frame hook: notice the window coming back, and keep rechecking while
/// folders are denied.
pub fn poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let focused = app.os.window_focused;
    let came_back = state(app).was_focused == Some(false) && focused;
    state(app).was_focused = Some(focused);
    if !waiting(app) {
        let card = state(app);
        card.next_check = None;
        card.awaiting_grant = false;
        return false;
    }
    if came_back && state(app).awaiting_grant && !state(app).restarting {
        restart(app);
        return true;
    }
    let wait = Duration::from_secs_f64(RECHECK_SECONDS);
    match state(app).next_check {
        None => {
            state(app).next_check = Some(clock + RECHECK_SECONDS);
            tx.wake_after(wait);
        }
        Some(due) if clock >= due => {
            state(app).next_check = Some(clock + RECHECK_SECONDS);
            tx.wake_after(wait);
            // `recheck` does nothing while the last one is still out, so slow
            // checks never pile up.
            if !state(app).restarting {
                recheck(app);
            }
        }
        Some(_) => {}
    }
    false
}

/// The card, or nothing when no folder is denied. `prefix` keys its parts,
/// so the gate and the setup page can both show it.
pub fn card(app: &AppState, ui: &Ui, prefix: &str, denied: &[DeniedRoot]) -> Option<El> {
    if denied.is_empty() {
        return None;
    }
    let theme = &ui.theme;
    let state = &app.screens.host_setup.readiness.file_access;
    let remote = app.daemon.is_remote();
    let folders = denied.iter().map(|root| {
        label(&root.path.display().to_string(), typography::CODE_SMALL, theme.text.body)
            .wrap()
            .role("listitem")
    });
    let explanation = if remote {
        copy::file_access_remote(&app.daemon.label())
    } else {
        copy::file_access_local()
    };
    let card = col()
        .w_full()
        .padding(space::LG)
        .gap(space::MD)
        .radius(radius::MD)
        .fill(theme.tint.warning.background.into())
        .border(size::BORDER, theme.border.hairline.into())
        .child(label(copy::FILE_ACCESS_TITLE, typography::BODY_STRONG, theme.text.heading))
        .child(card::note(ui, &explanation))
        .child(
            col()
                .w_full()
                .gap(space::HAIR)
                .children(folders)
                .role("list")
                .label(copy::FOLDERS),
        );
    let card = if remote {
        card
    } else {
        let actions = rune::row()
            .w_full()
            .gap(space::MD)
            .flex_wrap()
            .child(card::button(
                ui,
                &format!("{prefix}-access-allow"),
                copy::ALLOW_ACCESS,
                ButtonVariant::Contrast,
                allow,
            ))
            .child(card::button(
                ui,
                &format!("{prefix}-access-reveal"),
                copy::SHOW_SERVICE,
                ButtonVariant::Ghost,
                reveal,
            ));
        let progress = if state.restarting {
            Some(copy::RESTARTING)
        } else if state.awaiting_grant {
            Some(copy::WAITING)
        } else {
            None
        };
        card.child(card::note(ui, &copy::file_access_steps()))
            .child(actions)
            .children(progress.map(|text| {
                label(text, typography::SMALL, theme.text.label)
                    .wrap()
                    .role("status")
                    .key(format!("{prefix}-access-progress"))
            }))
    };
    let card = card.children(state.problem.as_deref().map(|problem| {
        label(problem, typography::SMALL, theme.status.error)
            .wrap()
            .role("status")
            .live_region(rune::LiveRegion::Assertive)
            .key(format!("{prefix}-access-problem"))
    }));
    Some(
        card.role("group")
            .label(copy::FILE_ACCESS_TITLE)
            .key(format!("{prefix}-access")),
    )
}
