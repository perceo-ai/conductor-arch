//! Draws the Dashboard: header, repository tabs, the task strip, the board.

use rune::{El, ScrollSpec, Transition, col, row};
use rune_kit::{Button, ButtonVariant};

use super::model::{self, Body, Column};
use super::update::{Msg, update};
use super::{card, tasks};
use crate::domain::Stage;
use crate::screens::dialogs::Dialog;
use crate::state::AppState;
use crate::strings::{self, dashboard as copy};
use crate::theme::{radius, space, typography};
use crate::ui::{self, EmptyState, PageHeader, Segments, Ui, icons, label};

/// A press handler that opens `dialog`. `opener` is the key of the button,
/// which gets focus back when the dialog closes.
fn open(dialog: Dialog, opener: &'static str) -> impl Fn(&mut AppState) + 'static {
    move |app| {
        let dialog = dialog.clone();
        update(app, Msg::Open { dialog, opener });
    }
}

const NEW_WORKSPACE_KEY: &str = "dashboard-new-workspace";
const ADD_REPOSITORY_KEY: &str = "dashboard-add-repository";

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let repository = model::selected_repository(app);
    let header = PageHeader::new(copy::TITLE).detail(copy::DETAIL);
    let header = match repository {
        Some(repository) => header.action(
            Button::new(copy::NEW_WORKSPACE)
                .variant(ButtonVariant::Contrast)
                .on_press(open(
                    Dialog::NewWorkspace {
                        repository: repository.to_owned(),
                    },
                    NEW_WORKSPACE_KEY,
                ))
                .build(&ui.kit)
                .help(copy::new_workspace_in(repository))
                .key(NEW_WORKSPACE_KEY),
        ),
        None => header,
    };
    let page = col()
        .w_full()
        .h_full()
        .padding(space::PAGE)
        .gap(space::XL)
        .child(header.build(ui))
        .child(row().child(tabs(app, ui, repository)));
    let page = match model::body(app) {
        Body::Loading => page.child(ui::empty_state(
            ui,
            &icons::LOADER_CIRCLE,
            copy::LOADING,
            strings::connection::CONNECTING,
        )),
        Body::NoRepositories => {
            let add = Button::new(copy::ADD_REPOSITORY)
                .variant(ButtonVariant::Contrast)
                .on_press(open(Dialog::AddRepository, ADD_REPOSITORY_KEY))
                .build(&ui.kit)
                .key(ADD_REPOSITORY_KEY);
            page.child(
                EmptyState::new(
                    &icons::FOLDER,
                    copy::NO_REPOSITORIES,
                    copy::NO_REPOSITORIES_DETAIL,
                )
                .action(add)
                .build(ui)
                .key("dashboard-empty"),
            )
        }
        Body::Board => {
            let page = match tasks::strip(app, ui, repository) {
                Some(strip) => page.child(strip),
                None => page,
            };
            let columns = model::board(app.inventory.workspaces(), repository);
            page.child(board(app, ui, &columns))
        }
    };
    page.key("dashboard")
}

/// "All", then one tab per repository in the daemon's order.
fn tabs(app: &AppState, ui: &Ui, repository: Option<&str>) -> El {
    let names: Vec<String> = app
        .inventory
        .repositories()
        .iter()
        .map(|repository| repository.name.clone())
        .collect();
    let selected = repository
        .and_then(|selected| names.iter().position(|name| name == selected))
        .map_or(0, |index| index + 1);
    names
        .iter()
        .fold(
            Segments::tabs("dashboard-repositories", copy::REPOSITORIES).option(copy::ALL),
            |tabs, name| tabs.option(name),
        )
        .selected(selected)
        .build(ui, move |app, index| {
            let repository = index.checked_sub(1).and_then(|at| names.get(at)).cloned();
            update(app, Msg::ShowRepository(repository));
        })
}

fn board(app: &AppState, ui: &mut Ui, columns: &[Column]) -> El {
    let columns: Vec<El> = columns
        .iter()
        .enumerate()
        .map(|(index, column)| self::column(app, ui, column, index))
        .collect();
    row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::LG)
        .children(columns)
        .key("dashboard-board")
}

/// The stage as part of a key.
const fn stage_key(stage: Stage) -> &'static str {
    match stage {
        Stage::NeedsYou => "needs-you",
        Stage::Running => "running",
        Stage::Review => "review",
        Stage::Ready => "ready",
        Stage::Archived => "archived",
    }
}

/// One column. Columns rise in one after another when the board appears;
/// `index` is the column's place in that order.
fn column(app: &AppState, ui: &mut Ui, column: &Column, index: usize) -> El {
    let theme = ui.theme;
    let stage = stage_key(column.stage);
    let title = strings::workspaces::stage(column.stage);
    let head = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(ui::stage_dot(ui, column.stage))
        .child(label(title, typography::SMALL_STRONG, theme.text.heading).role("heading"))
        .child(
            label(
                &column.cards.len().to_string(),
                typography::SMALL,
                theme.text.label,
            )
            .key(format!("dashboard-count-{stage}")),
        );
    let cards: Vec<El> = if column.cards.is_empty() {
        vec![
            label(copy::empty(column.stage), typography::SMALL, theme.text.label)
                .wrap()
                .key(format!("dashboard-empty-{stage}")),
        ]
    } else {
        column
            .cards
            .iter()
            .map(|one| card::card(app, ui, one))
            .collect()
    };
    col()
        .grow(1.0)
        .flex_basis(0.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .gap(space::MD)
        .padding(space::LG)
        .radius(radius::LG)
        .fill(theme.surface.muted.into())
        .role("region")
        .label(copy::column(column.stage, column.cards.len()))
        .transition(Transition::offset(0.0, space::LG).combined(Transition::opacity()))
        .enter_delay(theme.motion.stagger * f32::from(u8::try_from(index).unwrap_or(u8::MAX)))
        .child(head)
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(space::MD)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .children(cards)
                .key(format!("dashboard-cards-{stage}")),
        )
        .key(format!("dashboard-column-{stage}"))
}
