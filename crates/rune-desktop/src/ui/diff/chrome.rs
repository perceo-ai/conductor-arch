//! What sits above the changed lines: the commit, the daemon's notices and
//! the bar for selected lines.

use rune::{El, LiveRegion, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::DiffPane;
use crate::domain::patch::CommitHeader;
use crate::state::AppState;
use crate::strings::copied::COPIED;
use crate::strings::diff as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Copied, Ui, icons};

/// The rows above the diff, top to bottom. Empty when there is nothing to
/// say.
pub(super) fn above<G, M>(
    ui: &Ui,
    copied: &Copied,
    pane: &DiffPane,
    key: &str,
    get: &G,
    get_mut: &M,
) -> Vec<El>
where
    G: for<'a> Fn(&'a AppState) -> &'a DiffPane + Clone + 'static,
    M: for<'a> Fn(&'a mut AppState) -> &'a mut DiffPane + Clone + 'static,
{
    let mut rows = Vec::new();
    if let Some(header) = pane.commit() {
        rows.push(commit(ui, header).key(format!("{key}-commit")));
    }
    for (index, note) in pane.notes().iter().enumerate() {
        rows.push(
            band(ui)
                .child(ui::label(note, typography::SMALL, ui.theme.text.label).wrap())
                .key(format!("{key}-note-{index}")),
        );
    }
    if let Some(truncation) = pane.truncated() {
        rows.push(truncated(ui, truncation.limit_bytes).key(format!("{key}-truncated")));
    }
    let selected = pane.selected_lines();
    if selected > 0 {
        rows.push(
            selection(ui, copied, selected, key, get, get_mut).key(format!("{key}-selection")),
        );
    }
    rows
}

/// A full-width strip with the padding every row here shares.
fn band(ui: &Ui) -> El {
    row()
        .w_full()
        .px(space::LG)
        .py(space::MD)
        .gap(space::MD)
        .items_center()
        .fill(ui.theme.surface.panel.into())
}

fn commit(ui: &Ui, header: &CommitHeader) -> El {
    let theme = &ui.theme;
    let byline = copy::commit_byline(&header.author, &header.date);
    let text = col()
        .grow(1.0)
        .shrink()
        .gap(space::XS)
        .child(ui::label(&header.subject, typography::HEADING, theme.text.heading).wrap())
        .child(ui::line(&byline, typography::SMALL, theme.text.label));
    let text = if header.body.is_empty() {
        text
    } else {
        text.child(
            ui::label(&header.body, typography::BODY, theme.text.body)
                .wrap()
                .selectable(true),
        )
    };
    band(ui)
        .child(text)
        .child(
            ui::label(header.short_sha(), typography::CODE_SMALL, theme.text.label)
                .selectable(true),
        )
        .role("group")
        .label(header.subject.clone())
}

fn truncated(ui: &Ui, limit_bytes: u64) -> El {
    let tint = ui.theme.tint.warning;
    let message = copy::truncated(limit_bytes);
    row()
        .w_full()
        .px(space::LG)
        .py(space::MD)
        .gap(space::MD)
        .items_center()
        .fill(tint.background.into())
        .child(icon(&icons::ALERT, size::ICON).color(tint.foreground.into()))
        .child(
            ui::label(&message, typography::SMALL, tint.foreground)
                .wrap()
                .grow(1.0)
                .shrink(),
        )
        .role("status")
        .label(message)
}

fn selection<G, M>(ui: &Ui, copied: &Copied, lines: usize, key: &str, get: &G, get_mut: &M) -> El
where
    G: for<'a> Fn(&'a AppState) -> &'a DiffPane + Clone + 'static,
    M: for<'a> Fn(&'a mut AppState) -> &'a mut DiffPane + Clone + 'static,
{
    let get = get.clone();
    let get_mut = get_mut.clone();
    let copy_key = format!("{key}-copy-lines");
    // The icon alone changes: the words staying keeps the row still.
    let glyph = if copied.is(&copy_key) {
        &icons::CHECK
    } else {
        &icons::COPY
    };
    let pressed = copy_key.clone();
    let copy_lines = Button::new(copy::COPY_LINES)
        .variant(ButtonVariant::Outline)
        .icon(glyph)
        .help(copy::COPY_LINES_HELP)
        .on_press(move |app: &mut AppState, tx: &mut Tx| {
            if let Some(text) = get(app).selected_text() {
                tx.copy(text);
                app.overlays.copied.mark(&pressed, tx);
                tx.announce(COPIED, LiveRegion::Polite);
            }
        })
        .build(&ui.kit)
        .key(copy_key);
    let clear = ui::icon_button(&icons::X, copy::CLEAR_SELECTION)
        .on_press(move |app: &mut AppState| get_mut(app).clear_selection())
        .build(&ui.kit)
        .key(format!("{key}-clear-selection"));
    band(ui)
        .child(
            ui::label(
                &copy::lines_selected(lines),
                typography::SMALL,
                ui.theme.text.label,
            )
            .grow(1.0),
        )
        .child(copy_lines)
        .child(clear)
}
