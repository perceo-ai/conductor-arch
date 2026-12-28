//! Telling the person about an update, and what happens when they answer.
//!
//! The prompt is a toast that stays until it is answered. It is raised at
//! most once per version, and only while nothing is running and nobody is in
//! the middle of a message: see
//! `domain::updates::Offer`. Closing it is "not now" for that version, on
//! this run and later ones; the row in Settings still installs it.

use super::{Updater, identity};
use crate::domain::updates::{Delivery, Offer, Ready, Status, Version, agents_idle};
use crate::os::Category;
use crate::screens::workspace::composer;
use crate::settings::ReleaseVersion;
use crate::state::{AppState, Load};
use crate::strings::updates as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::update::save_prefs;

/// What a person can ask of the updater.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    /// Look for a newer version now.
    Check,
    /// Install the update that is ready, or open its download.
    Install,
    /// "Not now" for this version.
    Dismiss(Version),
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Check => app.os.updater.check(),
        Msg::Install => install(app),
        Msg::Dismiss(version) => {
            app.prefs.updates.dismissed_version = Some(ReleaseVersion(version.as_str().to_owned()));
            save_prefs(app);
        }
    }
}

/// Whether nothing is running, as far as the app can know. Not known, and
/// so not quiet, until the workspaces have been read once.
fn quiet(app: &AppState) -> bool {
    matches!(app.inventory.load(), Load::Ready) && agents_idle(app.inventory.workspaces())
}

fn install(app: &mut AppState) {
    let Some(ready) = app.os.updater.status.ready().cloned() else {
        return;
    };
    // An agent may have started since the prompt went up. Downloading the
    // new version by hand restarts nothing, so only a restart waits.
    if ready.delivery == Delivery::Restart && !quiet(app) {
        app.os.updater.offered = None;
        overlay::toast(
            app,
            Toast::info(copy::AGENTS_WORKING).detail(copy::AGENTS_WORKING_DETAIL),
        );
        return;
    }
    app.os.log.write(
        Category::App,
        &format!("update {} accepted", ready.version.as_str()),
    );
    app.os.updater.install();
}

/// The prompt for an update that is ready.
fn offer(ready: &Ready) -> Toast {
    let version = ready.version.as_str();
    let (headline, detail, button) = match ready.delivery {
        Delivery::Restart => (copy::ready(version), copy::READY_DETAIL, copy::RESTART),
        Delivery::Download => (
            copy::available(version),
            copy::AVAILABLE_DETAIL,
            copy::DOWNLOAD,
        ),
    };
    let dismissed = ready.version.clone();
    Toast::info(&headline)
        .detail(detail)
        .sticky()
        .action(button, |app| update(app, Msg::Install))
        .on_dismiss(move |app| update(app, Msg::Dismiss(dismissed.clone())))
}

impl Updater {
    /// The version the person said "not now" to, on this run or before.
    fn dismissed(app: &AppState) -> Option<Version> {
        let saved = app.prefs.updates.dismissed_version.as_ref()?;
        Version::parse(&saved.0)
    }
}

/// Raise whatever the person has not been told yet: the prompt for a ready
/// update once nothing is running, and an update that was refused. Returns
/// whether anything was raised.
pub(super) fn tell(app: &mut AppState) -> bool {
    let dismissed = Updater::dismissed(app);
    let updater = &app.os.updater;
    let due = Offer {
        ready: updater.status.ready(),
        inventory_loaded: matches!(app.inventory.load(), Load::Ready),
        agents_idle: agents_idle(app.inventory.workspaces()),
        writing: composer::is_writing(app),
        dismissed: dismissed.as_ref(),
        offered: updater.offered.as_ref(),
    }
    .due();
    if due && let Some(ready) = updater.status.ready().cloned() {
        app.os.updater.offered = Some(ready.version.clone());
        if identity::accepts_unasked() {
            // The update test: answer as a person pressing the button
            // would, through the same door.
            install(app);
            return true;
        }
        overlay::toast(app, offer(&ready));
        return true;
    }

    // A refused update is told once, asked for or not: it means someone
    // served this app something it should not install.
    let refused = match &app.os.updater.status {
        Status::Failed(failure) if failure.kind.is_refusal() => Some(failure.clone()),
        _ => None,
    };
    let Some(failure) = refused else {
        return false;
    };
    let status = Status::Failed(failure.clone());
    if app.os.updater.told.as_ref() == Some(&status) {
        return false;
    }
    app.os.updater.told = Some(status);
    app.os.log.write(
        Category::Error,
        &format!("update refused ({:?}): {}", failure.kind, failure.detail),
    );
    overlay::toast(
        app,
        Toast::error(copy::failure(failure.kind))
            .detail(copy::advice(failure.kind))
            .sticky(),
    );
    true
}
