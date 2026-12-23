//! The card: how many skills there are, how far apart the agents are, and
//! the list.

use archductor_core::skills::Skill;
use rune::{El, col, row};
use rune_kit::ButtonVariant;

use super::{load, sync, sync_view};
use crate::screens::host_setup::card::{self, Card};
use crate::state::AppState;
use crate::strings::host_setup as shared;
use crate::strings::host_setup::skills as copy;
use crate::theme::{size, space, typography};
use crate::ui::{EmptyState, StatusTone, Ui, icons, label};

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let state = &app.screens.host_setup.skills;
    sync_view::dialog(app, ui);
    let reading = state.skills.is_loading() || state.sync.inventory.is_loading();
    let frame = Card::new("skills-card", copy::TITLE)
        .action(card::button(
            ui,
            "skills-sync",
            copy::OPEN_SYNC,
            ButtonVariant::Neutral,
            sync::open,
        ))
        .action(card::refresh(ui, "skills", reading, load));
    let frame = match state.skills.value() {
        Some(skills) => frame.detail(&copy::count(skills.len())),
        None => frame,
    };
    // How many writes a full sync would make is how far apart the agents are.
    let pending = state.sync.inventory.value().map(|plan| plan.actions.len());
    let frame = match pending {
        Some(0) => frame.pill(StatusTone::Success, shared::READY),
        Some(_) => frame.pill(StatusTone::Warning, shared::NEEDS_ATTENTION),
        None => frame,
    };
    frame
        .children(card::body(ui, "skills", &state.skills, load, |skills| {
            let drift = pending.map(|pending| {
                let words = match pending {
                    0 => copy::IN_SYNC.to_owned(),
                    pending => copy::pending(pending),
                };
                card::note(ui, &words).key("skills-drift")
            });
            drift.into_iter().chain(list(app, ui, skills)).collect()
        }))
        .build(ui)
}

fn list(app: &AppState, ui: &Ui, skills: &[Skill]) -> Vec<El> {
    if skills.is_empty() {
        return vec![
            col()
                .w_full()
                .h(size::SWATCH)
                .child(
                    EmptyState::new(&icons::BOLT, copy::EMPTY_TITLE, copy::EMPTY_DETAIL).build(ui),
                )
                .key("skills-empty"),
        ];
    }
    let mut rows = vec![card::divider(ui)];
    rows.extend(skills.iter().map(|skill| one(app, ui, skill)));
    rows
}

/// One skill: its name, where it came from when that is a plugin (sync
/// leaves those alone), what it does, and which agents have it.
fn one(app: &AppState, ui: &Ui, skill: &Skill) -> El {
    let theme = &ui.theme;
    let name = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(label(&skill.name, typography::BODY_STRONG, theme.text.heading).truncate())
        .children(
            skill
                .plugin
                .then(|| label(copy::PLUGIN, typography::CAPTION, theme.text.faint)),
        );
    let description = (!skill.description.trim().is_empty())
        .then(|| label(&skill.description, typography::SMALL, theme.text.label).wrap());
    let agents = app
        .screens
        .host_setup
        .providers
        .display_all(&skill.providers);
    col()
        .w_full()
        .gap(space::HAIR)
        .child(name)
        .children(description)
        .child(label(
            &copy::available_to(&agents),
            typography::SMALL,
            theme.text.faint,
        ))
        .key(format!("skill-{}", skill.name))
}
