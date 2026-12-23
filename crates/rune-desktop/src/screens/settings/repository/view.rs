//! The Repository behavior page: the scope picker, the rows drawn from the
//! table, and Save.

use rune::{Cx, El, col, row};
use rune_kit::{Button, ButtonVariant, TextInput};

use super::draft::{Draft, Origin, Sources};
use super::table::{Group, Kind, ROWS, Row};
use super::{Layer, Msg, PACK_ROW, SCOPE_KEY, Scope, State, Target, field, update};

use crate::screens::settings::row::{self, SettingRow, group};
use crate::screens::settings::{Loaded, Msg as Settings, send};
use crate::settings::{SettingValue, Stored};
use crate::state::AppState;
use crate::strings::settings as page;
use crate::strings::settings::repository as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, EmptyState, PageHeader, Segments, Select, StatusTone, Ui, icons, label};

const GLOBAL_ID: &str = "global";
const REPOSITORY_PREFIX: &str = "repository:";

fn say(msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    send(Settings::Repository(msg))
}

pub fn view(app: &AppState, _: &mut Cx<AppState>, ui: &mut Ui) -> El {
    let state = &app.screens.settings.repository;
    let page = col()
        .w_full()
        .gap(space::XL)
        .child(header(state, ui).key("repository-header"))
        .child(scope(app, ui).key("repository-target"));
    match &state.sources {
        Loaded::Loading => page.child(
            label(page::LOADING, typography::SMALL, ui.theme.text.label)
                .role("status")
                .key("repository-loading"),
        ),
        Loaded::Failed(reason) => {
            let retry = Button::new(page::RETRY)
                .variant(ButtonVariant::Neutral)
                .on_press(say(Msg::Reload))
                .build(&ui.kit)
                .key("repository-retry");
            page.child(
                col().w_full().h(size::SWATCH + size::SWATCH).child(
                    EmptyState::new(&icons::ALERT, copy::LOAD_FAILED, reason)
                        .action(retry)
                        .build(ui),
                )
                .key("repository-failed"),
            )
        }
        Loaded::Ready(sources) => {
            let page = match packs(app, ui) {
                Some(packs) => page.child(packs.key("repository-packs")),
                None => page,
            };
            Group::ALL
                .into_iter()
                .enumerate()
                .fold(page, |page, (index, heading)| {
                    let rows = ROWS
                        .iter()
                        .filter(|row| row.group == heading)
                        .map(|row| setting(app, ui, sources, row))
                        .collect();
                    page.child(
                        group(ui, heading.title(), rows).key(format!("repository-group-{index}")),
                    )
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
    .key("repository-changes");
    let discard = Button::new(copy::DISCARD)
        .variant(ButtonVariant::Neutral)
        .disabled(changed == 0 || state.saving)
        .on_press(say(Msg::Discard))
        .build(&ui.kit)
        .key("repository-discard");
    let save = Button::new(if state.saving { copy::SAVING } else { copy::SAVE })
        .variant(if state.saving {
            ButtonVariant::Loading
        } else {
            ButtonVariant::Contrast
        })
        .disabled(changed == 0 || state.saving)
        .on_press(say(Msg::Save))
        .build(&ui.kit)
        .key("repository-save");
    PageHeader::new(page::REPOSITORY)
        .detail(page::REPOSITORY_DETAIL)
        .action(status)
        .action(discard)
        .action(save)
        .build(ui)
}

/// Whose settings, and for a repository which of its two layers.
fn scope(app: &AppState, ui: &mut Ui) -> El {
    let target = &app.screens.settings.repository.target;
    let ids: Vec<(String, String)> = app
        .inventory
        .repositories()
        .iter()
        .map(|repository| {
            (
                format!("{REPOSITORY_PREFIX}{}", repository.name),
                repository.name.clone(),
            )
        })
        .collect();
    let current = match &target.scope {
        Scope::Global => GLOBAL_ID.to_owned(),
        Scope::Repository(name) => format!("{REPOSITORY_PREFIX}{name}"),
    };
    let layer = target.layer;
    let picker = Select::new(SCOPE_KEY, copy::SCOPE)
        .choice(GLOBAL_ID, copy::GLOBAL)
        .choices(ids.iter().map(|(id, name)| (id.as_str(), name.as_str())))
        .current(Some(&current))
        .build(app, ui, move |app, id| {
            let scope = match id.strip_prefix(REPOSITORY_PREFIX) {
                Some(name) => Scope::Repository(name.to_owned()),
                None => Scope::Global,
            };
            update(app, Msg::Choose(Target { scope, layer }));
        });
    let controls = row()
        .items_center()
        .gap(space::LG)
        .child(label(copy::SCOPE, typography::BODY_STRONG, ui.theme.text.heading))
        .child(picker);
    let (controls, hint) = match &target.scope {
        Scope::Global => (controls, copy::GLOBAL_HINT),
        Scope::Repository(_) => {
            let scope = target.scope.clone();
            let layers = Segments::new("repository-layer", copy::LAYER)
                .option(copy::LAYER_SHARED)
                .option(copy::LAYER_LOCAL)
                .selected(usize::from(layer == Layer::Local))
                .build(ui, move |app, index| {
                    if let Some(layer) = Layer::ALL.get(index) {
                        let scope = scope.clone();
                        update(app, Msg::Choose(Target { scope, layer: *layer }));
                    }
                });
            let hint = match layer {
                Layer::Shared => copy::SHARED_HINT,
                Layer::Local => copy::LOCAL_HINT,
            };
            (controls.child(layers), hint)
        }
    };
    col()
        .w_full()
        .gap(space::SM)
        .child(controls)
        .child(label(hint, typography::SMALL, ui.theme.text.label).wrap())
}

/// The prompt pack row, for a repository that has packs.
fn packs(app: &AppState, ui: &Ui) -> Option<El> {
    let settings = &app.screens.settings;
    let packs = &settings.repository.packs;
    if packs.names.is_empty() {
        return None;
    }
    let names = packs.names.clone();
    let active = packs
        .active
        .as_ref()
        .and_then(|active| names.iter().position(|name| name == active));
    let chips = names
        .iter()
        .fold(Segments::new("prompt-packs", copy::ACTIVE_PACK), |chips, name| {
            chips.option(name)
        });
    // With no active pack, no chip is marked.
    let chips = chips.selected(active.unwrap_or(names.len()));
    let chips = chips.build(ui, move |app, index| {
        if let Some(name) = names.get(index)
            && Some(index) != active
        {
            update(app, Msg::PickPack(name.clone()));
        }
    });
    let row = SettingRow::new(PACK_ROW, copy::ACTIVE_PACK)
        .detail(copy::ACTIVE_PACK_DETAIL)
        .found(settings.found == Some(PACK_ROW))
        .build(ui, chips);
    Some(group(ui, copy::PACKS, vec![row]))
}

fn shown(value: &SettingValue) -> String {
    match value {
        SettingValue::Text(text) => text.clone(),
        SettingValue::Integer(number) => number.to_string(),
        SettingValue::Flag(_) => String::new(),
    }
}

fn setting(app: &AppState, ui: &mut Ui, sources: &Sources, row: &'static Row) -> El {
    let settings = &app.screens.settings;
    let edits = &settings.repository.edits;
    let draft = edits.draft(&sources.here, row);
    let inherited = sources.inherited(row);
    let set_here = matches!(draft, Draft::Value(Stored::Value(_)) | Draft::NotANumber);
    let built = SettingRow::new(row.id, row.title)
        .detail(row.detail)
        .found(settings.found == Some(row.id));
    let built = if draft == Draft::Value(Stored::Other) {
        built.problem(Some(copy::UNREADABLE))
    } else if draft == Draft::NotANumber {
        built.problem(Some(copy::NOT_A_NUMBER))
    } else {
        built
    };
    let built = if edits.is_changed(&sources.here, row) {
        built.note(StatusTone::Warning, copy::NOT_SAVED)
    } else if set_here {
        built.note(StatusTone::Active, copy::SET_HERE)
    } else {
        match inherited.as_ref().and_then(|(_, origin)| *origin) {
            Some(Origin::Shared) => built.note(StatusTone::Neutral, copy::FROM_SHARED),
            Some(Origin::Global) => built.note(StatusTone::Neutral, copy::FROM_GLOBAL),
            Some(Origin::Here) | None => built,
        }
    };
    let built = if set_here {
        built.trailing(
            ui::icon_button(&icons::X, &copy::reset(row.title))
                .on_press(say(Msg::Clear(row.id)))
                .build(&ui.kit)
                .key(format!("setting-{}-clear", row.id)),
        )
    } else {
        built
    };
    let in_force = match &draft {
        Draft::Value(Stored::Value(value)) => Some(value.clone()),
        Draft::Value(Stored::Unset | Stored::Other) | Draft::NotANumber => {
            inherited.map(|(value, _)| value)
        }
    };
    let control = match row.kind {
        Kind::Text | Kind::Integer => {
            let Some(edit) = edits.fields.get(row.id) else {
                return built.build(ui, rune::row());
            };
            let hint = in_force.as_ref().map(shown).filter(|text| !text.is_empty());
            let id = row.id;
            TextInput::new(edit)
                .label(row.title)
                .placeholder(hint.as_deref().unwrap_or(row.example))
                .width(Some(size::SETTINGS_CONTROL))
                .disabled(draft == Draft::Value(Stored::Other))
                .on_edit(move |app: &mut AppState| field(app, id))
                .build(&ui.kit)
                .key(format!("field-{}", row.id))
        }
        Kind::Choice(choices) => {
            let current = match &in_force {
                Some(SettingValue::Text(value)) => Some(value.as_str()),
                _ => None,
            };
            let id = row.id;
            Select::new(&format!("choice-{}", row.id), row.title)
                .choices(choices.iter().map(|choice| (choice.value, choice.label)))
                .current(current)
                .placeholder(copy::BUILT_IN)
                .build(app, ui, move |app, value| {
                    let value = Stored::Value(SettingValue::Text(value.to_owned()));
                    update(app, Msg::Pick(id, value));
                })
        }
        Kind::Flag => {
            let on = in_force == Some(SettingValue::Flag(true));
            row::switch(
                ui,
                &format!("switch-{}", row.id),
                row.title,
                on,
                say(Msg::Pick(row.id, Stored::Value(SettingValue::Flag(!on)))),
            )
        }
    };
    built.build(ui, control)
}
