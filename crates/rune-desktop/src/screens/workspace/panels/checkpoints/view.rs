use archductor_core::workspace::Checkpoint;
use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant};

use super::super::{Read, chrome, seams};
use super::{Comparison, Msg, State, title, update};
use crate::state::AppState;
use crate::strings::checkpoints as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons, label};

fn send(workspace: &str, msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    let workspace = workspace.to_owned();
    move |app| update(app, &workspace, msg.clone())
}

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let state = &app.screens.workspace.panels.of(workspace).checkpoints;
    let body = match state.list.read() {
        Read::Loading => chrome::loading(ui, "checkpoints-loading"),
        Read::Failed(reason) => {
            chrome::failed(ui, "checkpoints-failed", reason, send(workspace, Msg::Load))
        }
        Read::Ready { value, stale } => {
            let list = if value.is_empty() {
                chrome::empty(ui, "checkpoints-empty", &icons::HISTORY, copy::EMPTY, copy::EMPTY_DETAIL)
            } else {
                let rows = value
                    .iter()
                    .map(|checkpoint| checkpoint_row(ui, state, workspace, checkpoint))
                    .collect();
                chrome::list("checkpoints", copy::LIST, rows)
            };
            let notice = stale
                .map(|reason| chrome::stale(ui, "checkpoints-stale", reason, send(workspace, Msg::Load)));
            col().w_full().gap(space::LG).children(notice).child(list)
        }
    };
    chrome::panel(
        "panel-checkpoints",
        vec![
            create_form(ui, state, workspace),
            chrome::feedback(ui, "checkpoints-feedback", &state.action, copy::WORKING),
        ],
        body,
    )
}

fn create_form(ui: &Ui, state: &State, workspace: &str) -> El {
    let field = chrome::text_field(
        ui,
        &state.draft,
        copy::NEW,
        copy::PLACEHOLDER,
        chrome::lens(workspace, |panels| Some(&mut panels.checkpoints.draft)),
        send(workspace, Msg::Create),
    )
    .key("checkpoint-draft");
    let ready = !state.draft.text.trim().is_empty() && !state.action.is_busy();
    row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(col().grow(1.0).shrink().min_w(0.0).child(field))
        .child(
            chrome::action_button(ui, copy::CREATE, ready, send(workspace, Msg::Create))
                .key("checkpoint-create"),
        )
}

fn checkpoint_row(ui: &Ui, state: &State, workspace: &str, checkpoint: &Checkpoint) -> El {
    let theme = &ui.theme;
    let id = checkpoint.id;
    let name = title(checkpoint);
    let open = state
        .comparison
        .as_ref()
        .filter(|comparison| comparison.checkpoint == id);
    let busy = state.action.is_busy();
    let button = |words: &str, msg: Msg, key: &str| {
        Button::new(words)
            .variant(ButtonVariant::Neutral)
            .disabled(busy)
            .on_press(send(workspace, msg))
            .build(&ui.kit)
            .description(name)
            .key(format!("checkpoint-{id}-{key}"))
    };
    let compare = if open.is_some() {
        copy::HIDE_COMPARISON
    } else {
        copy::COMPARE
    };
    let delete = ui::danger_icon_button(&icons::X, &copy::action(copy::DELETE, name))
        .disabled(busy)
        .on_press(send(workspace, Msg::AskDelete(id)))
        .build(&ui.kit)
        .key(format!("checkpoint-{id}-delete"));
    let head = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(space::HAIR)
                .child(label(name, typography::BODY_STRONG, theme.text.heading).wrap())
                .child(ui::timestamp(ui, &checkpoint.created_at)),
        )
        .child(button(compare, Msg::Compare(id), "compare"))
        .child(button(copy::RESTORE, Msg::AskRestore(id), "restore"))
        .child(delete);
    col()
        .w_full()
        .gap(space::MD)
        .role("listitem")
        .label(name)
        .child(head)
        .children(open.map(|comparison| comparison_view(ui, workspace, comparison)))
        .key(format!("checkpoint-{id}"))
}

fn comparison_view(ui: &Ui, workspace: &str, comparison: &Comparison) -> El {
    let theme = &ui.theme;
    let id = comparison.checkpoint;
    let key = format!("checkpoint-{id}-comparison");
    let retry = send(workspace, Msg::Load);
    match comparison.diff.read() {
        Read::Loading => chrome::loading(ui, &key),
        Read::Failed(reason) => chrome::failed(ui, &key, &copy::not_compared(reason), retry),
        Read::Ready { value, stale } => {
            let note = |words: &str| label(words, typography::SMALL, theme.text.label).wrap().role("status");
            let body = if value.text.trim().is_empty() {
                note(copy::NO_DIFFERENCES)
            } else {
                seams::diff(ui, &format!("{key}-diff"), &value.text)
            };
            let notice = stale.map(|reason| chrome::stale(ui, &format!("{key}-stale"), reason, retry));
            col()
                .w_full()
                .gap(space::MD)
                .children(notice)
                .child(body)
                .children(value.truncated.then(|| note(copy::CUT_SHORT)))
                .key(key)
        }
    }
}
