//! The review button: asks the agent to review the branch.

use rune::El;
use rune_kit::{Button, ButtonVariant};

use super::model;
use super::state::Asking;
use super::update::{Msg, update};
use crate::state::AppState;
use crate::strings::pull_request as copy;
use crate::ui::{Ui, icons};

/// The button for `workspace`. While any request is on its way to the agent
/// it is disabled and says why.
pub fn button(app: &AppState, ui: &Ui, workspace: &str) -> El {
    let asking = model::entry(app, workspace).and_then(|entry| entry.asking);
    let built = match asking {
        Some(Asking::Review) => Button::new(copy::ASKING)
            .variant(ButtonVariant::Loading)
            .aria_disabled(true)
            .help(copy::ALREADY_ASKING),
        Some(Asking::Strip(_) | Asking::NewBranch | Asking::Step | Asking::Ship) => Button::new(copy::REVIEW)
            .icon(&icons::EYE)
            .aria_disabled(true)
            .help(copy::ALREADY_ASKING),
        None => {
            let name = workspace.to_owned();
            Button::new(copy::REVIEW)
                .icon(&icons::EYE)
                .help(copy::REVIEW_HELP)
                .on_press(move |app: &mut AppState| update(app, Msg::Review(name.clone())))
        }
    };
    // As the strip's button: it keeps the keyboard while the agent is asked,
    // and Return never presses it, so one click is one review.
    let button = built.build(&ui.kit).disabled(false).aria_disabled(asking.is_some());
    button.focusable(true).no_press_on_return().key("review-button")
}
