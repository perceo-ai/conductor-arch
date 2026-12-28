//! The pull request strip: where the pull request stands, in one line, and
//! the one thing to do next.

use rune::{El, LiveRegion, Tx, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::state::Asking;
use super::update::{Msg, open_in_browser, update};
use super::{model, next_branch};
use crate::domain::Tone;
use crate::domain::pull_request::{Action, NextButton, Offer, Standing, Strip};
use crate::state::AppState;
use crate::strings::pull_request as copy;
use crate::theme::{Rgba, Theme, size, space, typography};
use crate::ui::{self, Ui, icons};

/// The strip for `workspace`. Nothing for a workspace the daemon no longer
/// lists.
///
/// It is Electron's `.ws-pr-bar`: no box of its own, as tall as the band
/// the layout gives it with its row centred, so nothing is left over between
/// it and the tabs below. The glyph, then the number, then where things
/// stand in small type coloured by how they stand, then the one action as a
/// small quiet button.
#[must_use]
pub fn view(app: &AppState, ui: &Ui, workspace: &str) -> Option<El> {
    let strip = model::strip(app, workspace)?;
    let asking = model::entry(app, workspace).and_then(|entry| entry.asking);
    let theme = &ui.theme;
    let offer = model::offer(app, workspace)?;
    // What stands in the way says more than the checks behind it.
    let (standing, title, tone, tally) = match &offer.notice {
        Some(notice) => {
            let words = copy::ship::notice(notice);
            (words.clone(), words, notice.tone(), None)
        }
        None => (
            copy::standing(&strip),
            copy::title(&strip),
            strip.standing.tone(),
            tally(ui, &strip),
        ),
    };

    // The words are cut short in a narrow column, who started it is not.
    let starter = offer.started_by.map(|_| {
        ui::label(copy::ship::BY_YOU, typography::CAPTION, theme.text.label)
            .key("pull-request-started-by")
    });
    let standing = match offer.started_by {
        Some(who) => format!("{standing}. {}", copy::ship::started_by(who)),
        None => standing,
    };
    let title = ui::line(&title, typography::CAPTION, ink(theme, tone));
    // Beside a tally the words keep their width and the tally is cut short
    // instead: where things stand matters more than the count behind it.
    let title = if tally.is_some() { title.shrink_by(0.0) } else { title };
    let words = row()
        .items_center()
        .gap(space::SM)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(match &offer.notice {
            Some(notice) => icon(&icons::ALERT_CIRCLE, size::ICON)
                .color(ink(theme, notice.tone()).into())
                .label(standing.clone())
                .key("pull-request-glyph"),
            None => glyph(ui, &strip),
        })
        .children(number(app, ui, workspace, &strip))
        .child(title.key("pull-request-title"))
        .children(tally)
        .children(starter)
        // One sentence for a screen reader, said again when it changes.
        .role("status")
        // The column is narrow, and why shipping ended can be a long story.
        .help(standing.clone())
        .label(standing)
        .live_region(LiveRegion::Polite)
        .key("pull-request-standing");

    Some(
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .gap(space::SM)
            .px(space::RAIL)
            .child(words)
            .child(if strip.standing.is_merged() {
                next_branch::button(ui, workspace, asking)
            } else {
                next(ui, workspace, &offer, asking)
            })
            .role("group")
            .label(copy::STRIP)
            .key("pull-request-strip"),
    )
}

/// The next step, and "Ship it" beside it.
fn next(ui: &Ui, workspace: &str, offer: &Offer, asking: Option<Asking>) -> El {
    let shippable = offer.ship && asking.is_none();
    let waiting = shippable && offer.next.is_none();
    row()
        .items_center()
        .gap(space::XS)
        .children((!waiting).then(|| button(ui, workspace, offer, asking)))
        .children(shippable.then(|| ship(ui, workspace, waiting)))
}

/// The colour of the words saying where things stand: green once it is
/// ready or merged, the warning and error colours while something is
/// pending or failing, and quiet otherwise.
const fn ink(theme: &Theme, tone: Tone) -> Rgba {
    match tone {
        Tone::Ready | Tone::Merged => theme.status.success,
        Tone::Failed => theme.status.error,
        Tone::Pending => theme.status.warning,
        Tone::Muted => theme.text.label,
    }
}

/// The state glyph. It always carries the state in words: colour and shape
/// alone say nothing to a screen reader.
fn glyph(ui: &Ui, strip: &Strip) -> El {
    let theme = &ui.theme;
    let drawn = match strip.standing {
        Standing::Conflict => icon(&icons::ALERT, size::ICON).color(theme.git.failing.into()),
        Standing::Git(kind) => ui::git_glyph(theme, kind),
    };
    drawn.label(copy::title(strip)).key("pull-request-glyph")
}

/// `#42` in a small bordered chip, a link to the pull request when the
/// daemon knows its address.
fn number(app: &AppState, ui: &Ui, workspace: &str, strip: &Strip) -> Option<El> {
    let text = copy::number(strip.pull_request?);
    if model::pull_request_url(app, workspace).is_none() {
        return Some(ui::label(&text, typography::CAPTION_STRONG, ui.theme.text.label));
    }
    let name = workspace.to_owned();
    Some(
        Button::new(text)
            .variant(ButtonVariant::Outline)
            .help(copy::OPEN_IN_BROWSER)
            .on_press(move |app: &mut AppState, tx: &mut Tx| open_in_browser(app, tx, &name))
            .build(&ui.kit)
            .key("pull-request-link"),
    )
}

fn tally(ui: &Ui, strip: &Strip) -> Option<El> {
    let tally = strip.counts.map(copy::tally).filter(|tally| !tally.is_empty())?;
    Some(
        ui::line(&tally, typography::CAPTION, ui.theme.text.label)
            .min_w(0.0)
            .key("pull-request-tally"),
    )
}

/// Every action is the same quiet raised button, as in Electron: the words
/// beside it carry the colour, and a loud button in a narrow side column
/// outweighed everything else there.
const QUIET: ButtonVariant = ButtonVariant::Neutral;

/// What pressing `next` is called, and what it really does.
fn words(next: &NextButton) -> (&'static str, String) {
    match next {
        NextButton::Ask(action) => (copy::action(*action), copy::action_help(*action).to_owned()),
        NextButton::Take(step) => (copy::ship::take(step), copy::ship::take_help(step)),
        NextButton::GoWithoutBot => (
            copy::ship::WITHOUT_REVIEW,
            copy::ship::WITHOUT_REVIEW_HELP.to_owned(),
        ),
        NextButton::StopShipping => (copy::ship::STOP, copy::ship::STOP_HELP.to_owned()),
    }
}

/// The button for the next step. It stays while there is nothing to do, so
/// the strip does not jump: it is disabled then and says why. Only while
/// there is something to wait for is "Ship it" in its place.
fn button(ui: &Ui, workspace: &str, offer: &Offer, asking: Option<Asking>) -> El {
    let off = asking.is_some() || offer.next.is_none();
    let built = match (asking, &offer.next) {
        (Some(Asking::Strip(_)), _) => Button::new(copy::ASKING)
            .variant(ButtonVariant::Loading)
            .help(copy::ALREADY_ASKING),
        (Some(Asking::Step | Asking::Ship), _) => Button::new(copy::ship::WORKING)
            .variant(ButtonVariant::Loading)
            .help(copy::ship::WORKING_HELP),
        (Some(Asking::Review | Asking::NewBranch), Some(next)) => Button::new(words(next).0)
            .variant(QUIET)
            .help(copy::ALREADY_ASKING),
        (_, None) => Button::new(copy::action(Action::CreatePullRequest))
            .variant(QUIET)
            .help(copy::NOTHING_TO_DO),
        (None, Some(next)) => {
            let name = workspace.to_owned();
            let (label, help) = words(next);
            Button::new(label)
                .variant(QUIET)
                .help(help.as_str())
                .on_press(move |app: &mut AppState| update(app, Msg::Act(name.clone())))
        }
    };
    // It keeps the keyboard while the agent is asked, with nothing to press.
    // Switched off (as the kit's loading look is) it would hand it to the
    // link beside it, and Return would open the browser.
    let button = built
        .aria_disabled(off)
        .build(&ui.kit)
        .disabled(false)
        .aria_disabled(off);
    // Once the request has gone through it can be pressed again, still with
    // the keyboard: another Return must not send another. Space presses it.
    button.focusable(true).no_press_on_return().key("pull-request-action")
}

/// "Ship it": a small icon beside the next step, or in words where there is
/// no step to take now.
fn ship(ui: &Ui, workspace: &str, in_words: bool) -> El {
    let name = workspace.to_owned();
    let press = move |app: &mut AppState| update(app, Msg::Ship(name.clone()));
    let button = if in_words {
        Button::new(copy::ship::SHIP)
            .variant(QUIET)
            .help(copy::ship::SHIP_HELP)
            .on_press(press)
            .build(&ui.kit)
    } else {
        ui::icon_button(&icons::GIT_MERGE, copy::ship::SHIP)
            .help(copy::ship::SHIP_HELP)
            .on_press(press)
            .build(&ui.kit)
    };
    button.no_press_on_return().key("pull-request-ship")
}
