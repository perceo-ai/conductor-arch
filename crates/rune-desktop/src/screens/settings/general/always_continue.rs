//! The switch that continues chats by themselves after a usage limit. The
//! daemon keeps it, so it is the machine's and not this app's.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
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

pub const ROW: &str = "always-continue";

#[derive(Default)]
pub struct State {
    pub enabled: Loaded<bool>,
    /// A change is waiting for its answer.
    busy: bool,
}

fn own(app: &mut AppState) -> &mut State {
    &mut app.screens.settings.general.always_continue
}

fn decode(response: ArchcarResponse) -> Result<bool, DaemonError> {
    expect_response!(response, ArchcarResponse::AlwaysContinue { enabled } => enabled)
}

pub fn load(app: &mut AppState) {
    let state = own(app);
    if !matches!(state.enabled, Loaded::Ready(_)) {
        state.enabled = Loaded::Loading;
    }
    app.daemon
        .clone()
        .request(ArchcarRequest::GetAlwaysContinue, |app, outcome| {
            own(app).enabled = match outcome.and_then(decode) {
                Ok(enabled) => Loaded::Ready(enabled),
                Err(DaemonError::Superseded) => return,
                // A daemon from before this setting answers with every
                // request it knows, which tells a person nothing.
                Err(_) => Loaded::Failed(copy::ALWAYS_CONTINUE_FAILED.to_owned()),
            };
        });
}

/// Set the opposite of what the machine last reported.
pub fn flip(app: &mut AppState) {
    let state = own(app);
    let Loaded::Ready(enabled) = state.enabled else {
        return;
    };
    if state.busy {
        return;
    }
    state.busy = true;
    let request = ArchcarRequest::SetAlwaysContinue { enabled: !enabled };
    app.daemon.clone().request(request, |app, outcome| {
        own(app).busy = false;
        match outcome.and_then(decode) {
            Ok(enabled) => own(app).enabled = Loaded::Ready(enabled),
            Err(DaemonError::Superseded) => {}
            Err(error) => overlay::toast(
                app,
                Toast::error(copy::ALWAYS_CONTINUE_NOT_SAVED).detail(&error.to_string()),
            ),
        }
    });
}

pub fn view(app: &AppState, ui: &Ui) -> El {
    let settings = &app.screens.settings;
    let row = SettingRow::new(ROW, copy::ALWAYS_CONTINUE)
        .detail(copy::ALWAYS_CONTINUE_DETAIL)
        .found(settings.found == Some(ROW));
    match &settings.general.always_continue.enabled {
        Loaded::Loading => {
            row.build(ui, label(page::LOADING, typography::SMALL, ui.theme.text.label))
        }
        Loaded::Failed(reason) => {
            let retry = Button::new(page::RETRY)
                .variant(ButtonVariant::Neutral)
                .on_press(send(Settings::General(Msg::ReadAlwaysContinue)))
                .build(&ui.kit)
                .key("always-continue-retry");
            row.problem(Some(reason)).build(ui, retry)
        }
        Loaded::Ready(enabled) => row.build(
            ui,
            row::switch(
                ui,
                "switch-always-continue",
                copy::ALWAYS_CONTINUE,
                *enabled,
                send(Settings::General(Msg::FlipAlwaysContinue)),
            ),
        ),
    }
}
