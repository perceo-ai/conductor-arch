//! Pairing a phone: the card that says whether this computer can be reached,
//! holds its access token, and opens the pairing code in its own window.
//!
//! This is a security boundary. The token leaves the daemon's answer as a
//! [`Secret`] and is exposed in exactly three places: the clipboard
//! ([`copy_token`]), the pairing code ([`code::Code::encode`]), and nowhere
//! else. It is never drawn as text, so it cannot be in the element tree, the
//! accessibility tree, a tree dump or the log. There is no "show token"
//! control for the same reason.
//!
//! Pairing is always about this computer, whichever machine the app is
//! showing: the phone dials the computer in front of the person.

mod access;
mod code;
mod reach;
mod view;
mod window;

#[cfg(test)]
pub(super) mod tests;

use std::rc::Rc;
use std::time::Duration;

use archductor_core::archcar::protocol::ArchcarRequest;
use rune::Tx;

use super::fetched::Fetched;
use crate::daemon::{DaemonError, DaemonId};
use crate::os;
use crate::state::AppState;
use crate::strings::host_setup::pairing as copy;
use crate::ui::overlay;
use crate::ui::prompt::Prompt;
use crate::ui::toast::Toast;
use crate::ui::AsyncAction;

pub use access::{Access, Readiness};
pub use code::Code;
pub use view::view;
pub use window::KEY as WINDOW_KEY;

/// How long a copied token stays on the clipboard before it is cleared.
const CLIPBOARD_HOLD: Duration = Duration::from_secs(60);

/// The button that replaces the token (the `pairing-token` row's button);
/// focus returns to it after the confirmation.
const REPLACE_KEY: &str = "pairing-token-button";

/// What the pairing window is showing.
#[derive(Debug, Default)]
pub enum CodeWindow {
    #[default]
    Closed,
    /// Open, and working out this computer's address.
    Preparing,
    Showing {
        code: Rc<Code>,
        /// `host:port`, as the phone dials it. Not a secret.
        address: String,
    },
    /// Open, with the reason there is no code.
    Failed(String),
}

impl CodeWindow {
    #[must_use]
    pub const fn is_open(&self) -> bool {
        !matches!(self, Self::Closed)
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub access: Fetched<Access>,
    /// Replacing (or first creating) the token.
    pub replace: AsyncAction,
    pub window: CodeWindow,
}

/// Ask this computer's daemon, whichever machine the app is showing.
fn ask_local(
    app: &AppState,
    request: ArchcarRequest,
    apply: impl FnOnce(&mut AppState, Result<Access, DaemonError>) + Send + 'static,
) {
    app.daemon.run(
        move |transport| Access::decode(transport.pinned(&DaemonId::Local)?.send(request)?),
        apply,
    );
}

/// Read where this computer listens and its token.
pub fn load(app: &mut AppState) {
    if !app.screens.host_setup.pairing.access.begin() {
        return;
    }
    ask_local(app, ArchcarRequest::GetRemoteAccess, |app, outcome| {
        app.screens.host_setup.pairing.access.finish(outcome);
    });
}

/// Put the token on the clipboard, marked as a secret so clipboard
/// histories skip it, and cleared after a minute.
pub fn copy_token(app: &mut AppState, tx: &mut Tx) {
    let Some(access) = app.screens.host_setup.pairing.access.value() else {
        return;
    };
    if access.token.is_empty() {
        return;
    }
    // The handle can clear the clipboard early; the timer is enough here.
    let _held = tx.copy_secret(access.token.expose(), CLIPBOARD_HOLD);
    overlay::toast(app, Toast::success(copy::COPIED).detail(copy::COPIED_DETAIL));
}

/// Replace the token, after asking: every paired phone and saved machine
/// stops working until it has the new one. With no token yet there is
/// nothing to break, so that case does not ask.
pub fn ask_replace(app: &mut AppState) {
    let state = &app.screens.host_setup.pairing;
    if state.replace.is_busy() {
        return;
    }
    if state.access.value().is_some_and(|access| access.token.is_empty()) {
        replace(app);
        return;
    }
    overlay::ask(
        app,
        Prompt::confirm(
            copy::REPLACE_TITLE,
            copy::REPLACE_MESSAGE,
            copy::REPLACE_CONFIRM,
            replace,
        )
        .destructive()
        .opener(REPLACE_KEY),
    );
}

fn replace(app: &mut AppState) {
    app.screens.host_setup.pairing.replace = AsyncAction::Busy;
    ask_local(app, ArchcarRequest::RotateRemoteToken, |app, outcome| {
        let state = &mut app.screens.host_setup.pairing;
        match outcome {
            Ok(access) => {
                state.access.set(access);
                state.replace = AsyncAction::Done(copy::REPLACED.to_owned());
                // A code on show holds the old token: draw it again.
                if state.window.is_open() {
                    prepare(app);
                }
            }
            Err(DaemonError::Superseded) => state.replace = AsyncAction::Idle,
            Err(error) => state.replace = AsyncAction::Failed(error.to_string()),
        }
    });
}

/// Open the pairing window. It shows the code once this computer's address
/// is known.
pub fn open_code(app: &mut AppState, tx: &mut Tx) {
    let state = &mut app.screens.host_setup.pairing;
    let ready = state
        .access
        .value()
        .is_some_and(|access| matches!(access.readiness(), Readiness::Ready(_)));
    if !ready {
        return;
    }
    if state.window.is_open() {
        tx.focus_window(window::KEY);
        return;
    }
    state.window = CodeWindow::Preparing;
    // The handle is not kept: the window closes itself, and reports that
    // through `closed`.
    let _window = tx.open_shared_window(window::spec());
    prepare(app);
}

/// Work out the address to advertise, then build the code from the token
/// the app holds at that moment.
fn prepare(app: &mut AppState) {
    let Some(Readiness::Ready(listening)) = app
        .screens
        .host_setup
        .pairing
        .access
        .value()
        .map(Access::readiness)
    else {
        app.screens.host_setup.pairing.window = CodeWindow::Failed(copy::NOT_READY.to_owned());
        return;
    };
    os::run(
        app,
        {
            let listening = listening.clone();
            move |host| reach::advertise(host, &listening)
        },
        move |app, advertised| {
            let state = &mut app.screens.host_setup.pairing;
            if !state.window.is_open() {
                return;
            }
            state.window = match (advertised.host, state.access.value()) {
                (Some(host), Some(access)) => {
                    let address = listening.on_host(&host);
                    let payload = code::Payload {
                        label: advertised.name.as_deref().unwrap_or(copy::THIS_COMPUTER),
                        token: &access.token,
                        address: &address,
                    };
                    match Code::encode(&payload) {
                        Some(code) => CodeWindow::Showing {
                            code: Rc::new(code),
                            address,
                        },
                        None => CodeWindow::Failed(copy::NO_CODE.to_owned()),
                    }
                }
                _ => CodeWindow::Failed(copy::NO_ADDRESS.to_owned()),
            };
        },
    );
}

/// The pairing window closed. The code goes with it.
pub fn closed(app: &mut AppState) {
    app.screens.host_setup.pairing.window = CodeWindow::Closed;
}
