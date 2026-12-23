//! The pull request strip: where the pull request stands, in one line, and
//! the one thing to do next.

use rune::{El, LiveRegion, Tx, icon, row};
use rune_kit::{Button, ButtonVariant, Spinner};

use super::state::Asking;
use super::update::{Msg, open_in_browser, update};
use super::model;
use crate::domain::GitStateKind;
use crate::domain::pull_request::{Action, Standing, Strip};
use crate::state::AppState;
use crate::strings::pull_request as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons};

/// The strip for `workspace`. Nothing for a workspace the daemon no longer
/// lists.
#[must_use]
pub fn view(app: &AppState, ui: &Ui, workspace: &str) -> Option<El> {
    let strip = model::strip(app, workspace)?;
    let asking = model::entry(app, workspace).and_then(|entry| entry.asking);
    let theme = &ui.theme;
    let standing = copy::standing(&strip);

    let words = row()
        .items_center()
        .gap(space::MD)
        .grow(1.0)
        .shrink()
        .child(glyph(ui, &strip))
        .children(number(app, ui, workspace, &strip))
        .child(ui::label(&copy::title(&strip), typography::BODY, theme.text.heading).truncate())
        .children(tally(ui, &strip))
        // One sentence for a screen reader, said again when it changes.
        .role("status")
        .label(standing)
        .live_region(LiveRegion::Polite)
        .key("pull-request-standing");

    Some(
        row()
            .w_full()
            .items_center()
            .gap(space::LG)
            .px(space::LG)
            .py(space::SM)
            .fill(theme.surface.panel.into())
            .border(size::BORDER, theme.border.hairline.into())
            .child(words)
            .child(button(ui, workspace, &strip, asking))
            .role("group")
            .label(copy::STRIP)
            .key("pull-request-strip"),
    )
}

/// The state glyph. It always carries the state in words: colour and shape
/// alone say nothing to a screen reader.
fn glyph(ui: &Ui, strip: &Strip) -> El {
    let theme = &ui.theme;
    let drawn = match strip.standing {
        Standing::Conflict => icon(&icons::ALERT, size::ICON).color(theme.git.failing.into()),
        // The one state that is work in flight. It turns only when motion
        // is allowed; otherwise the still glyph says the same.
        Standing::Git(GitStateKind::ChecksRunning) if theme.motion.loops => Spinner::new()
            .size(size::ICON)
            .color(theme.git.running.into())
            .build(&ui.kit),
        Standing::Git(kind) => ui::git_glyph(theme, kind),
    };
    drawn.label(copy::title(strip)).key("pull-request-glyph")
}

/// `#42`, a link to the pull request when the daemon knows its address.
fn number(app: &AppState, ui: &Ui, workspace: &str, strip: &Strip) -> Option<El> {
    let text = copy::number(strip.pull_request?);
    if model::pull_request_url(app, workspace).is_none() {
        return Some(ui::label(&text, typography::BODY, ui.theme.text.label));
    }
    let name = workspace.to_owned();
    Some(
        Button::new(text)
            .variant(ButtonVariant::Ghost)
            .help(copy::OPEN_IN_BROWSER)
            .on_press(move |app: &mut AppState, tx: &mut Tx| open_in_browser(app, tx, &name))
            .build(&ui.kit)
            .key("pull-request-link"),
    )
}

fn tally(ui: &Ui, strip: &Strip) -> Option<El> {
    let tally = strip.counts.map(copy::tally).filter(|tally| !tally.is_empty())?;
    Some(
        ui::label(&tally, typography::SMALL, ui.theme.text.label)
            .truncate()
            .key("pull-request-tally"),
    )
}

/// The action button. It is always there, so the strip does not jump: with
/// nothing to do it is disabled and says why, and while a request is on its
/// way it says so.
fn button(ui: &Ui, workspace: &str, strip: &Strip, asking: Option<Asking>) -> El {
    let built = match (asking, strip.action()) {
        (Some(Asking::Strip(_)), _) => Button::new(copy::ASKING)
            .variant(ButtonVariant::Loading)
            .aria_disabled(true)
            .help(copy::ALREADY_ASKING),
        (Some(Asking::Review), Some(action)) => Button::new(copy::action(action))
            .variant(look(action))
            .aria_disabled(true)
            .help(copy::ALREADY_ASKING),
        (_, None) => Button::new(copy::action(Action::CreatePullRequest))
            .variant(ButtonVariant::Neutral)
            .aria_disabled(true)
            .help(copy::NOTHING_TO_DO),
        (None, Some(action)) => {
            let name = workspace.to_owned();
            Button::new(copy::action(action))
                .variant(look(action))
                .help(copy::action_help(action))
                .on_press(move |app: &mut AppState| update(app, Msg::Act(name.clone())))
        }
    };
    built.build(&ui.kit).key("pull-request-action")
}

/// The next step forward is the loud button; looking something over is not.
const fn look(action: Action) -> ButtonVariant {
    match action {
        Action::Review => ButtonVariant::Neutral,
        Action::CreatePullRequest
        | Action::Push
        | Action::ResolveConflicts
        | Action::FixChecks
        | Action::UpdateBranch
        | Action::Merge => ButtonVariant::Contrast,
    }
}
