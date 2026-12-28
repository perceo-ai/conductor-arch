//! The switch that keeps the machine awake while its agents work. The
//! daemon keeps it, so it is the machine's and not this app's.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::keep_awake::KeepAwakeStatus;
use rune::El;
use rune_kit::{Button, ButtonVariant};

use super::Msg;
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::screens::settings::row::{self, SettingRow};
use crate::screens::settings::{Loaded, Msg as Settings, send};
use crate::state::AppState;
use crate::strings::settings as page;
use crate::strings::settings::general as copy;
use crate::theme::typography;
use crate::ui::overlay;
use crate::ui::toast::Toast;
use crate::ui::{Ui, label};

pub const ROW: &str = "keep-awake";

#[derive(Default)]
pub struct State {
    pub status: Loaded<KeepAwakeStatus>,
    /// A change is waiting for its answer.
    busy: bool,
}

fn own(app: &mut AppState) -> &mut State {
    &mut app.screens.settings.general.keep_awake
}

fn decode(response: ArchcarResponse) -> Result<KeepAwakeStatus, DaemonError> {
    expect_response!(response, ArchcarResponse::KeepAwakeStatus { status } => status)
}

pub fn load(app: &mut AppState) {
    let state = own(app);
    if !matches!(state.status, Loaded::Ready(_)) {
        state.status = Loaded::Loading;
    }
    app.daemon
        .clone()
        .request(ArchcarRequest::GetKeepAwake, |app, outcome| {
            own(app).status = match outcome.and_then(decode) {
                Ok(status) => Loaded::Ready(status),
                Err(DaemonError::Superseded) => return,
                // A daemon from before this setting answers with every
                // request it knows, which tells a person nothing.
                Err(_) => Loaded::Failed(copy::KEEP_AWAKE_FAILED.to_owned()),
            };
        });
}

/// Set the opposite of what the machine last reported.
pub fn flip(app: &mut AppState) {
    let state = own(app);
    let Loaded::Ready(status) = &state.status else {
        return;
    };
    if state.busy {
        return;
    }
    let enabled = !status.enabled;
    state.busy = true;
    app.daemon
        .clone()
        .request(ArchcarRequest::SetKeepAwake { enabled }, |app, outcome| {
            own(app).busy = false;
            match outcome.and_then(decode) {
                Ok(status) => own(app).status = Loaded::Ready(status),
                Err(DaemonError::Superseded) => {}
                Err(error) => overlay::toast(
                    app,
                    Toast::error(copy::KEEP_AWAKE_NOT_SAVED).detail(&error.to_string()),
                ),
            }
        });
}

pub fn view(app: &AppState, ui: &Ui) -> El {
    let settings = &app.screens.settings;
    let row = SettingRow::new(ROW, copy::KEEP_AWAKE)
        .detail(copy::KEEP_AWAKE_DETAIL)
        .found(settings.found == Some(ROW));
    let quiet = |text: &str| label(text, typography::SMALL, ui.theme.text.label);
    match &settings.general.keep_awake.status {
        Loaded::Loading => row.build(ui, quiet(page::LOADING)),
        Loaded::Failed(reason) => {
            let retry = Button::new(page::RETRY)
                .variant(ButtonVariant::Neutral)
                .on_press(send(Settings::General(Msg::ReadKeepAwake)))
                .build(&ui.kit)
                .key("keep-awake-retry");
            row.problem(Some(reason)).build(ui, retry)
        }
        Loaded::Ready(status) if !status.supported => {
            row.build(ui, quiet(copy::KEEP_AWAKE_UNSUPPORTED))
        }
        Loaded::Ready(status) => row.build(
            ui,
            row::switch(
                ui,
                "switch-keep-awake",
                copy::KEEP_AWAKE,
                status.enabled,
                send(Settings::General(Msg::FlipKeepAwake)),
            ),
        ),
    }
}
