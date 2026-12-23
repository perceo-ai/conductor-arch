//! The General section's rows.

use rune::{El, col};
use rune_kit::{Button, ButtonVariant};

use super::{AGENT_ROW, MODEL_ROW, Msg, QUIET_ROW, TURN_SOUND_ROW, shortcuts};
use crate::domain::models;
use crate::screens::settings::row::{SettingRow, group};
use crate::screens::settings::{Loaded, Msg as Settings, send, update};
use crate::state::AppState;
use crate::strings::settings as page;
use crate::strings::settings::general as copy;
use crate::theme::{space, typography};
use crate::ui::{self, PageHeader, Select, Ui, label};

fn say(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    send(Settings::General(msg))
}

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let header = PageHeader::new(page::GENERAL)
        .detail(page::GENERAL_DETAIL)
        .build(ui);
    let chats = chats(app, ui);
    let reset_all = Button::new(copy::RESET_ALL)
        .variant(ButtonVariant::Neutral)
        .disabled(app.prefs.keymap.is_default())
        .on_press(say(Msg::AskResetAll))
        .build(&ui.kit)
        .key("shortcuts-reset-all");
    col()
        .w_full()
        .gap(space::XL)
        .child(header)
        .child(group(ui, copy::CHATS, chats))
        .child(group(ui, copy::SOUNDS, sounds(app, ui)))
        .child(group(ui, copy::KEYBOARD, shortcuts::rows(app, ui)))
        .child(rune::row().w_full().justify_end().child(reset_all))
}

fn chats(app: &AppState, ui: &mut Ui) -> Vec<El> {
    let state = &app.screens.settings;
    let chosen = app.prefs.chat.default_model.as_ref();
    let agent_row = SettingRow::new(AGENT_ROW, copy::AGENT)
        .detail(copy::AGENT_DETAIL)
        .found(state.found == Some(AGENT_ROW));
    let agents = match &state.general.agents {
        Loaded::Ready(agents) => agents,
        Loaded::Loading => {
            let waiting = label(page::LOADING, typography::SMALL, ui.theme.text.label);
            return vec![agent_row.build(ui, waiting)];
        }
        Loaded::Failed(reason) => {
            let retry = Button::new(page::RETRY)
                .variant(ButtonVariant::Neutral)
                .on_press(say(Msg::Reload))
                .build(&ui.kit)
                .key("agents-retry");
            let problem = page::because(copy::AGENTS_FAILED, reason);
            return vec![agent_row.problem(Some(&problem)).build(ui, retry)];
        }
    };
    if agents.is_empty() {
        let none = label(copy::NO_AGENTS, typography::SMALL, ui.theme.text.label);
        return vec![agent_row.build(ui, none)];
    }
    let agent = Select::new("default-agent", copy::AGENT)
        .choices(agents.iter().map(|agent| (agent.key.as_str(), agent.name.as_str())))
        .current(chosen.map(|choice| choice.agent.as_str()))
        .placeholder(copy::AGENT_PLACEHOLDER)
        .build(app, ui, |app, id| {
            update(app, Settings::General(Msg::PickAgent(id.to_owned())));
        });
    let mut rows = vec![agent_row.build(ui, agent)];
    if let Some(choice) = chosen {
        let offered = models::models(&choice.agent);
        let model = Select::new("default-model", copy::MODEL)
            .choices(offered.iter().map(|model| (model.id.as_str(), model.label.as_str())))
            .current(Some(choice.model.as_str()))
            .placeholder(copy::MODEL_PLACEHOLDER)
            .build(app, ui, |app, id| {
                update(app, Settings::General(Msg::PickModel(id.to_owned())));
            });
        rows.push(
            SettingRow::new(MODEL_ROW, copy::MODEL)
                .detail(copy::MODEL_DETAIL)
                .found(state.found == Some(MODEL_ROW))
                .build(ui, model),
        );
    }
    rows
}

fn sounds(app: &AppState, ui: &Ui) -> Vec<El> {
    let found = app.screens.settings.found;
    let sounds = &app.prefs.sounds;
    let mut rows = vec![
        SettingRow::new(TURN_SOUND_ROW, copy::TURN_SOUND)
            .detail(copy::TURN_SOUND_DETAIL)
            .found(found == Some(TURN_SOUND_ROW))
            .build(
                ui,
                ui::switch(
                    ui,
                    "switch-turn-sound",
                    copy::TURN_SOUND,
                    sounds.turn_finished,
                    say(Msg::FlipTurnSound),
                ),
            ),
    ];
    // The second switch only means something while the first is on.
    if sounds.turn_finished {
        rows.push(
            SettingRow::new(QUIET_ROW, copy::QUIET)
                .detail(copy::QUIET_DETAIL)
                .found(found == Some(QUIET_ROW))
                .build(
                    ui,
                    ui::switch(
                        ui,
                        "switch-quiet",
                        copy::QUIET,
                        sounds.quiet_when_viewing,
                        say(Msg::FlipQuiet),
                    ),
                ),
        );
    }
    rows
}
