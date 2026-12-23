//! Buttons, toggles, segmented controls, selects, status pills and panes.

use rune::{Cx, El, col, row};
use rune_kit::{Button, ButtonVariant};

use super::view::{examples, section};
use super::{Msg, did, send, update, Toggle};
use crate::state::AppState;
use crate::strings::gallery as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Segments, Select, SelectLook, Split, StatusTone, Ui, icons, label};

pub fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
    let choices = choices(app, ui);
    col()
        .w_full()
        .gap(space::XL)
        .child(section(ui, copy::BUTTONS, buttons(app, ui)))
        .child(section(ui, copy::CHOICES, choices))
        .child(section(ui, copy::STATUS, status(ui)))
        .child(section(ui, copy::PANES, panes(app, cx, ui)))
}

fn buttons(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.gallery;
    examples(vec![
        Button::new(copy::SAVE)
            .variant(ButtonVariant::Contrast)
            .on_press(did(copy::SAVE))
            .build(&ui.kit)
            .key("button-save"),
        Button::new(copy::REFRESH)
            .variant(ButtonVariant::Neutral)
            .on_press(did(copy::REFRESH))
            .build(&ui.kit)
            .key("button-refresh"),
        Button::new(copy::DELETE)
            .variant(ButtonVariant::Danger)
            .on_press(did(copy::DELETE))
            .build(&ui.kit)
            .key("button-delete"),
        Button::new(copy::SAVE)
            .variant(ButtonVariant::Neutral)
            .disabled(true)
            .build(&ui.kit)
            .key("button-disabled"),
        ui::icon_button(&icons::PLUS, copy::ADD)
            .on_press(did(copy::ADD))
            .build(&ui.kit)
            .key("icon-add"),
        ui::icon_button(&icons::ELLIPSIS, copy::MORE)
            .on_press(did(copy::MORE))
            .build(&ui.kit)
            .key("icon-more"),
        ui::danger_icon_button(&icons::X, copy::DELETE)
            .on_press(did(copy::DELETE))
            .build(&ui.kit)
            .key("icon-delete"),
        ui::toggle_button(ui, copy::WRAP_LINES, state.is_on(Toggle::WrapLines), send(Msg::Flip(Toggle::WrapLines)))
            .key("toggle-wrap"),
        ui::switch(
            ui,
            "switch-live",
            copy::LIVE_UPDATES,
            state.is_on(Toggle::LiveUpdates),
            send(Msg::Flip(Toggle::LiveUpdates)),
        ),
    ])
}

fn choices(app: &AppState, ui: &mut Ui) -> El {
    let state = &app.screens.gallery;
    let layout = Segments::new("layout", copy::LAYOUT)
        .option(copy::LIST)
        .option(copy::BOARD)
        .option(copy::TIMELINE)
        .selected(state.layout)
        .build(ui, |app, index| update(app, Msg::Layout(index)));
    let diff = Segments::new("diff", copy::DIFF_VIEW)
        .icon_option(copy::UNIFIED, &icons::FILE_TEXT)
        .icon_option(copy::SPLIT, &icons::GIT_COMPARE)
        .icon_only()
        .selected(state.diff)
        .build(ui, |app, index| update(app, Msg::Diff(index)));
    let model = Select::new("model", copy::MODEL)
        .choices(copy::MODELS)
        .current(state.model.as_deref())
        .placeholder(copy::MODEL_PLACEHOLDER)
        .build(app, ui, |app, id| update(app, Msg::Model(id.to_owned())));
    let densities = [copy::COMPACT, copy::COMFORTABLE, copy::SPACIOUS];
    let density = Select::new("density", copy::DENSITY)
        .choices(densities.iter().map(|name| (*name, *name)))
        .current(densities.get(state.density).copied())
        .look(SelectLook::Compact)
        .build(app, ui, move |app, id| {
            if let Some(index) = densities.iter().position(|name| *name == id) {
                update(app, Msg::Density(index));
            }
        });
    examples(vec![layout, diff, model, density])
}

fn status(ui: &Ui) -> El {
    examples(vec![
        ui::status_pill(ui, StatusTone::Neutral, copy::IDLE),
        ui::status_pill(ui, StatusTone::Active, copy::RUNNING),
        ui::status_pill(ui, StatusTone::Success, copy::READY),
        ui::status_pill(ui, StatusTone::Warning, copy::NEEDS_REVIEW),
        ui::status_pill(ui, StatusTone::Danger, copy::CHECKS_FAILED),
        ui::status_pill_with(ui, StatusTone::Active, &icons::GIT_PULL_REQUEST, copy::NEEDS_REVIEW),
        row()
            .items_center()
            .gap(space::SM)
            .child(label(copy::UPDATED, typography::SMALL, ui.theme.text.label))
            .child(ui::timestamp(ui, "2025-01-15T09:30:00Z").key("updated-at")),
    ])
}

fn panes(app: &AppState, cx: &mut Cx<AppState>, ui: &Ui) -> El {
    let theme = &ui.theme;
    let pane = |title: &str| {
        col()
            .w_full()
            .h_full()
            .padding(space::LG)
            .child(label(title, typography::SMALL_STRONG, theme.text.label))
    };
    let extent = cx.layout("panes").map(|[_, _, width, _]| width);
    let split = Split::columns("panes", copy::RESIZE, app.screens.gallery.split)
        .extent(extent)
        .min_sizes(size::PEEK_WIDTH / 2.0, size::PEEK_WIDTH / 2.0)
        .build(ui, pane(copy::FILES), pane(copy::PREVIEW), |app, ratio| {
            update(app, Msg::Split(ratio));
        });
    col()
        .w_full()
        .h(size::SWATCH)
        .radius(radius::MD)
        .border(size::BORDER, theme.border.hairline.into())
        .child(split)
}
