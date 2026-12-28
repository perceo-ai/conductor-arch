//! The General section's rows.

use rune::{El, col};
use rune_kit::{Button, ButtonVariant};

use super::{
    AGENT_ROW, Msg, QUIET_ROW, TURN_SOUND_ROW, always_continue, keep_awake, shortcuts,
};
use crate::screens::settings::row::{self, SettingRow, group};
use crate::screens::settings::{Loaded, Msg as Settings, send, update};
use crate::state::AppState;
use crate::strings::settings as page;
use crate::strings::settings::general as copy;
use crate::theme::{space, typography};
use crate::ui::{AgentModelSelect, PageHeader, Ui, label};

fn say(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    send(Settings::General(msg))
}

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let header = PageHeader::new(page::GENERAL)
        .detail(page::GENERAL_DETAIL)
        .build(ui);
    let chats = chats(app, ui);
    col()
        .w_full()
        .gap(space::XL)
        .child(header)
        .child(group(ui, copy::CHATS, chats))
        .child(group(ui, copy::LIMITS, vec![always_continue::view(app, ui)]))
        .child(group(ui, copy::SOUNDS, sounds(app, ui)))
        .child(group(ui, copy::POWER, vec![keep_awake::view(app, ui)]))
        .children(shortcuts::groups(app, ui))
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
    // One list, as Electron's "Agent and model" select was: picking a
    // model picks its agent.
    let select = AgentModelSelect::new("default-agent")
        .label(copy::AGENT)
        .agents(agents.iter().map(|agent| (agent.key.as_str(), agent.name.as_str())))
        .placeholder(copy::AGENT_PLACEHOLDER);
    let select = match chosen {
        Some(choice) => select.current(&choice.agent, Some(choice.model.as_str())),
        None => select,
    };
    let select = select.build(app, ui, |app, agent, model| {
        // Settings lists only agents that offer models, so there is one.
        if let Some(model) = model {
            let (agent, model) = (agent.to_owned(), model.to_owned());
            update(app, Settings::General(Msg::Pick { agent, model }));
        }
    });
    vec![agent_row.build(ui, select)]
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
                row::switch(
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
                    row::switch(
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
