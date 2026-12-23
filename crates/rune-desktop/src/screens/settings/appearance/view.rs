//! The Appearance page: the look, then the rows drawn from the table, and
//! Save.

use rune::{El, col, el, row};
use rune_kit::{Button, ButtonVariant, RadioGroup, RadioItem, TextInput};

use super::table::{FIELDS, Field, Group, Kind, Value};
use super::{ACCENT_ROW, CUSTOM_ACCENT_ROW, DENSITY_ROW, Msg, Ready, State, THEME_ROW, field};
use crate::screens::settings::row::{SettingRow, group};
use crate::screens::settings::{Loaded, Msg as Settings, send};
use crate::state::AppState;
use crate::strings::appearance as copy;
use crate::strings::settings as page;
use crate::theme::{Accent, Density, ModePreference, Rgba, radius, size, space, typography};
use crate::ui::{self, EmptyState, PageHeader, Segments, StatusTone, Ui, icons, label};

fn say(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    send(Settings::Appearance(msg))
}

pub fn view(app: &AppState, ui: &Ui) -> El {
    let state = &app.screens.settings.appearance;
    let page = col()
        .w_full()
        .gap(space::XL)
        .child(header(state, ui).key("appearance-header"));
    match &state.loaded {
        Loaded::Loading => page.child(
            label(page::LOADING, typography::SMALL, ui.theme.text.label)
                .role("status")
                .key("appearance-loading"),
        ),
        Loaded::Failed(reason) => {
            let retry = Button::new(page::RETRY)
                .variant(ButtonVariant::Neutral)
                .on_press(say(Msg::Reload))
                .build(&ui.kit)
                .key("appearance-retry");
            page.child(
                col()
                    .w_full()
                    .h(size::SWATCH + size::SWATCH)
                    .child(
                        EmptyState::new(&icons::ALERT, copy::LOAD_FAILED, reason)
                            .action(retry)
                            .build(ui),
                    )
                    .key("appearance-failed"),
            )
        }
        Loaded::Ready(ready) => {
            let look = vec![theme(app, ui, ready), accent(app, ui, ready), density(app, ui, ready)];
            let page = page
                .child(label(copy::PREVIEW_HINT, typography::SMALL, ui.theme.text.label).wrap())
                .child(group(ui, copy::LOOK, look).key("appearance-group-look"));
            Group::ALL.into_iter().fold(page, |page, heading| {
                let rows = FIELDS
                    .iter()
                    .filter(|field| field.group == heading)
                    .map(|field| setting(app, ui, ready, field))
                    .collect();
                let rows = group(ui, heading.title(), rows);
                page.child(match heading {
                    Group::Colors => col()
                        .w_full()
                        .gap(space::SM)
                        .child(rows)
                        .child(
                            label(copy::COLORS_HINT, typography::SMALL, ui.theme.text.label).wrap(),
                        ),
                    Group::Fonts | Group::Terminal => rows,
                })
            })
        }
    }
}

/// The title, how many changes wait, and Discard and Save.
fn header(state: &State, ui: &Ui) -> El {
    let changed = state.changed();
    let status = if changed == 0 {
        label(copy::NOTHING_TO_SAVE, typography::SMALL, ui.theme.text.faint)
    } else {
        label(&copy::unsaved(changed), typography::SMALL, ui.theme.status.warning)
    }
    .role("status")
    .live_region(rune::LiveRegion::Polite)
    .key("appearance-changes");
    let discard = Button::new(copy::DISCARD)
        .variant(ButtonVariant::Neutral)
        .disabled(changed == 0 || state.saving)
        .on_press(say(Msg::Discard))
        .build(&ui.kit)
        .key("appearance-discard");
    let save = Button::new(if state.saving { copy::SAVING } else { copy::SAVE })
        .variant(if state.saving {
            ButtonVariant::Loading
        } else {
            ButtonVariant::Contrast
        })
        .disabled(changed == 0 || state.saving)
        .on_press(say(Msg::Save))
        .build(&ui.kit)
        .key("appearance-save");
    PageHeader::new(page::APPEARANCE)
        .detail(copy::DETAIL)
        .action(status)
        .action(discard)
        .action(save)
        .build(ui)
}

/// A row for one of the choices at the top of the page.
fn choice(app: &AppState, id: &'static str, title: &str, detail: &str, changed: bool) -> SettingRow {
    let row = SettingRow::new(id, title)
        .detail(detail)
        .found(app.screens.settings.found == Some(id));
    if changed {
        row.note(StatusTone::Warning, copy::NOT_SAVED)
    } else {
        row
    }
}

fn theme(app: &AppState, ui: &Ui, ready: &Ready) -> El {
    let mode = app.screens.settings.appearance.draft.mode;
    let modes = ModePreference::ALL
        .into_iter()
        .fold(Segments::new("appearance-theme", copy::THEME), |modes, mode| {
            modes.option(copy::mode(mode))
        })
        .fit()
        .selected(ModePreference::ALL.iter().position(|each| *each == mode).unwrap_or(0))
        .build(ui, |app, index| {
            if let Some(mode) = ModePreference::ALL.get(index) {
                say(Msg::Mode(*mode))(app);
            }
        });
    choice(app, THEME_ROW, copy::THEME, copy::THEME_DETAIL, mode != ready.saved.mode).build(ui, modes)
}

fn density(app: &AppState, ui: &Ui, ready: &Ready) -> El {
    let density = app.screens.settings.appearance.draft.density;
    let densities = Density::ALL
        .into_iter()
        .fold(Segments::new("appearance-density", copy::DENSITY), |densities, density| {
            densities.option(copy::density(density))
        })
        .fit()
        .selected(Density::ALL.iter().position(|each| *each == density).unwrap_or(0))
        .build(ui, |app, index| {
            if let Some(density) = Density::ALL.get(index) {
                say(Msg::Density(*density))(app);
            }
        });
    choice(
        app,
        DENSITY_ROW,
        copy::DENSITY,
        copy::DENSITY_DETAIL,
        density != ready.saved.density,
    )
    .build(ui, densities)
}

/// A swatch for a radio: the chip, in a box tall enough to press.
fn swatch(ui: &Ui, color: Rgba) -> El {
    row()
        .h(size::ICON_BUTTON)
        .items_center()
        .child(chip(ui, color))
}

/// A square of one color.
fn chip(ui: &Ui, color: Rgba) -> El {
    el().w(size::COLOR_CHIP)
        .h(size::COLOR_CHIP)
        .radius(radius::SM)
        .fill(color.into())
        .border(size::BORDER, ui.theme.border.strong.into())
        .a11y_hidden()
}

/// The accent: one radio per preset, and one for a color of the person's
/// own. Each radio is named; the one chosen is also named beside the group,
/// so the choice does not rest on the swatches' colors.
fn accent(app: &AppState, ui: &Ui, ready: &Ready) -> El {
    let theme = &ui.theme;
    let draft = &app.screens.settings.appearance.draft;
    let custom = draft.has_custom_accent();
    let presets = Accent::ALL.into_iter().fold(
        RadioGroup::new()
            .key("accent-choices")
            .label(copy::ACCENT)
            .hide_label()
            .horizontal()
            .gap(space::LG),
        |group, preset| {
            group.item(
                RadioItem::new(copy::accent(preset), !custom && draft.preset == preset)
                    .key(format!("accent-{}", preset.name()))
                    .content(swatch(ui, preset.fill(theme.mode)))
                    .on_select(say(Msg::Accent(preset))),
            )
        },
    );
    let choices = presets
        .item(
            RadioItem::new(copy::CUSTOM, custom)
                .key("accent-custom")
                .content(swatch(ui, if custom { theme.accent.fill } else { theme.surface.muted }))
                .on_select(say(Msg::CustomAccent(theme.accent.fill.to_hex()))),
        )
        .build(&ui.kit);
    let chosen = if custom {
        copy::CUSTOM
    } else {
        copy::accent(draft.preset)
    };
    let control = row()
        .items_center()
        .gap(space::LG)
        .child(label(chosen, typography::SMALL, theme.text.label).key("accent-chosen"))
        .child(choices);
    choice(
        app,
        ACCENT_ROW,
        copy::ACCENT,
        copy::ACCENT_DETAIL,
        draft.accent_changed(&ready.saved),
    )
    .build(ui, control)
}

/// One row from the table: its field, what is wrong with it, and a button
/// that empties it.
fn setting(app: &AppState, ui: &Ui, ready: &Ready, field: &'static Field) -> El {
    let settings = &app.screens.settings;
    let draft = &settings.appearance.draft;
    let text = draft.text(field.id);
    let built = SettingRow::new(field.id, field.title).found(settings.found == Some(field.id));
    let built = if field.detail.is_empty() {
        built
    } else {
        built.detail(field.detail)
    };
    let problem = (field.value(text) == Value::Invalid).then(|| field.problem());
    let built = built.problem(problem.as_deref());
    let changed = if field.id == CUSTOM_ACCENT_ROW {
        draft.accent_changed(&ready.saved) && !text.is_empty()
    } else {
        draft.field_changed(&ready.saved, field)
    };
    let built = if changed {
        built.note(StatusTone::Warning, copy::NOT_SAVED)
    } else {
        built
    };
    let Some(edit) = draft.fields.get(field.id) else {
        return built.build(ui, row());
    };
    // An empty field shows what is in force: the built-in value.
    let (in_force, width) = match field.kind {
        Kind::Color(key) => (key.current(&ui.theme).to_hex(), size::SETTINGS_CONTROL_SHORT),
        Kind::Font { default } => (default.to_owned(), size::SETTINGS_CONTROL),
        Kind::Number { default, .. } => (default.to_string(), size::SETTINGS_CONTROL_SHORT),
    };
    let id = field.id;
    let input = TextInput::new(edit)
        .label(field.title)
        .placeholder(&in_force)
        .width(Some(width))
        .on_edit(move |app: &mut AppState| self::field(app, id));
    // The reset button sits inside the field, so fields stay in line.
    let input = if text.is_empty() {
        input
    } else {
        input.trailing(
            ui::icon_button(&icons::X, &copy::reset(field.title))
                .on_press(say(Msg::Reset(id)))
                .build(&ui.kit)
                .key(format!("setting-{id}-clear")),
        )
    };
    let input = input.build(&ui.kit).key(format!("field-{id}"));
    let control = match field.kind {
        Kind::Color(key) => row()
            .items_center()
            .gap(space::MD)
            .child(chip(ui, key.current(&ui.theme)))
            .child(input),
        Kind::Font { .. } | Kind::Number { .. } => input,
    };
    built.build(ui, control)
}
