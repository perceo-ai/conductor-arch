//! The update card.

use archductor_core::self_update::{InstallChannel, UpdateStatus};
use rune::{El, col, row};
use rune_kit::{ButtonVariant, Callout};

use super::super::card::{self, Card};
use super::{State, apply, ask_force, load, toggle_auto};
use crate::state::AppState;
use crate::strings::host_setup as shared;
use crate::strings::host_setup::daemon_update as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, AsyncAction, AsyncRow, StatusTone, Ui, label};

const KEY: &str = "update-card";

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let ui = &*ui;
    let state = &app.screens.host_setup.daemon_update;
    let card = Card::new(KEY, copy::TITLE)
        .detail(copy::DETAIL)
        .action(card::refresh(
            ui,
            KEY,
            state.status.is_loading() || state.restart.is_some(),
            load,
        ));
    let card = match state.status.value() {
        Some(status) => {
            let (tone, word) = pill(state, status);
            card.pill(tone, word)
        }
        None => card,
    };
    card.children(card::body(ui, KEY, &state.status, load, |status| {
        ready(ui, state, status)
    }))
    .build(ui)
}

fn pill(state: &State, status: &UpdateStatus) -> (StatusTone, &'static str) {
    if state.restart.is_some() || state.apply.is_busy() {
        (StatusTone::Active, shared::WORKING)
    } else if status.update_available || status.restart_pending {
        (StatusTone::Warning, shared::NEEDS_ATTENTION)
    } else {
        (StatusTone::Success, shared::READY)
    }
}

fn ready(ui: &Ui, state: &State, status: &UpdateStatus) -> Vec<El> {
    let mut parts = vec![facts(ui, status)];
    if let Some(sentence) = standing(status) {
        parts.push(card::note(ui, &sentence).key("update-standing"));
    }
    if status.can_self_update {
        parts.push(card::divider(ui));
        parts.push(auto_update(ui, status));
    }
    if state.agents_busy {
        parts.push(
            Callout::warning()
                .title(copy::BUSY_TITLE)
                .description(copy::BUSY_DETAIL)
                .action(card::button(
                    ui,
                    "update-anyway",
                    copy::UPDATE_ANYWAY,
                    ButtonVariant::Danger,
                    ask_force,
                ))
                .build(&ui.kit)
                .key("update-busy"),
        );
    }
    // The row stays after the update, to say how it ended.
    let offered = status.can_self_update && status.update_available;
    if offered || state.apply != AsyncAction::Idle {
        let busy = if state.restart.is_some() {
            copy::RESTARTING
        } else {
            copy::APPLYING
        };
        parts.push(
            AsyncRow::new(
                "update-apply",
                &copy::apply_title(status.latest_version.as_deref().filter(|_| offered)),
                copy::APPLY,
                busy,
            )
            .detail(copy::APPLY_DETAIL)
            .build(ui, &state.apply, apply),
        );
    }
    parts
}

/// The sentence saying where this machine stands, when there is something
/// to say beyond the facts.
fn standing(status: &UpdateStatus) -> Option<String> {
    if status.restart_pending {
        return Some(copy::restart_pending(status.on_disk_version.as_deref()));
    }
    if status.channel == InstallChannel::Development {
        return Some(copy::DEVELOPMENT.to_owned());
    }
    if !status.can_self_update {
        // The machine knows how it was installed and says how to update
        // that; without that, say only that it is not done from here.
        return Some(
            status
                .guidance
                .clone()
                .unwrap_or_else(|| copy::MANAGED.to_owned()),
        );
    }
    (!status.update_available).then(|| copy::UP_TO_DATE.to_owned())
}

fn facts(ui: &Ui, status: &UpdateStatus) -> El {
    let theme = &ui.theme;
    let latest = status.latest_version.as_deref().unwrap_or(copy::NOT_CHECKED);
    let facts = col()
        .w_full()
        .gap(space::SM)
        .child(card::fact(ui, copy::CURRENT, &status.current_version))
        .child(card::fact(ui, copy::LATEST, latest))
        .child(card::fact(ui, copy::CHANNEL, copy::channel(status.channel)));
    let facts = match status.checked_at {
        Some(checked) => facts.child(
            row()
                .w_full()
                .gap(space::LG)
                .child(label(copy::CHECKED, typography::SMALL, theme.text.faint).w(size::FACT_NAME))
                .child(ui::timestamp(ui, &checked.to_string())),
        ),
        None => facts,
    };
    facts.key("update-facts")
}

fn auto_update(ui: &Ui, status: &UpdateStatus) -> El {
    let switch = ui::switch(ui, "update-auto", copy::AUTO, status.auto_update, toggle_auto);
    col()
        .w_full()
        .gap(space::HAIR)
        .child(switch)
        .child(card::note(ui, copy::AUTO_DETAIL))
}
