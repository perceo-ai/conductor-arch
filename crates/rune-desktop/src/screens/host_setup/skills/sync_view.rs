//! The sync dialog: which agents to write into, what to sync, and exactly
//! which files that would write. The preview is the point: this writes
//! into each agent's own configuration, files the person did not hand us,
//! so every write is listed before any is made.

use archductor_core::skill_sync::SyncPlan;
use rune::{El, ScrollSpec, col, row};
use rune_kit::{Button, ButtonVariant, Checkbox};

use super::sync::{self, Choice, DIALOG, Item, Kind, State, Write};
use crate::screens::host_setup::card;
use crate::screens::host_setup::providers::Names;
use crate::state::AppState;
use crate::strings::dialog as dialog_copy;
use crate::strings::host_setup::skills as copy;
use crate::theme::{size, space, typography};
use crate::ui::dialog::{Dialog, DialogWidth};
use crate::ui::{AsyncAction, Ui, label, overlay};

/// Draw the dialog into the overlay layer when it is open.
pub fn dialog(app: &AppState, ui: &mut Ui) {
    if !app.overlays.is_open(DIALOG) {
        return;
    }
    let state = &app.screens.host_setup.skills.sync;
    let names = &app.screens.host_setup.providers;
    let content = card::body(ui, "sync", &state.inventory, sync::load, |plan| {
        if plan.skills.is_empty() && plan.mcp_servers.is_empty() {
            return vec![card::note(ui, copy::NOTHING_TO_SYNC).key("sync-nothing")];
        }
        vec![
            agents(ui, state, names, plan),
            items(ui, state, names, plan),
            preview(ui, state, names),
        ]
    });
    let remote = app.daemon.is_remote().then(|| app.daemon.label());
    let writes = state.preview.value().map_or(0, Vec::len);
    let busy = state.apply.is_busy();
    let cancel = Button::new(dialog_copy::CANCEL)
        .variant(ButtonVariant::Ghost)
        .on_press(overlay::close(DIALOG))
        .build(&ui.kit)
        .key("sync-cancel");
    let apply_label = match (busy, writes) {
        (true, _) => copy::SYNCING.to_owned(),
        (false, 0) => copy::SYNC_NOTHING.to_owned(),
        (false, writes) => copy::sync_changes(writes),
    };
    let apply = Button::new(&apply_label)
        .variant(if busy {
            ButtonVariant::Loading
        } else {
            ButtonVariant::Contrast
        })
        // Off while the plan is being read: what the button would write
        // must be what the preview shows.
        .disabled(busy || writes == 0 || state.preview.is_loading())
        .on_press(sync::apply)
        .build(&ui.kit)
        .key("sync-apply");
    let failure = match &state.apply {
        AsyncAction::Failed(reason) => Some(
            label(reason, typography::SMALL, ui.theme.status.error)
                .wrap()
                .w_full()
                .role("status")
                .live_region(rune::LiveRegion::Assertive)
                .key("sync-error"),
        ),
        _ => None,
    };
    content
        .into_iter()
        .chain(failure)
        .fold(
            Dialog::new(DIALOG, copy::SYNC_TITLE)
                .description(&copy::sync_where(remote.as_deref()))
                .width(DialogWidth::Wide)
                .opener("skills-sync"),
            Dialog::child,
        )
        .action(cancel)
        .action(apply)
        .build(app, ui);
}

fn heading(ui: &Ui, text: &str) -> El {
    label(text, typography::OVERLINE, ui.theme.text.faint).role("heading")
}

fn checkbox(ui: &Ui, key: String, name: &str, detail: Option<String>, state: &State, choice: Choice) -> El {
    let checkbox = Checkbox::new(state.is_chosen(&choice)).label(name);
    let checkbox = match detail {
        Some(detail) => checkbox.description(detail),
        None => checkbox,
    };
    checkbox
        .on_toggle(move |app: &mut AppState| sync::toggle(app, choice.clone()))
        .build(&ui.kit)
        .key(key)
}

/// The agents to write into, by the names people know them by.
fn agents(ui: &Ui, state: &State, names: &Names, plan: &SyncPlan) -> El {
    let boxes = plan.providers.iter().map(|agent| {
        checkbox(
            ui,
            format!("sync-agent-{agent}"),
            &names.display(agent),
            None,
            state,
            Choice::Agent(agent.clone()),
        )
    });
    col()
        .w_full()
        .gap(space::MD)
        .child(heading(ui, copy::SYNC_INTO))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(space::XL)
                .flex_wrap()
                .children(boxes),
        )
}

/// Everything there is to sync. Each row says which chosen agents lack it.
fn items(ui: &Ui, state: &State, names: &Names, plan: &SyncPlan) -> El {
    let row_for = |key: String, kind: &str, name: &String, have: &[String], can: &[String], item: Item| {
        // Only agents that can hold this kind: one may take MCP servers
        // and have nowhere to put a skill.
        let missing: Vec<String> = can
            .iter()
            .filter(|agent| !have.contains(*agent) && !state.agents_left_out.contains(*agent))
            .cloned()
            .collect();
        let detail = copy::item_state(kind, &names.display_all(&missing));
        checkbox(ui, key, name, Some(detail), state, Choice::Item(item))
    };
    let targets = |listed: &'_ Vec<String>| -> Vec<String> {
        // A daemon from before the two lists existed sends neither.
        if listed.is_empty() {
            plan.providers.clone()
        } else {
            listed.clone()
        }
    };
    let (skill_agents, server_agents) = (targets(&plan.skill_providers), targets(&plan.mcp_providers));
    let skills = plan.skills.iter().map(|(name, have)| {
        row_for(
            format!("sync-skill-{name}"),
            copy::SKILL,
            name,
            have,
            &skill_agents,
            Item::Skill(name.clone()),
        )
    });
    let servers = plan.mcp_servers.iter().map(|(name, have)| {
        row_for(
            format!("sync-server-{name}"),
            copy::SERVER,
            name,
            have,
            &server_agents,
            Item::Server(name.clone()),
        )
    });
    let rows: Vec<El> = skills.chain(servers).collect();
    col()
        .w_full()
        .gap(space::MD)
        .child(heading(ui, copy::SYNC_ITEMS))
        .child(
            col()
                .w_full()
                .max_h(size::SWATCH)
                .gap(space::MD)
                .scroll(ScrollSpec { stick_bottom: false })
                .children(rows)
                .key("sync-items"),
        )
}

/// The files the current choice would write.
fn preview(ui: &Ui, state: &State, names: &Names) -> El {
    let theme = &ui.theme;
    let lines: Vec<El> = match state.preview.value() {
        _ if state.selection().is_none() => {
            vec![card::note(ui, copy::NOTHING_CHOSEN).key("sync-none-chosen")]
        }
        None if state.preview.error().is_none() => {
            vec![card::note(ui, copy::READING_PLAN).role("status").key("sync-reading")]
        }
        None => Vec::new(),
        Some(writes) if writes.is_empty() => {
            vec![card::note(ui, copy::NOTHING_TO_WRITE).key("sync-in-sync")]
        }
        Some(writes) => writes.iter().map(|write| line(ui, names, write)).collect(),
    };
    let problem = state.preview.error().map(|reason| {
        label(reason, typography::SMALL, theme.status.error)
            .wrap()
            .w_full()
            .role("status")
            .key("sync-preview-problem")
    });
    col()
        .w_full()
        .gap(space::MD)
        .child(heading(ui, copy::SYNC_PREVIEW))
        .children(problem)
        .child(
            col()
                .w_full()
                .max_h(size::SWATCH)
                .gap(space::MD)
                .scroll(ScrollSpec { stick_bottom: false })
                .children(lines)
                .key("sync-preview"),
        )
}

/// One write: what goes to which agent, the file it lands in, and a plain
/// warning when a file is already there.
fn line(ui: &Ui, names: &Names, write: &Write) -> El {
    let theme = &ui.theme;
    let kind = match write.kind {
        Kind::Skill => copy::SKILL,
        Kind::Server => copy::SERVER,
        Kind::Unknown => copy::OTHER,
    };
    let what = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(label(kind, typography::CAPTION_STRONG, theme.text.faint))
        .child(
            label(
                &copy::write_line(&write.item, &names.display(&write.agent)),
                typography::SMALL_STRONG,
                theme.text.body,
            )
            .truncate(),
        );
    let overwrite = write
        .overwrite
        .then(|| label(copy::OVERWRITE, typography::SMALL, theme.status.warning).wrap());
    col()
        .w_full()
        .gap(space::HAIR)
        .child(what)
        .child(label(&write.target, typography::CODE_SMALL, theme.text.faint).wrap())
        .children(overwrite)
}
