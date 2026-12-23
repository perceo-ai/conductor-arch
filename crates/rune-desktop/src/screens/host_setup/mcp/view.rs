//! The card: one row per agent, then the two actions that cover them all.

use rune::{El, col, row};

use super::{Client, Standing, State, Target, ask_remove, load, set};
use crate::screens::host_setup::card::{self, Card};
use crate::state::AppState;
use crate::strings::host_setup as shared;
use crate::strings::host_setup::mcp as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, AsyncRow, StatusTone, Ui, label};

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let state = &app.screens.host_setup.mcp;
    let frame = Card::new("mcp-card", copy::TITLE)
        .detail(copy::DETAIL)
        .action(card::refresh(ui, "mcp", state.clients.is_loading(), load));
    let frame = match state.clients.value().map(Vec::as_slice).map(summary) {
        Some((tone, text)) => frame.pill(tone, text),
        None => frame,
    };
    frame
        .children(card::body(ui, "mcp", &state.clients, load, |clients| {
            rows(app, ui, state, clients)
        }))
        .build(ui)
}

/// The card's own pill: how the machine's agents stand taken together.
fn summary(clients: &[Client]) -> (StatusTone, &'static str) {
    let count = |standing| {
        clients
            .iter()
            .filter(|client| client.standing == standing)
            .count()
    };
    match (count(Standing::Registered), count(Standing::NotRegistered)) {
        (0, 0) => (StatusTone::Neutral, shared::UNAVAILABLE),
        (0, _) => (StatusTone::Neutral, shared::NOT_SET_UP),
        (_, 0) => (StatusTone::Success, shared::READY),
        _ => (StatusTone::Warning, shared::NEEDS_ATTENTION),
    }
}

fn rows(app: &AppState, ui: &Ui, state: &State, clients: &[Client]) -> Vec<El> {
    if clients
        .iter()
        .all(|client| client.standing == Standing::NotInstalled)
    {
        return vec![card::note(ui, copy::NO_AGENTS).key("mcp-none")];
    }
    let mut rows: Vec<El> = clients.iter().map(|client| agent(app, ui, state, client)).collect();
    rows.push(card::divider(ui));
    rows.push(
        AsyncRow::new("mcp-all", copy::ALL_TITLE, copy::REGISTER_ALL, copy::REGISTERING)
            .detail(copy::ALL_DETAIL)
            .build(ui, &state.register_all, |app| set(app, Target::All, true)),
    );
    if clients
        .iter()
        .any(|client| client.standing == Standing::Registered)
    {
        rows.push(
            AsyncRow::new(
                "mcp-remove-all",
                copy::REMOVE_ALL_TITLE,
                copy::REMOVE_ALL,
                copy::REMOVING,
            )
            .detail(copy::REMOVE_ALL_DETAIL)
            .destructive()
            .build(ui, &state.remove_all, |app| {
                ask_remove(app, Target::All, "mcp-remove-all-button");
            }),
        );
    }
    rows
}

/// One agent: its standing as a pill in a column of its own, so the names
/// line up, then the name, what that standing means, and the one action
/// that changes it.
fn agent(app: &AppState, ui: &Ui, state: &State, client: &Client) -> El {
    let name = app.screens.host_setup.providers.display(&client.key);
    let key = format!("mcp-{}", client.key);
    let (tone, word, sentence) = match client.standing {
        Standing::Registered => (StatusTone::Success, shared::ON, copy::REGISTERED),
        Standing::NotRegistered => (StatusTone::Neutral, shared::OFF, copy::NOT_REGISTERED),
        Standing::NotInstalled => (StatusTone::Neutral, shared::UNAVAILABLE, copy::NOT_INSTALLED),
    };
    let target = Target::One(client.key.clone());
    let words = match client.standing {
        Standing::Registered => {
            let opener = format!("{key}-button");
            AsyncRow::new(&key, &name, copy::REMOVE, copy::REMOVING)
                .detail(sentence)
                .destructive()
                .build(ui, state.action(&client.key), move |app| {
                    ask_remove(app, target.clone(), &opener);
                })
        }
        Standing::NotRegistered => AsyncRow::new(&key, &name, copy::REGISTER, copy::REGISTERING)
            .detail(sentence)
            .build(ui, state.action(&client.key), move |app| {
                set(app, target.clone(), true);
            }),
        // Nothing to press: there is no agent to register with.
        Standing::NotInstalled => {
            let theme = &ui.theme;
            col()
                .w_full()
                .gap(space::HAIR)
                .child(label(&name, typography::BODY_STRONG, theme.text.heading).truncate())
                .child(label(sentence, typography::SMALL, theme.text.label).wrap())
                .key(key.clone())
        }
    };
    row()
        .w_full()
        .gap(space::LG)
        .child(
            row()
                .w(size::FACT_NAME)
                .child(ui::status_pill(ui, tone, word).key(format!("{key}-pill"))),
        )
        .child(col().grow(1.0).shrink().child(words))
        .role("group")
        .label(name)
}
