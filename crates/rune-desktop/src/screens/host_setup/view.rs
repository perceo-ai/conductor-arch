//! The stand-in page: a header, the section tabs, and the section's cards
//! in one readable column.

use rune::{Cx, El, ScrollSpec, col, row};

use super::{
    Section, daemon_update, mcp, pairing, readiness, service, show, skills, usage,
};
use crate::state::AppState;
use crate::strings::host_setup as copy;
use crate::theme::{size, space};
use crate::ui::{PageHeader, Segments, Ui};

pub fn view(app: &AppState, _: &mut Cx<AppState>, ui: &mut Ui) -> El {
    let state = &app.screens.host_setup;
    let header = PageHeader::new(copy::TITLE)
        .detail(&copy::detail(&app.daemon.label()))
        .build(ui);
    let tabs = Section::ALL
        .iter()
        .fold(Segments::tabs("setup-tabs", copy::SECTIONS), |tabs, section| {
            tabs.option(section.title())
        })
        .selected(state.section.index())
        .build(ui, |app, index| {
            if let Some(section) = Section::ALL.get(index) {
                show(app, *section);
            }
        });
    let mut cards = cards(app, ui, state.section);
    if state.section == Section::Machine {
        // On this page the machine's updates sit between its service and
        // its pairing; Settings draws that card under Advanced.
        cards.insert(1, daemon_update::view(app, ui));
    }
    col()
        .w_full()
        .h_full()
        .padding(space::PAGE)
        .gap(space::XL)
        .child(header)
        .child(row().child(tabs))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(
                    col()
                        .w_full()
                        .max_w(size::READABLE)
                        .gap(space::XL)
                        .children(cards)
                        // Keyed by section, so one section's cards are never
                        // mistaken for another's.
                        .key(format!("setup-section-{}", state.section.index())),
                )
                .key("setup-page"),
        )
        .key("host-setup")
}

/// The cards of one section, in reading order. The settings screen draws
/// the same cards in its own sections, and the machine's update card
/// (`daemon_update::view`) under Advanced.
pub fn cards(app: &AppState, ui: &mut Ui, section: Section) -> Vec<El> {
    match section {
        Section::Machine => vec![service::view(app, ui), pairing::view(app, ui)],
        Section::Agents => vec![
            readiness::view(app, ui),
            mcp::view(app, ui),
            skills::view(app, ui),
        ],
        Section::Usage => vec![usage::view(app, ui)],
    }
}
