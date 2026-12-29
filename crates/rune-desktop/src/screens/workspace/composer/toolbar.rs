//! The row under the input: how the chat runs on the left, where it stands
//! and the main button on the right.

use rune::{El, Icon, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant};

use super::model::{self, Target};
use super::send::Delivery;
use super::update::{Msg, update};
use super::{context, handoff, keys};
use crate::domain::chat::{Approval, Effort};
use crate::domain::models;
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::theme::{size, space};
use crate::ui::{self, SelectLook, StatusTone, Ui, icons};

/// A mode of the chat, as its button shows it.
struct Mode {
    control: &'static str,
    glyph: &'static Icon,
    label: &'static str,
    help: &'static str,
}

static FAST: Mode = Mode {
    control: keys::FAST,
    glyph: &icons::BOLT,
    label: copy::FAST,
    help: copy::FAST_HELP,
};
static PLAN: Mode = Mode {
    control: keys::PLAN,
    glyph: &icons::FILE_TEXT,
    label: copy::PLAN,
    help: copy::PLAN_HELP,
};
static ASK: Mode = Mode {
    control: keys::ASK,
    glyph: &icons::CIRCLE_HELP,
    label: copy::ASK,
    help: copy::ASK_HELP,
};

pub fn view(app: &AppState, ui: &mut Ui, target: &Target) -> El {
    let thread_id = target.thread_id;
    let chat = app.screens.workspace.chat.chat(thread_id);
    // The controls wrap onto a second line in a narrow pane, so the main
    // button is never pushed out of it.
    let bar = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .flex_wrap()
        .items_center()
        .gap(space::SM)
        .child(model_select(app, ui, target))
        .child(effort_select(app, ui, target))
        .child(toggle(ui, target, &FAST, target.fast, |thread_id| Msg::ToggleFast { thread_id }))
        .child(toggle(ui, target, &PLAN, chat.is_some_and(|chat| chat.plan.planning), |thread_id| {
            Msg::TogglePlan { thread_id }
        }));
    let bar = if model::can_ask_first(target.agent) {
        let asking = chat.is_some_and(|chat| chat.approval == Approval::Ask);
        bar.child(toggle(ui, target, &ASK, asking, |thread_id| Msg::ToggleAsk { thread_id }))
    } else {
        bar
    };
    let bar = if chat.is_some_and(|chat| !chat.interactions.is_empty()) {
        bar.child(
            ui::status_pill(ui, StatusTone::Warning, copy::WAITING)
                .key(keys::control(thread_id, keys::WAITING)),
        )
    } else {
        bar
    };
    // Outside the controls that wrap, and at the bottom: the ring and the main
    // button share the last line, whatever the controls need.
    let bar = row()
        .w_full()
        .items_end()
        .gap(space::SM)
        .child(bar)
        // The ring's own wrapper fills what it is given; this one fits it.
        .children(context::view(app, ui, target).map(|ring| row().child(ring)));
    // One button, in one place: Stop or Send, never both.
    let primary = if model::shows_stop(app, thread_id) {
        stop(ui, thread_id)
    } else {
        send(app, ui, thread_id)
    };
    bar.child(primary)
}

/// One height and padding for every control in the row. The padding is as
/// tight as the ring's, so that all of them fit one line at the window's usual
/// size; the height is the least a pointer target needs, though the kit's
/// small controls are lower.
fn fitted(ui: &Ui, control: El) -> El {
    control.h(ui.kit.text_size(size::ICON_BUTTON)).px(space::XS)
}

/// A mode that is on or off. Its name says what it is; being pressed says
/// that it is on.
///
/// Clicked, it keeps the keyboard, and Return is what sends a message
/// everywhere else in the composer: it must not turn a mode back. Space does.
fn toggle(ui: &Ui, target: &Target, mode: &Mode, on: bool, msg: fn(i64) -> Msg) -> El {
    let thread_id = target.thread_id;
    let glyph = mode.glyph;
    let toggle = Button::new(mode.label)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Small)
        .leading_with(move |color| icon(glyph, size::ICON_SM).color(color))
        .pressed(on)
        .help(mode.help)
        .on_press(move |app: &mut AppState| update(app, msg(thread_id)))
        .build(&ui.kit)
        .no_press_on_return()
        .key(keys::control(thread_id, mode.control));
    handoff::to_message_field(thread_id, fitted(ui, toggle))
}

fn model_select(app: &AppState, ui: &mut Ui, target: &Target) -> El {
    let thread_id = target.thread_id;
    let options = model::model_options(app, target);
    let current = options
        .iter()
        .position(|option| option.agent == target.agent && option.model == target.model);
    // A model this build has no name for is still the chat's model.
    let unlisted = target.model.as_deref().map_or_else(
        || target.agent.display_name().to_owned(),
        |model| {
            let name = models::label(target.agent.as_str(), model);
            copy::agent_model(target.agent.display_name(), &name)
        },
    );
    let target = target.clone();
    // Each agent's models sit under its name, as in every other agent and
    // model list; the button names both.
    let select = options.iter().enumerate().fold(
        ui::Select::new(&keys::control(thread_id, keys::MODEL), copy::AGENT_AND_MODEL),
        |select, (index, option)| {
            let default = models::default_model(option.agent.as_str()).map(|model| model.id.as_str());
            let label = match (&option.model_name, &option.model) {
                (Some(name), Some(id)) if default == Some(id.as_str()) => copy::default_model(name),
                (Some(name), _) => name.clone(),
                (None, _) => copy::ONLY_MODEL.to_owned(),
            };
            select.grouped_choice(&index.to_string(), &label, &option.agent_name)
        },
    );
    let select = select
        .current(current.map(|index| index.to_string()).as_deref())
        .current_label(&unlisted)
        .placeholder(&unlisted)
        .look(SelectLook::Small)
        .build(app, ui, move |app, id| {
            let options = model::model_options(app, &target);
            let Some(option) = id.parse::<usize>().ok().and_then(|index| options.get(index)) else {
                return;
            };
            let (agent, model) = (option.agent, option.model.clone());
            update(app, Msg::SetModel { thread_id, agent, model });
        });
    fitted(ui, select)
}

fn effort_select(app: &AppState, ui: &mut Ui, target: &Target) -> El {
    let thread_id = target.thread_id;
    let select = ui::Select::new(&keys::control(thread_id, keys::EFFORT), copy::EFFORT)
        .choices(Effort::ALL.map(|effort| (effort.wire(), copy::effort(effort))))
        .current(Some(target.effort.wire()))
        .look(SelectLook::Small)
        .build(app, ui, move |app, id| {
            if let Some(effort) = Effort::from_wire(id) {
                update(app, Msg::SetEffort { thread_id, effort });
            }
        });
    fitted(ui, select)
}

/// Stop the turn. Stands where Send does, while a turn runs and nothing is
/// typed.
fn stop(ui: &Ui, thread_id: i64) -> El {
    let stop = IconButton::new(&icons::SQUARE)
        .variant(IconButtonVariant::Neutral)
        .label(copy::STOP)
        .help(copy::STOP)
        .on_press(move |app: &mut AppState| update(app, Msg::Stop { thread_id }))
        .build(&ui.kit)
        .key(keys::control(thread_id, keys::STOP));
    handoff::to_message_field(thread_id, stop)
}

/// Send what is typed, the way Return does. While a turn runs it queues,
/// so typing is what turns Stop back into Send.
fn send(app: &AppState, ui: &Ui, thread_id: i64) -> El {
    let ready = model::can_send(app, thread_id);
    let editing = app.screens.workspace.composer.editing(thread_id).is_some();
    let label = if editing { copy::SAVE_EDIT } else { copy::SEND };
    let send = IconButton::new(&icons::ARROW_UP)
        .variant(IconButtonVariant::Contrast)
        .label(label)
        .help(label)
        .disabled(!ready)
        .on_press(move |app: &mut AppState| {
            let delivery = Delivery::Queue;
            update(app, Msg::Send { thread_id, delivery });
        })
        .build(&ui.kit);
    handoff::while_on(send, keys::control(thread_id, keys::SEND), ready, keys::input(thread_id))
}
