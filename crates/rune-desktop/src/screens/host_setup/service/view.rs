//! The background service card.

use archductor_core::service::{ServiceDoctorReport, ServiceStatus};
use rune::{El, TextEdit, col, icon, row};
use rune_kit::{Field, TextInput};

use super::super::card::{self, Card};
use super::super::listen::{ListenAddress, ListenChoice, Reach};
use super::{Manager, State, ToolState, ask_remove, check, install, load};
use crate::state::AppState;
use crate::strings::host_setup as shared;
use crate::strings::host_setup::service as copy;
use crate::theme::{size, space, typography};
use crate::ui::{AsyncRow, StatusTone, Ui, icons, label};

const KEY: &str = "service-card";

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let ui = &*ui;
    let state = &app.screens.host_setup.service;
    let card = Card::new(KEY, copy::TITLE)
        .detail(copy::DETAIL)
        .action(card::refresh(ui, KEY, state.status.is_loading(), load));
    let card = match state.status.value().map(pill) {
        Some((tone, word)) => card.pill(tone, word),
        None => card,
    };
    card.children(card::body(ui, KEY, &state.status, load, |status| {
        ready(ui, state, status)
    }))
    .build(ui)
}

/// The one word for where the service stands.
fn pill(status: &ServiceStatus) -> (StatusTone, &'static str) {
    if !Manager::decode(&status.manager).can_install() {
        (StatusTone::Neutral, shared::UNAVAILABLE)
    } else if !status.installed {
        (StatusTone::Neutral, shared::NOT_SET_UP)
    } else if status.running {
        (StatusTone::Success, shared::RUNNING)
    } else {
        (StatusTone::Warning, shared::STOPPED)
    }
}

fn ready(ui: &Ui, state: &State, status: &ServiceStatus) -> Vec<El> {
    let manager = Manager::decode(&status.manager);
    if !manager.can_install() {
        return vec![card::note(ui, copy::UNSUPPORTED).key("service-unsupported")];
    }
    let mut parts = Vec::new();
    if status.installed {
        parts.push(facts(ui, manager, status));
    }
    if !status.warnings.is_empty() {
        parts.push(warnings(ui, &status.warnings));
    }
    parts.push(card::divider(ui));
    parts.push(listen_field(ui, &state.listen));
    let (title, detail, button) = if status.installed {
        (copy::REINSTALL_TITLE, copy::REINSTALL_DETAIL, copy::REINSTALL)
    } else {
        (copy::INSTALL_TITLE, copy::INSTALL_DETAIL, copy::INSTALL)
    };
    parts.push(
        AsyncRow::new("service-install", title, button, copy::INSTALLING)
            .detail(detail)
            .build(ui, &state.install, install),
    );
    if status.installed {
        parts.push(
            AsyncRow::new("service-check", copy::CHECK_TITLE, copy::CHECK, copy::CHECKING)
                .detail(copy::CHECK_DETAIL)
                .build(ui, &state.check, check),
        );
        if let Some(report) = &state.tools {
            parts.push(tools(ui, report));
        }
    }
    // Shown while the answer to a removal is still on the card, too.
    if status.installed || state.remove != crate::ui::AsyncAction::Idle {
        parts.push(card::divider(ui));
        parts.push(
            AsyncRow::new("service-remove", copy::REMOVE_TITLE, copy::REMOVE, copy::REMOVING)
                .detail(copy::REMOVE_DETAIL)
                .destructive()
                .build(ui, &state.remove, ask_remove),
        );
    }
    parts
}

fn facts(ui: &Ui, manager: Manager, status: &ServiceStatus) -> El {
    let listening = match status.listen.as_deref() {
        None => copy::NOT_LISTENING.to_owned(),
        Some(address) => {
            // An address this build cannot read is still shown, as given.
            let network = ListenAddress::parse(address)
                .is_none_or(|address| address.reach() == Reach::Network);
            copy::listening(address, network)
        }
    };
    let starts = if status.boot_persistent {
        copy::STARTS_AT_BOOT
    } else {
        copy::STARTS_AT_SIGN_IN
    };
    col()
        .w_full()
        .gap(space::SM)
        .child(card::fact(ui, copy::MANAGED_BY, copy::manager(manager)))
        .child(card::fact(ui, copy::STARTS, starts))
        .child(card::fact(ui, copy::LISTENING, &listening))
        .key("service-facts")
}

fn warnings(ui: &Ui, warnings: &[String]) -> El {
    let theme = &ui.theme;
    let lines = warnings.iter().map(|warning| {
        row()
            .w_full()
            .gap(space::SM)
            .child(icon(&icons::ALERT, size::ICON_SM).color(theme.status.warning.into()))
            .child(
                label(warning, typography::SMALL, theme.text.body)
                    .wrap()
                    .grow(1.0)
                    .shrink(),
            )
    });
    col()
        .w_full()
        .gap(space::SM)
        .children(lines)
        .role("group")
        .label(copy::WARNINGS)
        .key("service-warnings")
}

/// The address field, with a line saying what the typed value would do.
fn listen_field(ui: &Ui, edit: &TextEdit) -> El {
    let choice = ListenChoice::parse(&edit.text);
    let hint = match choice.as_ref().map(ListenChoice::reach) {
        Err(_) => None,
        Ok(None) => Some(copy::LISTEN_OFF),
        Ok(Some(Reach::ThisComputer)) => Some(copy::LISTEN_LOCAL),
        Ok(Some(Reach::Network)) => Some(copy::LISTEN_NETWORK),
    };
    let example = copy::listen_placeholder();
    let input = TextInput::new(edit)
        .label(copy::LISTEN_LABEL)
        .placeholder(example.as_str())
        .width(None)
        .invalid(choice.is_err())
        .on_edit(|app: &mut AppState| -> &mut TextEdit {
            &mut app.screens.host_setup.service.listen
        })
        .build(&ui.kit)
        .key("service-listen");
    let field = Field::new()
        .label(copy::LISTEN_LABEL)
        .error_opt(choice.is_err().then_some(copy::LISTEN_INVALID))
        .control(input)
        .build(&ui.kit);
    col()
        .w_full()
        .gap(space::SM)
        .child(field)
        .children(hint.map(|hint| card::note(ui, hint).key("service-listen-hint")))
        .child(card::note(ui, &copy::listen_help()))
}

/// The tool check's rows: each tool, whether it is needed, where it stands.
fn tools(ui: &Ui, report: &ServiceDoctorReport) -> El {
    let theme = &ui.theme;
    let rows = report.rows.iter().enumerate().map(|(index, tool)| {
        let state = ToolState::of(tool);
        let (glyph, color) = match state {
            ToolState::Found => (&icons::CIRCLE_CHECK, theme.status.success),
            ToolState::OutsideService => (&icons::ALERT, theme.status.warning),
            ToolState::Missing => (&icons::CIRCLE_X, theme.status.error),
        };
        let need = if tool.required {
            copy::REQUIRED
        } else {
            copy::OPTIONAL
        };
        row()
            .w_full()
            .gap(space::MD)
            .child(icon(glyph, size::ICON_SM).color(color.into()))
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .gap(space::HAIR)
                    .child(
                        row()
                            .items_center()
                            .gap(space::MD)
                            .child(label(&tool.name, typography::SMALL_STRONG, theme.text.heading))
                            .child(label(need, typography::CAPTION, theme.text.faint)),
                    )
                    .child(
                        label(copy::tool_state(state), typography::SMALL, theme.text.label).wrap(),
                    ),
            )
            .role("listitem")
            .label(copy::tool_row(&tool.name, state))
            .key(format!("service-tool-{index}"))
    });
    col()
        .w_full()
        .gap(space::MD)
        .children(rows)
        .role("list")
        .label(copy::TOOLS)
        .key("service-tools")
}
