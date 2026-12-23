//! The pairing card. It shows where this computer can be reached and what
//! is in the way, never the token itself.

use rune::{El, Tx, row};
use rune_kit::{Button, ButtonVariant};

use super::super::card::{self, Card};
use super::super::listen::ListenAddress;
use super::{Access, Readiness, ask_replace, copy_token, load, open_code};
use crate::state::AppState;
use crate::strings::host_setup as words;
use crate::strings::host_setup::pairing as copy;
use crate::theme::space;
use crate::ui::{AsyncRow, StatusTone, Ui};

const KEY: &str = "pairing-card";

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let state = &app.screens.host_setup.pairing;
    let readiness = state.access.value().map(Access::readiness);
    let card = Card::new(KEY, copy::TITLE)
        .detail(copy::DETAIL)
        .action(card::refresh(ui, KEY, state.access.is_loading(), load));
    let card = match &readiness {
        Some(readiness) => {
            let (tone, word) = pill(readiness);
            card.pill(tone, word)
        }
        None => card,
    };
    // Pairing is about the computer in front of the person. Say so when the
    // rest of the page is about another machine.
    let elsewhere = app
        .daemon
        .is_remote()
        .then(|| card::note(ui, &copy::about_this_computer(&app.daemon.label())));
    let body = card::body(ui, KEY, &state.access, load, |access| {
        ready(app, ui, access)
    });
    card.children(elsewhere).children(body).build(ui)
}

const fn pill(readiness: &Readiness) -> (StatusTone, &'static str) {
    match readiness {
        Readiness::Ready(_) => (StatusTone::Success, words::READY),
        Readiness::NotListening => (StatusTone::Neutral, words::NOT_SET_UP),
        Readiness::ThisComputerOnly | Readiness::NoToken | Readiness::Unreadable => {
            (StatusTone::Warning, words::NEEDS_ATTENTION)
        }
    }
}

/// What is in the way, and what to do about it.
const fn obstacle(readiness: &Readiness) -> Option<&'static str> {
    match readiness {
        Readiness::Ready(_) => None,
        Readiness::NotListening => Some(copy::NOT_LISTENING),
        Readiness::ThisComputerOnly => Some(copy::THIS_COMPUTER_ONLY),
        Readiness::NoToken => Some(copy::NO_TOKEN),
        Readiness::Unreadable => Some(copy::UNREADABLE),
    }
}

fn reachable_at(address: &ListenAddress) -> String {
    if address.is_every_address() {
        copy::every_address(address.port)
    } else {
        address.on_host(&address.host)
    }
}

fn ready(app: &AppState, ui: &Ui, access: &Access) -> Vec<El> {
    let state = &app.screens.host_setup.pairing;
    let readiness = access.readiness();
    let can_pair = matches!(readiness, Readiness::Ready(_));
    let has_token = !access.token.is_empty();
    let show = Button::new(copy::SHOW_CODE)
        .variant(ButtonVariant::Contrast)
        .disabled(!can_pair)
        .on_press(|app: &mut AppState, tx: &mut Tx| open_code(app, tx))
        .build(&ui.kit)
        .key("pairing-show-code");
    let copy_button = Button::new(copy::COPY_TOKEN)
        .variant(ButtonVariant::Neutral)
        .disabled(!has_token)
        .on_press(|app: &mut AppState, tx: &mut Tx| copy_token(app, tx))
        .build(&ui.kit)
        .key("pairing-copy-token");
    let token = if has_token {
        AsyncRow::new(
            "pairing-token",
            copy::TOKEN_TITLE,
            copy::REPLACE,
            copy::REPLACING,
        )
        .detail(copy::TOKEN_DETAIL)
        .destructive()
    } else {
        AsyncRow::new(
            "pairing-token",
            copy::TOKEN_TITLE,
            copy::CREATE,
            copy::CREATING,
        )
        .detail(copy::TOKEN_MISSING_DETAIL)
    };
    let facts = match &readiness {
        Readiness::Ready(address) => Some(card::fact(ui, copy::ADDRESS, &reachable_at(address))),
        _ => None,
    };
    obstacle(&readiness)
        .map(|text| card::note(ui, text).key("pairing-obstacle"))
        .into_iter()
        .chain(facts)
        .chain([
            card::fact(ui, copy::TOKEN_FILE, &access.token_path),
            row()
                .w_full()
                .items_center()
                .gap(space::MD)
                .child(show)
                .child(copy_button),
            card::divider(ui),
            token.build(ui, &state.replace, ask_replace),
        ])
        .collect()
}
